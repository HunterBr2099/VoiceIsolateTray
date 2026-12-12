# Arquitetura / Architecture

## Escolha da plataforma

C# com **.NET 10 + WinForms**, **NAudio.Wasapi 2.2.1** e **RNNoise C nativo**. Uma UI de bandeja exige pouca estrutura; WinForms/Win32 oferecem integração direta com Explorer, HKCU, hotkeys e DWM. O processamento pesado permanece na biblioteca C. Não há navegador embutido, servidor local, framework web ou serviço.

Rust seria uma escolha melhor para minimizar o executável autossuficiente e o runtime. Nesta implementação, C# prioriza um núcleo Windows simples, revisável e compilável com integração de áudio conhecida. A desvantagem é o tamanho da distribuição com .NET incluído. A variante dependente do runtime resolve esse custo em máquinas com .NET Desktop Runtime 10 já instalado. Essa decisão não significa que C# seja mais rápido ou menor que Rust.

## Fluxo de dados

```mermaid
flowchart LR
    A[Microfone físico] --> B[WASAPI shared / evento]
    B --> C[Conversão Windows para 48 kHz mono float32]
    C --> D[Acumulador: 480 amostras]
    D --> E[RNNoise nativo / 10 ms]
    D --> F[Original atrasado / 10 ms]
    E --> G[Wet-dry suavizado + VAD opcional]
    F --> G
    G --> M[Mute opcional]
    M --> H[Fila limitada]
    H --> I[WASAPI render shared]
    I --> J[Cabo virtual: ponta de reprodução]
    J --> K[Cabo virtual: ponta de gravação]
    K --> L[Discord / Meet / Teams / OBS]
    M --> N[Fila de monitoração opcional]
    N --> O[Ganho 18% / fones físicos]
```

Não existe captura de áudio do desktop no app. A segunda rota de áudio ao compartilhar a tela é criada por outros programas, que podem capturar o endpoint J ou a saída de monitoração O. Bloquear O não bloqueia a captura de J. O manual do VB-CABLE descreve uma opção própria de loopback; o app fornece orientação e não altera o driver.

## Responsabilidades

| Componente | Responsabilidade e fronteira |
|---|---|
| `Program` | STA, DPI, instância única por sessão, tratamento fatal, diagnóstico sem UI |
| `TrayApplication` | Coordenação na thread de UI, ações, métricas, debounce de persistência, parada por suspensão/erro |
| `TrayIcon` | Janela Win32 de mensagens, GUID fixo, Shell_NotifyIcon v4, restauração após Explorer, hotkey e roda |
| `PanelForm` | Janela redimensionável com taskbar, botões nativos, fechar para a bandeja, tema e escolhas |
| `AudioEngine` | Cria/encerra captura, processador, playback e monitoração; detém a vida dos recursos |
| `FrameProcessor` | Acumula blocos fragmentados, normaliza escalas, RNNoise e mistura alinhada |
| `NativeDenoiser` | Extrai o binário embutido, verifica hash, carrega por caminho absoluto e administra o estado nativo |
| `AudioQueue` | Fila FIFO limitada com zero-fill e descarte das amostras mais antigas |
| `Settings` | JSON validado nos limites, gravação atômica, auto-start HKCU; sem gravações no diretório do exe |
| `Diagnostics` | Enumeração de endpoints e sessões de reprodução, métricas técnicas, sem amostras |

## Threads e memória

- Uma thread STA coordena UI, menu, registro de atalho, timer e configurações.
- NAudio detém as threads de captura e reprodução, sincronizadas por eventos WASAPI.
- O callback de captura processa os quadros RNNoise e escreve filas; não faz I/O de disco, rede, criação de UI ou persistência.
- Arrays do frame, sinal original atrasado, sinal processado e saída são pré-alocados. O callback `FrameReady` é alocado uma vez. Conversão de bytes/float usa spans.
- Os controles de intensidade/estado são publicados com `Volatile`; os contadores de fila são protegidos por um lock curto.
- A fila principal contém até `max(1440, bufferMs * 48 * 2)` amostras; padrão de 1440 = 30 ms. A fila de monitoração contém 2880 = 60 ms.
- As filas têm clocks de captura/reprodução distintos. Overflow descarta o mais antigo; underrun entrega zeros. Isso impede atraso ilimitado, mas não substitui compensação de clock.
- O medidor visível recebe atualizações a cada 33 ms nominais, com suavização e repintura só em mudanças visíveis. Estatísticas são formatadas a 2 Hz e a bandeja é limitada a 10 Hz. Parado, o timer acorda a 1 Hz. HICONs são reutilizados por estado/nível, com limite de 125 imagens e liberação no encerramento.
- A CPU é amostrada a cada segundo; preferências são salvas após 500 ms sem alterações, evitando uma gravação por movimento do slider.

NAudio 2.2.1 detém suas instâncias de `IAudioClient`. Ler `MMDevice.AudioClient` cria outra instância, ainda sem stream inicializado; portanto o app **não** lê `StreamLatency` dessa instância para fingir medir o stream. A estimativa atual usa buffers solicitados e explicita que os drivers podem usar tamanhos diferentes.

## Contrato de processamento

