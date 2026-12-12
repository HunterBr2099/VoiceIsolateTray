# Otimização 0.1.1 / Optimization 0.1.1

23/10/2026, America/Sao_Paulo. Preferências do usuário preservadas. A versão em execução foi encerrada pelo usuário antes da atualização; uma cópia anterior está em `.tools/before-optimization/` nesta máquina.

## Alterações

- A fila de áudio faz até duas cópias de spans por bloco, em vez de divisão/módulo para cada amostra. Mantém ordem, capacidade, descarte do mais antigo e preenchimento com silêncio.
- Ícones de bandeja são reutilizados por estado/nível quantizado, com limite de 125 imagens nativas e liberação no encerramento. Não são redesenhados a cada oscilação do microfone.
- O medidor visível recebe atualização a cada 33 ms nominais, com suavização. Repinta apenas quando o tamanho visível/cor muda. Não é promessa de 30 FPS em toda máquina.
- Estatísticas são formatadas no máximo duas vezes por segundo, com atualização imediata na transição parado/ativo/erro.
- A bandeja permanece limitada a 10 Hz. Com áudio parado, o timer acorda uma vez por segundo. O formulário usa double buffering.
- O modelo, intensidade salva, buffers WASAPI solicitados e rota de dispositivos não foram alterados.

## Comparação medida dos componentes

Mesmo executável de teste, depois do warm-up, mesma máquina e entradas sintéticas. O teste não grava nem transmite áudio. São resultados pontuais e não uma garantia de ganho de CPU total.

| Componente | Antes | Depois |
|---|---:|---:|
| Fila: escrita/leitura de 480 amostras | 5.916 ns | 623 ns |
| Bandeja: 1.000 atualizações de nível | 1.378 ms | 809 ms |
| Alocação gerenciada dessas atualizações | 261.440 bytes | 42.560 bytes |
| Painel: 1.000 atualizações sem mudança | 4,96 ms | 1,92 ms |

Arquivos de medição locais: `artifacts/performance-before.json` e `artifacts/performance-after.json`. O benchmark mede componentes aquecidos em sequência, não a taxa de quadros do desktop. A cache de ícones troca uma pequena quantidade limitada de memória por menos criação de recursos gráficos. O custo de cache inicial não está incluído no tempo após warm-up.

O teste de processamento continuou com atenuação de ruído sintético de 24,06 dB e 40 bytes gerenciados em 1.000 quadros. Isso confirma este fixture, não a qualidade subjetiva de fala. A medição anterior do app ao vivo foi ~0,67% de CPU / 75,8 MiB de working set durante 8 s; não se compara esse número com um app parado ou um teste sintético para alegar ganho total.

O FIFO ganhou um teste de 2.000 operações aleatórias contra uma fila de referência, incluindo escritas maiores que a capacidade, escritas vazias e leituras parciais, além dos testes de concorrência já existentes.

Também há uma simulação de 20 minutos com consumidor mais lento e pausas periódicas. Ela verifica que amostras antigas são descartadas e o backlog da fila principal permanece dentro de 1.440 amostras (30 ms). Não mede 20 minutos reais de chamada nem elimina buffers externos ao app; descartes podem causar artefatos e não substituem resampling adaptativo de clocks.

Para repetir as medições de componentes, com o app normal encerrado:

```powershell
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- --perf artifacts/performance.json
```

## VB-CABLE nesta máquina

O painel mostrou **Enable Loopback Streaming** marcado. A tentativa inicial na instância não elevada foi recusada e não alterou a configuração. A configuração foi então feita por um script PowerShell elevado, após a autorização do Windows, alterando somente `VBAudioCableWDM_LoopBack` de 1 para 0 nas chaves do fabricante:

```text
HKLM\SOFTWARE\VB-Audio\Cable
HKLM\SYSTEM\CurrentControlSet\Services\VB-Cable
```

A leitura posterior confirmou 0 em ambas. `VBAudioCableWDM_SR=48000` e `VBAudioCableWDM_Latency=7168` foram preservados. Snapshots em `artifacts/loopback-before.json` e `artifacts/loopback-after.json`. Essa configuração local não faz parte do executável distribuído.

Sessões de captura de loopback já abertas podem precisar ser reabertas; não houve reinicialização forçada do driver, dos programas de chamada ou do Windows. A ausência de duplicação em Discord/Meet/Parsec ainda depende de teste no compartilhamento real. Para reverter, reative a opção no painel do VB-CABLE como administrador.

## English

Version 0.1.1 replaces per-sample ring-buffer copies with up to two span copies, reuses a bounded set of tray icons, smooths the visible level meter at a nominal 33 ms cadence, repaints only on visible change, limits statistics formatting to 2 Hz and reduces stopped-state timer wakeups. The model and user audio/settings remain unchanged.

Warmed component measurements: a 480-sample queue write/read decreased from 5,916 ns to 623 ns; 1,000 tray updates from 1,378 ms to 809 ms, with managed allocations decreasing from 261,440 to 42,560 bytes. These are synthetic component measurements, not an app-wide CPU or real-call latency claim. Random FIFO/reference tests and existing DSP tests passed.

On this machine, the VB-CABLE loopback registry preference was changed from 1 to 0 in the two vendor keys, verified by readback, preserving sample rate and driver latency. Existing capture sessions may need reopening; screen-share duplication has not yet been validated in a live call. No forced driver/system restart was performed.
