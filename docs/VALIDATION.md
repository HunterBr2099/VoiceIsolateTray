# Validação local / Local validation

Data local: **23/10/2026**, America/Sao_Paulo. Leituras pontuais desta máquina, não garantias para outro equipamento.

Este relatório registra a entrega inicial 0.1.0. As alterações e medições da versão 0.1.1, incluindo a configuração local do loopback, estão em [OPTIMIZATION.md](OPTIMIZATION.md).

## Build e empacotamento

- Windows x64, versão reportada pelo host: `10.0.26300.0`.
- 12 processadores lógicos reportados.
- SDK .NET local: `10.0.402`.
- `dotnet build -c Release`: **0 avisos, 0 erros**.
- `scripts/build.ps1`: biblioteca nativa, self-checks e publicação autossuficiente concluídos.
- `scripts/build.ps1 -FrameworkDependent -SkipTests`: publicação menor concluída após os mesmos testes de código.
- Executável autossuficiente: **116.892.764 bytes**, aproximadamente **111,5 MiB**.
- Executável dependente do Desktop Runtime 10 x64: **955.330 bytes**, aproximadamente **0,91 MiB**.
- A pasta de publicação portátil contém somente `VoiceIsolateTray.exe`, incluindo runtime, código, RNNoise e avisos de licença embutidos.
- Inspeção das dependências da DLL RNNoise: Windows/UCRT; sem DLL de MSYS2, GCC ou Python necessária no usuário final.
- As duas variantes foram verificadas com smoke test de UI e diagnóstico. Consulte `artifacts/release-checks.json` nesta cópia para hashes/retornos.

## Self-checks automáticos

Todos passaram:

1. Fila FIFO limitada, wraparound, offsets, overflow com descarte do mais antigo e zero-fill no underrun.
2. Produção/consumo concorrentes, preservando limite da fila.
3. Carregamento nativo real, quadros fragmentados e amostras NaN/infinito/fora de faixa.
4. Limites de intensidade e bypass preservando o original com atraso de um quadro após a transição.
5. Atenuação de ruído branco sintético determinístico e limite de alocações gerenciadas no caminho do frame.
6. Estabilidade do VAD/foco de fala em silêncio.
7. Inicialização inválida não deixa o engine ativo e a parada repetida é segura.

Último benchmark de publicação, arquivo `artifacts/benchmark.json`:

| Medida | Resultado |
|---|---:|
| Áudio sintético representado | 10 s / 1.000 quadros |
| Tempo de processamento offline | 338,07 ms |
| Média de tempo por quadro | 0,338 ms |
| Fator de tempo real | 0,0338 |
| Alocação gerenciada após warm-up | 40 bytes em 1.000 quadros |
| Atenuação do ruído branco sintético | 24,06 dB |

O fator de tempo real é tempo de execução offline dividido pela duração representada. Não é uso total do app e não mede latência. A redução de ruído sintético não mede preservação/inteligibilidade da fala. Os 40 bytes incluem o objeto Stopwatch do próprio teste; não houve alocação por quadro observada nessa execução.

## Sonda de dispositivos reais

Arquivo `artifacts/hardware-probe.json`:

| Medida | Resultado |
|---|---:|
| Captura | Microfone (2- Fuxi-H3 Plus) |
| Saída inicializada | CABLE Input (VB-Audio Virtual Cable) |
| Intervalo | 5,114 s |
| Amostras capturadas | 240.480 |
| Quadros processados | 501 |
| DSP médio por quadro | 0,278 ms |
| CPU da sonda / capacidade total da máquina | 0,637% |
| Buffers solicitados | 10 ms de captura / 10 ms de reprodução |

**O áudio real foi processado e descartado localmente. Somente silêncio foi enviado ao cabo virtual.** Nenhuma gravação de áudio foi feita. A CPU inclui a sonda de captura/DSP/reprodução silenciosa e não inclui uma sessão longa com UI animada e chamada. Os tamanhos solicitados não são uma medição dos buffers reais do driver.

O teste usa as mesmas classes WASAPI e o mesmo FrameProcessor, mas não encaminha voz capturada à chamada. A rota normal completa com fala ainda precisa ser revisada pelo usuário em uma chamada/teste consentido.

## UI, diagnósticos e roteamento

- A UI real foi criada, exibida por um segundo e destruída em smoke test, com retorno 0. O modo não inicia áudio, grava preferências nem configura auto-start/hotkey.
- Imagem do painel gerada por `DrawToBitmap` em `artifacts/panel.png`, inspecionada visualmente: controles principais, dispositivo comum do cabo, estados e rodapé legíveis no tamanho testado.
- Diagnóstico enumerou microfone/headset Fuxi-H3, os endpoints comuns e de 16 canais do VB-CABLE e as sessões de reprodução.
- Na leitura de diagnóstico, a saída padrão era o headset físico; Discord/navegador estavam no headset, e não havia sessão ativa reproduzindo voz no cabo. Isso é somente um snapshot e não reproduz o estado durante o compartilhamento relatado.
- Nenhuma configuração de Discord, Meet, Parsec, driver, volume global ou saída padrão foi alterada.
- O manual do fabricante descreve a opção de loopback do VB-CABLE. A orientação foi incorporada ao app/README; sua eficácia no cenário do usuário ainda não foi testada.

## Não verificado

- Latência física ponta a ponta e cumprimento de <30–40 ms.
- Chamadas/transmissões reais em Discord, Google Meet, Parsec, Teams, Zoom, navegador ou OBS.
- Correção da duplicação durante o compartilhamento, com o estado real de loopback do driver.
- Qualidade subjetiva e preservação de fala em ruído, música, teclados e múltiplos locutores.
- Seleção real de fones/risco acústico, retorno externo ao app, AEC.
- Todos os gestos físicos da bandeja, políticas de hook, recuperação após Explorer e perda de dispositivo em execução prolongada.
- Troca manual de temas/idiomas, alto contraste, leitores de tela e vários monitores/DPI.
- Windows 10 em outra máquina, assinatura Authenticode, SmartScreen e distribuição pública.
- Auto-start real após login, suspensão/reinício durante chamada e estabilidade/deriva em sessões longas.

## English

Local checks passed on Windows x64, 12 logical CPUs, using .NET SDK 10.0.402. The self-contained executable is 116,892,764 bytes; the runtime-dependent build is 955,330 bytes. Both variants were checked with diagnostic and UI smoke modes.

The publication self-check benchmark processed 1,000 synthetic 10 ms frames in 338.07 ms, with 40 measured managed bytes after warm-up and 24.06 dB broadband synthetic noise attenuation. This is not speech-quality evaluation, app-wide CPU or end-to-end latency.

The separate live probe captured/processed 501 frames from the Fuxi-H3 microphone over 5.114 seconds, averaging 0.278 ms DSP per frame and 0.637% of total machine CPU capacity. **Real microphone audio was discarded locally; only silence was sent to CABLE Input.** No audio was saved or routed into a call.

Real calls, end-to-end latency, screen-share duplication fixes, all physical tray gestures, long-term clock drift, multi-DPI/Windows 10 coverage and acoustic feedback remain unverified. No driver/calling-app/default-device settings were changed. See the Portuguese tables above and the local JSON reports for exact measurements and limitations.
