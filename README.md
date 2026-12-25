# VoiceIsolate Tray

Aplicativo de bandeja para Windows 10/11 x64: **microfone real → RNNoise local → cabo virtual → chamada**.

**Português** abaixo. [English documentation](README.en.md). [Arquitetura e decisões (C#)](docs/ARCHITECTURE.md). [Decisões do porte Rust](rust/DECISIONS.md).

### Versão **0.2.1 (Rust puro — recomendada)**
Reescrita completa em **Rust puro** dentro de [`rust/`](rust/) produzindo um **único executável portátil de ~800 KB** (sem .NET, sem extração de DLL em disco):
- **RNNoise v0.1 compilado estaticamente** (`vendor/rnnoise` + `native/rnn_optimized.c`) com **despacho AVX2 em runtime** (`is_x86_feature_detected!("avx2")`) e fallback x64 automático.
- **WASAPI shared event-driven direto** via crate oficial `windows`, com **fila SPSC lock-free** entre captura e reprodução e reconexão automática de até 2 minutos para `AUDCLNT_E_DEVICE_INVALIDATED`.
- **Interface customizada estilo launcher escuro/claro** com anti-aliasing SDF, escala por DPI, switches em pílula, slider customizado, abas **Estúdio / Avançado**, atalho global editável, tooltips contextuais e compatibilidade total com `settings.json`, `HKCU\...\Run` e `--diagnostics`.
- **Compilação local (Rust):**
  ```powershell
  cd rust
  cargo test --workspace
  cargo build --release
  # Binário final: rust\target\release\VoiceIsolateTray.exe
  ```

> A implementação anterior em C#/.NET 10 (`v0.1.x`) permanece na raiz do repositório como referência.

Versão **0.1.3** (C#): núcleo RNNoise com acesso contíguo à memória, seleção automática de AVX2 e menos atualizações da interface minimizada. No Ryzen 5 4500 desta máquina, a mediana do núcleo passou de 0,143 para 0,070 ms/quadro, com saída idêntica no teste diferencial. [Medições e limites](docs/HARDWARE-TUNING.md). Mantém os controles de janela e fechar para a bandeja da 0.1.2. [Otimizações anteriores e loopback](docs/OPTIMIZATION.md). A fila possui teste de 20 minutos simulados sem crescimento ilimitado do atraso interno; os buffers do OBS/driver/chamada continuam independentes.

## Estado desta versão

Núcleo funcional inicial, com processamento RNNoise real, WASAPI e interface de bandeja. Não é um driver de microfone, nem um produto com todas as metas de qualidade e compatibilidade já certificadas.

| Recurso | Implementação |
|---|---|
| Captura/processamento/saída | WASAPI shared, mono float32 a 48 kHz; RNNoise em quadros de 480 amostras; reprodução no endpoint do cabo |
| Bandeja | Ícone Win32 com estado, nível de entrada RMS e cor azul para redução estimada ≥10 dB |
| Gestos | Clique esquerdo: painel; meio: supressão; direito: menu; roda: intensidade em passos de 5% |
| Intensidade | 0–100%, mistura alinhada do sinal original/processado; presets Off/Low/Medium/High/Ultra |
| Atalho global | Ctrl+Alt+N por padrão; edição em Avançadas; registro sem repetição |
| Foco em fala | Gate suavizado pelo VAD do RNNoise; **não separa locutores** |
| Monitoração | Saída física separada, volume de 18%, confirmação de fones e bloqueio durante modo de compartilhamento |
| CPU e latência | CPU medida do processo; estimativa de latência identificada como estimativa |
| Preferências | Idioma PT/EN automático/manual, tema automático/claro/escuro, buffer 10/20/40 ms |
| Inicialização | Opcional, registro HKCU sem administrador; captura ao abrir exige opção separada |
| Visual | Janela redimensionável na barra de tarefas, minimizar, maximizar/restaurar e fechar para a bandeja; cantos DWM no Windows 11 e fundo sólido de fallback |
| Atualização automática | Não implementada; não existe repositório de releases configurado |
| Driver próprio / separação de voz principal | Não implementados |

O efeito translúcido acrylic/mica depende do DWM e da composição WinForms; não se promete reprodução exata dos materiais do Windows em todas as versões. O fallback sólido mantém o contraste.

## Uso rápido

1. Abra `VoiceIsolateTray.exe`; a janela aparece na barra de tarefas e o ícone continua na bandeja, inclusive quando a janela é fechada.
2. Selecione seu **microfone físico** e o endpoint de **reprodução do cabo virtual**.
3. No VB-CABLE comum, escolha **CABLE Input**, preferencialmente a entrada comum de dois canais, em vez de **CABLE In 16ch**.
4. Clique **Iniciar microfone**. Ative a supressão e ajuste a intensidade.
5. No Discord, Meet, Zoom, Teams ou OBS, escolha **CABLE Output** como entrada de microfone.
6. Mantenha os **alto-falantes/fones físicos como saída** do Windows e da chamada.

Os nomes de entrada/saída do VB-CABLE são do ponto de vista do driver: o app escreve em *Input*; a chamada lê de *Output*. Não existe automaticamente um dispositivo chamado “VoiceIsolate Virtual Microphone”. Você pode renomear o endpoint de gravação nas configurações do Windows; o app não o renomeia.

Desligar **supressão** mantém sua voz passando pelo cabo. **Silenciar** envia silêncio; pode haver áudio já em trânsito nos buffers. **Parar microfone** encerra a captura e libera os dispositivos. **Minimizar** mantém o botão na barra de tarefas. **Maximizar/restaurar** usa a área de trabalho disponível. **X** ou **Alt+F4** escondem a janela sem encerrar o áudio; clique na bandeja ou abra o executável novamente para recuperá-la. A janela não se esconde ao perder o foco. **Sair**, no menu da bandeja, encerra o programa. `--tray` abre sem mostrar a janela e é usado pelo auto-start.

O primeiro lançamento não inicia captura automaticamente. “Abrir com Windows” e “Capturar ao abrir ou conectar” são escolhas independentes. A segunda opção inicia a captura ao abrir o app ou quando o microfone escolhido fica disponível, desde que a saída seja um cabo virtual ativo que não seja a saída padrão do Windows. A monitoração não é restaurada automaticamente. O app usa o microfone salvo e não o substitui por outro.

## Sobre áudio duplicado no Discord, Google Meet e Parsec

Um cabo virtual também apresenta uma **ponta de reprodução**. Capturas de áudio do sistema/processo podem capturar essa reprodução, além do microfone da chamada. Isso pode gerar duas cópias mesmo com a monitoração desligada. É uma hipótese de roteamento a testar; a ausência de monitoração não exclui esta segunda rota.

O [manual oficial do VB-CABLE, página 13](https://vb-audio.com/Cable/VBCABLE_ReferenceManual.pdf) descreve **Options → Enable Loopback Streaming** no painel do driver: é a opção que permite capturar a reprodução de *CABLE Input*, ativada por padrão segundo o manual. **Desativar essa opção é uma medida a testar** quando o compartilhamento captura o cabo. Pode exigir abrir o painel do driver como administrador e reabrir as aplicações. Guarde o estado anterior para reverter se necessário. O app não altera essa configuração, não reinstala drivers e não afirma que ela corrige todos os mecanismos de captura.

Teste de diagnóstico, sem precisar alterar a chamada permanentemente:

1. Mantenha a entrada da chamada em **CABLE Output** e a saída no headset físico.
2. Compartilhe a tela uma vez com **áudio do sistema desligado**. Se a duplicação parar, isso indica uma segunda rota pelo compartilhamento.
3. Quando precisar do som de um vídeo/jogo, prefira capturar **apenas a aba ou o aplicativo desejado**. Exclua `VoiceIsolateTray.exe` quando a ferramenta permitir exclusão de processos.
4. Confira o mixer de volume: Discord/navegador não devem reproduzir no cabo do microfone.
5. Verifique o loopback do driver conforme o manual e teste novamente. No app, Avançadas inclui a orientação **Ajuda: voz duplicada ao compartilhar**.

O Parsec informa que o modo **New** de Echo Cancelling pode capturar todas as saídas, incluindo saídas virtuais. A configuração de exclusão deve ser avaliada conforme o programa de conversa e o áudio que os convidados precisam ouvir. Consulte [a explicação oficial](https://support.parsec.app/hc/en-us/articles/32381681933204-Eliminating-Sound-Echo-While-Co-Op-ing-With-Friends) e [as opções avançadas oficiais](https://support.parsec.app/hc/en-us/articles/32381443626516-All-Advanced-Configuration-Options). Uma única exclusão não garante retirar simultaneamente vários processos independentes.

No Meet, [o compartilhamento de áudio do dispositivo](https://workspaceupdates.googleblog.com/2025/12/share-devices-audio-when-presenting.html?hl=en) é uma rota adicional ao microfone. Capturar apenas a aba com o conteúdo necessário pode evitar incluir a reprodução do cabo.

**O modo “Compartilhar tela: bloquear monitoração” só impede a monitoração do próprio app. Ele não impede Discord/Meet/Parsec de capturar o cabo.** Não há uma API universal que este executável possa impor para excluí-lo de todos os compartilhadores. Trocar por outro cabo virtual também não garante eliminar a segunda rota.

## Driver e portabilidade

Um executável de usuário não cria um microfone WASAPI global sozinho. É necessário um **driver virtual já instalado**. O app pode usar um cabo compatível existente; VB-CABLE não é instalado nem redistribuído. [Download oficial e instruções do fabricante](https://vb-audio.com/Cable/). A instalação do driver é separada, pode exigir administrador e reinicialização.

Outras saídas virtuais podem ser selecionadas. Nomes conhecidos são apenas dicas; uma saída não reconhecida exige confirmação explícita de que não são seus alto-falantes. O app recusa usar o cabo selecionado se ele for a saída padrão do Windows, para não misturar todo o áudio do PC ao microfone. Nomes de entrada virtual conhecidos são bloqueados para reduzir loops; se seu microfone físico tiver um nome enganoso, reveja a detecção em `AudioDevices.cs`.

São geradas duas variantes, ambas com RNNoise embutido:

- `dist/portable/VoiceIsolateTray.exe`: um único executável, com runtime .NET incluído; não requer .NET instalado, mas é maior.
- `dist/runtime-required/VoiceIsolateTray.exe`: executável menor; requer **.NET Desktop Runtime 10 x64**. É a variante mais leve para máquinas que já têm o runtime.

Não há serviço, instalador do app, downloads de modelo ou privilégios administrativos durante o uso normal. A versão portátil extrai componentes nativos do .NET no cache de extração do runtime. O RNNoise é extraído em `%LOCALAPPDATA%\VoiceIsolateTray\native\<SHA256>\rnnoise.dll`, com verificação de hash e carregamento por caminho absoluto.

## Build

Requisitos: Windows 10/11 x64, **.NET SDK 10 x64**, PowerShell e compilador **GCC UCRT64 do MSYS2**. O SDK/runtime usados neste projeto não devem ser confundidos com garantia de suporte a versões do Windows fora de manutenção; valide a combinação desejada antes de distribuir.

O script usa `gcc` no PATH ou detecta `C:\msys64\ucrt64\bin\gcc.exe`. Em um terminal UCRT64 do MSYS2, a dependência pode ser instalada com:

```sh
pacman -S --needed mingw-w64-ucrt-x86_64-gcc
```

Na raiz do projeto, no PowerShell:

```powershell
# RNNoise + testes + publicação com runtime incluído
.\scripts\build.ps1

# Publicação menor, exige Desktop Runtime 10 x64
.\scripts\build.ps1 -FrameworkDependent

# Apenas a biblioteca nativa, com caminho opcional do compilador
.\scripts\build-native.ps1 -Gcc 'C:\msys64\ucrt64\bin\gcc.exe'

# Compilar / executar sem publicar
dotnet build -c Release
dotnet run --project VoiceIsolateTray.csproj -c Release
```

Se esta cópia contiver `.tools\dotnet\dotnet.exe`, `build.ps1` usa esse SDK local. Essa pasta é ferramenta de desenvolvimento ignorada pelo Git; não faz parte da distribuição. Em uma cópia limpa, instale o SDK oficial ou forneça um SDK disponível no PATH. O script não baixa nem instala ferramentas automaticamente.

O código RNNoise v0.1 foi preservado em `vendor/rnnoise`, com commit fixo e pesos incluídos. A compilação usa cinco unidades originais e `native/rnn_optimized.c`, adaptação de `rnn.c` com loops otimizados e licença BSD preservada. As versões x64 e AVX2 ficam embutidas; o carregador verifica suporte da CPU e do sistema operacional. A biblioteca compilada não depende de MSYS2, Python ou GCC na máquina do usuário. Sua dependência nativa é o Windows/UCRT. O projeto usa somente os pacotes NuGet `NAudio.Wasapi` e sua dependência `NAudio.Core` **2.2.1**. Esta versão foi fixada intencionalmente; não é uma alegação de que seja a mais recente. Os arquivos `packages.lock.json` registram os hashes restaurados.

Não habilite trimming agressivo de WinForms; publicar menor à custa de reflexão quebrada não é uma otimização válida.

## Validação e métricas

```powershell
New-Item -ItemType Directory -Path artifacts -Force | Out-Null
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- artifacts/benchmark.json

# Enumeração/diagnóstico: não inicia captura, nem grava áudio
.\dist\portable\VoiceIsolateTray.exe --diagnostics C:\temp\voice-diagnostics.json

# Abre a UI por um segundo e encerra: sem captura, gravação de preferências ou auto-start
.\dist\portable\VoiceIsolateTray.exe --smoke-test C:\temp\voice-panel.png

# Opcional: captura local por 5 s e processa/descarta; escreve SOMENTE silêncio no cabo
# Requer microfone físico e CABLE Input comum já disponíveis
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- --probe artifacts/hardware-probe.json
```

Os diretórios dos arquivos de saída precisam existir. No PowerShell, use `Start-Process -Wait` se precisar aguardar um executável GUI antes de ler seu relatório.

Os testes verificam FIFO/overflow/underrun concorrentes, limites de buffer, fragmentação de quadros, amostras inválidas, bypass alinhado, VAD, redução de ruído sintético, alocações gerenciadas e limpeza após inicialização inválida. O teste de UI verifica criação/destruição do painel/ícone/hook; não substitui testar todos os gestos fisicamente em cada versão do Explorer.

`artifacts/benchmark.json` mede DSP offline com ruído sintético. `artifacts/hardware-probe.json`, quando gerado, mede WASAPI real, mas **descarta o microfone e reproduz silêncio no cabo**. Nenhum deles prova ausência de duplicação numa chamada nem mede latência ponta a ponta. [Resultados desta máquina](docs/VALIDATION.md).

**Meta <30–40 ms e CPU <5–8% não é garantia.** A latência exibida é `buffer solicitado de captura + reprodução + 10 ms de acúmulo de quadro + 10 ms do RNNoise + fila atual`. Os drivers podem usar tamanhos diferentes dos solicitados. Não inclui a leitura da outra ponta do cabo, desvios do driver/hardware, codec, jitter ou rede. A CPU é calculada por tempo de CPU do processo dividido pelo tempo decorrido e pelo número de processadores lógicos; não é porcentagem de um único núcleo.

As filas descartam amostras antigas quando cheias, em vez de aumentar o atraso indefinidamente. Isso pode causar estalos sob sobrecarga ou deriva de clocks; não há resampling adaptativo de clocks nesta versão. As métricas `↓` e `↑` indicam leituras com falta de dados e amostras descartadas, respectivamente. Ajuste para 20/40 ms se o driver não for estável em 10 ms; a mudança exige parar/iniciar o áudio.

## Monitoração, privacidade e falhas

- Monitoração é sempre desligada inicialmente. Desmarque o bloqueio de compartilhamento, escolha fones em Avançadas e confirme o aviso ao ativar.
- A saída de monitoração não pode ser o cabo, nem um endpoint virtual reconhecido. O volume reduzido é por stream; não modifica o volume global do Windows. Sem AEC, o app não garante evitar feedback se o usuário selecionar alto-falantes ou tiver retorno em outro programa.
- Processamento 100% local. O app não tem cliente HTTP, telemetria, gravação de áudio ou transmissão própria. O programa de chamada recebe o cabo por escolha do usuário e pode transmitir o áudio.
- O diagnóstico inclui nomes/IDs locais de dispositivos, nomes de processos das sessões de reprodução e métricas; não contém amostras de áudio. Revise o relatório antes de compartilhá-lo.
- Preferências: `%LOCALAPPDATA%\VoiceIsolateTray\settings.json`; gravação por substituição atômica. Logs técnicos com rotação em `app.log`/`app.log.1`, sem áudio.
- Se o Windows invalidar o microfone durante a captura, o VoiceIsolate espera até 2 minutos pelo **mesmo** microfone e pela mesma saída virtual. Você pode cancelar a espera pelo painel ou pela bandeja. O app preserva o silêncio se o microfone estava silenciado e não retoma a monitoração. Se o dispositivo voltar com outro ID, após suspensão ou em outros tipos de falha, selecione a rota e inicie manualmente.
- Mover o executável exige atualizar a opção de inicialização automática, porque o HKCU aponta para seu caminho completo. Para remover, desmarque a opção antes de apagar o app.
- Ctrl+Alt+N pode estar ocupado. O app avisa e permite escolher outro atalho; conflitos não sobrescrevem atalhos de outros programas.
- A roda usa um hook de mouse limitado a `WM_MOUSEWHEEL` com teste do retângulo do ícone; não registra movimentos, não captura teclas e não consome eventos. Se Explorer/políticas não permitirem, use o slider.

## Estrutura

```text
Program.cs                  inicialização STA, instância única, modos de diagnóstico
TrayApplication.cs          estado, menu, métricas, preferências e ciclo de vida
Core/AudioEngine.cs         captura, processamento, saída, monitoração, parada
Core/FrameProcessor.cs      quadros 480, wet/dry alinhado, gate VAD e métricas
Core/AudioQueue.cs          fila limitada entre clocks de captura/reprodução
Core/NativeDenoiser.cs      extração verificada e P/Invoke do RNNoise
Core/AudioDevices.cs        enumeração e detecção indicativa de cabos
Core/Settings.cs            preferências, auto-start HKCU, log
Core/Diagnostics.cs         snapshot local de dispositivos/sessões
Platform/TrayIcon.cs        Shell_NotifyIcon, eventos, roda e RegisterHotKey
UI/PanelForm.cs             painel flutuante e tema
UI/Strings.cs               Português/English
native/                    kernel adaptado e duas DLLs geradas (DLLs ignoradas no Git)
vendor/rnnoise/             código e pesos originais, fixados por commit
tests/                     testes sem framework adicional, benchmark/probe
scripts/                   build nativo e publicação
docs/                      arquitetura, validação e roadmap
```

## Próximas melhorias

Na 0.1.5, o painel exibe a rota do microfone até a entrada da chamada, indica redução forte em texto e tenta reabrir o mesmo microfone após uma invalidação da captura pelo Windows. Para medir atraso acumulado no cabo, encerre o VoiceIsolate, feche chamadas ou gravações que usam o cabo e execute:

```powershell
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- --cable-latency artifacts/cable-30m.json 30
```

O teste envia pulsos de tom ao VB-CABLE padrão e mede o tempo até o callback do CABLE Output. O JSON mostra mediana/p95, mudança entre janelas de um minuto, perdas e falhas da fila. Ele não usa nem grava o microfone, não mede OBS, Discord ou a latência acústica e recusa execução com o VoiceIsolate aberto ou com CABLE Input como saída padrão. Use o teste com o cabo livre: aplicativos conectados a ele podem receber os pulsos.

1. **Separação de locutores real** com modelo de extração de locutor e enrollment/embedding local, medindo perda da voz principal e atraso; VAD sozinho não faz isso.
2. Comparar RNNoise moderno e DeepFilterNet/ONNX em gravações consentidas, com métricas de fala e CPU. GPU só após medir se compensa transferência e consumo.
3. Driver virtual próprio baseado no exemplo SysVAD da Microsoft, com assinatura/distribuição apropriadas; projeto separado do executável portátil.
4. IAudioClient3/MMCSS, recuperação automática de endpoints e compensação de deriva de clocks, com medição de loopback físico/cabo e orçamento de latência validado.
5. Backdrop acrylic realmente composto e validação de acessibilidade, alto contraste, DPI múltiplo e gestos em Windows 10/11.
6. Atualizador opt-in com repositório GitHub real, manifesto assinado, hashes e rollback. Não executar binários de uma URL arbitrária.
7. Modo offline para arquivos e gravação opcional explícita; nunca gravar sessões silenciosamente.

## Licenças

Código do app: MIT. RNNoise: licença BSD no código vendorizado. NAudio: MIT. .NET e seus terceiros: avisos incluídos em `THIRD_PARTY_NOTICES.txt`, também acessíveis no menu da bandeja. Os termos do VB-CABLE e de outros drivers são independentes; esses drivers não são redistribuídos.
