# Port Map: VoiceIsolate Tray (C# -> Rust)

Goal: Standalone pure-Rust Windows desktop tray app (`VoiceIsolateTray.exe`) replacing the C#/.NET 10 implementation while preserving behavior, settings, and diagnostics compatibility.

## ADRs
See [DECISIONS.md](DECISIONS.md) (ADR-001 through ADR-006).

## Units

| Wave | Unit | Rust Crate / Module | State |
|---|---|---|---|
| 0 | `native/rnn_optimized.c` + `vendor/rnnoise` | `rust/crates/rnnoise-sys` | done |
| 0 | `Core/AudioQueue.cs`, `Core/FrameProcessor.cs`, `Core/Settings.cs` | `rust/crates/core` | done |
| 1 | `Core/AudioDevices.cs`, `Core/AudioDeviceNotifications.cs`, `Core/AudioEngine.cs`, `Core/Diagnostics.cs` | `rust/crates/core` | done |
| 2 | `Platform/TrayIcon.cs`, `UI/Strings.cs`, `UI/PanelForm.cs`, `TrayApplication.cs`, `Program.cs` | `rust/crates/app` | done |
| 3 | Tests, DSP self-check, `--diagnostics`, `--smoke-test`, release build | `rust/crates/*` | done |

## Out of Scope
- Kernel virtual audio driver creation (VB-CABLE remains an external driver).
- Speaker separation (RNNoise v0.1 provides noise suppression + VAD gate only).
- Network auto-updater.