O carregador seleciona o recurso AVX2 quando `Avx2.IsSupported` confirma suporte da CPU e do sistema; caso contrário usa x64. Ambos usam `native/rnn_optimized.c`, com a ordem dos loops reorganizada para percorrer pesos contíguos e preservar a ordem das somas. Pesos/modelo permanecem originais. Não usa fast-math nem contração FMA. O painel minimizado deixa de atualizar controles a 30 Hz; a bandeja continua até 10 Hz durante a captura. [Teste no hardware local](HARDWARE-TUNING.md).

RNNoise clássico recebe **480 floats na escala PCM16**, em 48 kHz mono. O app converte de float normalizado para escala 32768 antes da chamada e volta depois. Amostras não finitas são substituídas por zero; entrada e saída são limitadas a ±1.

O original é atrasado em um quadro para corresponder ao atraso algorítmico do modelo. Misturar o original imediato com o processado atrasado produziria filtragem de pente. A intensidade interpola `dry + strength * (wet - dry)`, com transição suavizada. O preset Ultra significa 100% do modelo, não execução dupla ou modelo maior.

O RNNoise continua processando em bypass para manter o estado aquecido e a linha temporal alinhada. Portanto, desligar a supressão não promete zerar a CPU; use Parar para liberar a captura. A probabilidade de fala do modelo controla um gate opcional com ganho mínimo de 0,12; isso não identifica locutores nem elimina outra pessoa falando.

O indicador de redução compara a energia do original atrasado com a energia de saída do mesmo quadro; é uma estimativa de atenuação, não uma classificação perfeita do que é ruído. Voz atenuada também pode aumentar o indicador.

## Vida útil e falhas

```mermaid
stateDiagram-v2
    [*] --> Parado
    Parado --> AoVivo: Iniciar com rota válida
    AoVivo --> Bypass: Desligar supressão
    Bypass --> AoVivo: Ligar supressão
    AoVivo --> Parado: Parar / erro / suspensão
    Bypass --> Parado: Parar / erro / suspensão
    Parado --> [*]: Sair
    AoVivo --> [*]: Sair
    Bypass --> [*]: Sair
```

Silenciar é um estado independente enquanto o stream está ativo. Monitoração só inicia por ação explícita e com fones confirmados; o modo de compartilhamento a encerra. Trocas de dispositivos/buffer exigem Parar/Iniciar. O engine primeiro encerra e aguarda a thread de captura, depois destrói monitoração, playback, estado nativo e endpoints. Erros de áudio são enviados à UI por `BeginInvoke`, evitando liberar o próprio callback antes de ele terminar.

Uma inicialização parcialmente concluída executa a mesma limpeza. A aplicação não troca para outro microfone sem escolha do usuário. A recuperação automática após unplug/suspensão é futura. O timer e os eventos de sistema são removidos no encerramento; o atalho e o hook são liberados, e o ícone é removido.

## Fronteiras de confiança e distribuição

- As opções JSON são validadas; IDs de dispositivos são resolvidos pelo enumerador, não por comandos de shell.
- Auto-start escreve somente o valor do app em HKCU. Nada muda no auto-start até o usuário escolher a opção.
- Captura/monitoramento não são habilitados por um arquivo externo de áudio ou por uma URL.
- O RNNoise vem do recurso embutido; o hash identifica a pasta, arquivos divergentes são substituídos e o carregamento usa caminho absoluto. Isso não protege contra um usuário local que controla a própria conta.
- O app não tem updater de rede. Um futuro updater deve verificar manifesto/assinaturas antes de substituir executáveis.
- Não há driver próprio nesta entrega. Construí-lo exige projeto de driver, assinatura, instalação administrativa e testes próprios, incompatíveis com prometer um único exe de usuário que cria endpoints sem instalação.
- O binário do app ainda não possui assinatura Authenticode de um editor registrado.

## English overview

The application uses .NET 10/WinForms for a small Windows-native tray integration, NAudio.Wasapi 2.2.1 for event-driven shared WASAPI, and a vendored native classic RNNoise library for inference. C# reduces integration complexity; Rust would reduce self-contained runtime size. A runtime-dependent single-file build is provided for machines already running .NET Desktop Runtime 10.

Capture is converted by Windows to 48 kHz mono float32. The callback accumulates exact 480-sample frames, scales into RNNoise's PCM16 float range, processes, aligns a one-frame-delayed dry path, blends with smoothing, optionally applies a VAD gate, and writes bounded playback/monitor queues. It never performs network or disk I/O in the callback. The VAD gate is not target-speaker separation.

The main UI thread owns app state, tray events, settings and lifecycle. Audio callbacks are joined before native state is freed. Errors and suspension stop capture; users explicitly reconnect. Volatile scalar settings and short queue locks bridge the threads. Output clocks are not adaptively synchronized; overflow drops old samples and underrun fills silence.

Latency is an estimate from **requested**, not measured actual, driver buffers plus frame/model/queue delay. Live CPU uses process CPU time as a fraction of total logical CPU capacity. Offline synthetic DSP checks and real-device capture/silent-output probes are distinct from end-to-end quality and latency validation.

The virtual render endpoint can be captured independently by another app's screen/audio sharing. Blocking monitoring does not universally exclude that render stream. Driver loopback configuration and sharing-app source selection must be validated separately. A global virtual microphone still requires a separately installed driver.

No app service, driver installation, audio recording, telemetry or network updater is included. RNNoise weights are vendored and its DLL is embedded, hash-verified, extracted locally and loaded by absolute path. The source and bilingual README document the remaining quality, UI, speaker-separation and driver work.
