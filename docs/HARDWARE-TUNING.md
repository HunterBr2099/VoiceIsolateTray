# Ajuste de hardware — 0.1.3 / Hardware tuning

## Português

Medição local em 23/10/2026: AMD Ryzen 5 4500, 6 núcleos/12 threads, 48 GB RAM, Radeon RX 7600. O app continua processando na CPU. Os testes não demonstram um limite absoluto de otimização nem certificam todas as chamadas.

| RNNoise nativo | Mediana por quadro de 10 ms |
|---|---:|
| Original distribuído na 0.1.2 | 0,142969 ms |
| Loops contíguos, x64 | 0,076518 ms |
| Loops contíguos, AVX2 ajustado para Zen 2 | 0,069703 ms |

Redução de **51,25% no tempo do núcleo nativo**, aproximadamente 2,05 vezes mais rápido neste teste. Cada biblioteca passou por sete rodadas intercaladas de 2.048 quadros. Comparação de 983.040 amostras por implementação e 2.048 probabilidades de fala: diferença zero em relação à biblioteca anterior. A igualdade é comprovada para esta entrada sintética; não equivale a uma avaliação perceptual de toda fala possível. Relatório: `artifacts/native-kernel-final.json` na cópia de desenvolvimento.

O maior ganho veio de reorganizar os loops das camadas densas/GRU para ler pesos contíguos, mantendo a ordem de acumulação de cada neurônio. `native/rnn_optimized.c` deriva de `vendor/rnnoise/src/rnn.c`, com licença BSD preservada. Os cinco demais arquivos originais e o modelo não foram modificados.

O build produz dois recursos embutidos. Flags comuns: `-O3 -shared -static-libgcc -ffp-contract=off`; o recurso AVX2 acrescenta `-mavx2 -mtune=znver2`. Não usa fast-math, afinidade forçada ou prioridade realtime. A seleção usa `Avx2.IsSupported`, incluindo suporte do sistema operacional, e mantém alternativa x64. LTO foi comparado e descartado por não melhorar esta medição. As opções de compilação estão em `scripts/build-native.ps1`.

O painel minimizado também deixa de repintar controles a cada 33 ms. A bandeja mantém o medidor até 10 Hz; a captura não muda de frequência ao minimizar. Preferências, buffers e configuração do cabo são preservados.

Para repetir a comparação, conserve a DLL anterior como baseline e execute:

```powershell
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- --native-bench artifacts/comparison.json caminho/baseline.dll native/rnnoise.dll native/rnnoise-avx2.dll
```

O teste falha se qualquer amostra ou probabilidade de fala diferir. A saída apresenta duração mínima, máxima e mediana. Os testes funcionais também devem ser executados com AVX2 e com `DOTNET_EnableAVX2=0`, verificando o backend impresso.

Esses tempos medem apenas o DSP offline. Não são redução de latência da chamada nem de 51% na CPU total do app. Buffers do Windows, cabo e programa de chamada continuam independentes. O teste WASAPI de cinco segundos processa o microfone localmente e descarta sua saída; somente silêncio é enviado ao cabo. Ele não valida estabilidade durante horas, qualidade de voz ou compartilhamento em Discord/Meet/Parsec.

No teste WASAPI desta versão: Fuxi-H3 Plus, 499 quadros em 5,05 segundos, DSP médio de 0,105 ms/quadro e CPU do processo de teste em 0,129% da capacidade total da máquina. Não representa a CPU do aplicativo completo durante uma chamada. Evidência: `artifacts/hardware-probe-0.1.3.json`. Os testes funcionais passaram tanto no backend AVX2 quanto em x64 com AVX2 desabilitado; mantiveram 24,06 dB de redução no ruído sintético e 40 bytes de alocação gerenciada na medição de 1.000 quadros.

## English

Measured locally on 2026-10-23 with a Ryzen 5 4500 (6 cores/12 threads), 48 GB RAM and RX 7600. Processing remains on CPU. Seven interleaved rounds of 2,048 frames gave native medians of **0.142969 ms** (previous build), **0.076518 ms** (optimized x64), and **0.069703 ms** (optimized AVX2): **51.25% less native processing time**, about 2.05 times faster for this fixture.

Each optimized implementation matched the previous library's 983,040 output samples and 2,048 VAD values exactly. This is fixture equivalence, not proof for every possible signal or a perceptual speech-quality test. The benchmark fails on any mismatch.

Dense/GRU loops now traverse contiguous weights while preserving each neuron's accumulation order. Model weights and vendored originals are unchanged; the BSD-derived implementation is `native/rnn_optimized.c`. Both embedded builds use `-O3 -ffp-contract=off`; the AVX2 resource adds `-mavx2 -mtune=znver2`. CPU/OS capability checks select it automatically, with x64 fallback. No fast-math, forced affinity or realtime process priority. LTO was tested and omitted because it did not improve the measurement.

Minimized windows also skip 30 Hz control updates while the active tray meter continues at up to 10 Hz. User settings and requested audio buffers are preserved. Native speed gains do not establish end-to-end latency or an equivalent reduction in total app CPU. Five-second live capture probes discard microphone output and send only silence into the cable; long calls, screen sharing and speech quality require separate validation.

The live Fuxi-H3 Plus probe processed 499 frames in 5.05 seconds: 0.105 ms/frame mean DSP time and 0.129% of whole-machine CPU for the test process. This excludes the full application's UI and calls. Functional checks passed with AVX2 enabled and disabled, retaining 24.06 dB synthetic noise reduction and 40 measured managed allocation bytes over 1,000 frames.
