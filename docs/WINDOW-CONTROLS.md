# Janela e bandeja / Window and tray — 0.1.2

23/10/2026. A pedido do usuário, o app passou a ter uma janela normal na barra de tarefas, além do ícone de bandeja.

- **Minimizar** mantém o botão da janela na barra de tarefas.
- **Maximizar/restaurar** usa a área de trabalho disponível, com controles que acompanham a largura.
- **X / Alt+F4 / Esc** escondem a janela; o processo e o áudio já iniciado continuam na bandeja.
- Clique esquerdo na bandeja ou execute o app novamente para abrir/restaurar a mesma instância.
- A janela não se esconde ao perder foco e não fica forçada acima de outras janelas.
- **Sair** no menu da bandeja continua sendo a forma de encerrar o app.
- O início automático usa `--tray`, preservando o comportamento discreto no login. Abrir o executável manualmente mostra a janela.

A preferência local `IsPromoted=1` foi configurada somente para o GUID/entrada de bandeja deste app, a pedido do usuário. Não foi habilitada a exibição de todos os outros ícones. Isso é uma configuração deste computador, não uma imposição do executável distribuído.

## Verificações

- Build Release: sem avisos/erros.
- Teste de janela em thread STA: botões nativos, taskbar, maximizar, expandir controles, fechar sem `Dispose`, preservar maximização ao reabrir, minimizar e restaurar, ativação da instância única.
- Smoke test e diagnóstico das duas variantes publicadas: passaram.
- No executável instalado, o X removeu a janela da lista visível e o processo original permaneceu ativo. A segunda execução terminou com retorno 0 e reabriu a janela do mesmo processo, sem criar outra instância.
- JSON de configurações do usuário preservado byte a byte. Auto-start já habilitado recebeu apenas o argumento `--tray`, sem mudar seu estado habilitado.
- A captura não foi iniciada durante os testes. Não houve alteração de modelo, buffers, filtro ou driver, nem teste de chamada nesta etapa.
- Evidências locais: `artifacts/window-controls.png`, `artifacts/*-window-controls.png`, `artifacts/window-controls-release.json`.

Para repetir o teste de janela, com o app normal encerrado:

```powershell
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- --window-check artifacts/window-controls.png
```

## English

Version 0.1.2 provides a standard resizable taskbar window with native minimize, maximize/restore and close controls. Closing hides the window without exiting the process or stopping active audio. Tray click or running the executable again restores the existing instance. Losing focus no longer hides the window. Exit from the tray menu quits the application. Windows autostart uses `--tray` to remain unobtrusive.

STA window contract tests, both published UI smoke/diagnostic modes and a real installed-process close/reopen check passed. User audio settings were preserved byte-for-byte. Only this app's local tray visibility preference was promoted; no global show-all-icons setting was applied. Audio capture/call tests were not repeated for this UI-only change.
