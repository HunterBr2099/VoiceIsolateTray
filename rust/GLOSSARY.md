# Glossary (C# -> Rust)

| C# Term / Type | Meaning | Rust Equivalent |
|---|---|---|
| `NativeDenoiser` | RNNoise v0.1 state wrapper (480-sample frames, PCM16 float scale) | `rnnoise_sys::Denoiser` (`crates/rnnoise-sys`) |
| `FrameProcessor` | 480-sample accumulator, 1-frame dry delay, smoothed wet/dry + VAD gate | `voiceisolate_core::processor::FrameProcessor` |
| `AudioQueue` | Bounded lock-guarded ring buffer (zero-fill underruns, drop oldest overflow) | `voiceisolate_core::queue::AudioQueue` |
| `Settings` | `%LocalAppData%\VoiceIsolateTray\settings.json` + HKCU auto-start | `voiceisolate_core::settings::Settings` |
| `AudioDevice` / `AudioDevices` | Active WASAPI endpoints, virtual cable name heuristic, auto-start check | `voiceisolate_core::devices::{AudioDevice, list_devices, ...}` |
| `AudioDeviceNotifications` | `IMMNotificationClient` callback for hotplug / state changes | `voiceisolate_core::notifications::DeviceNotifier` |
| `AudioEngine` | Event-driven WASAPI capture + render + 18% gain headphone monitor | `voiceisolate_core::engine::AudioEngine` |
| `Diagnostics` | JSON diagnostic snapshot (process metrics, endpoints, render sessions) | `voiceisolate_core::diagnostics::save_diagnostics` |
| `TrayIcon` | Win32 message window, `Shell_NotifyIconW` v4, `WH_MOUSE_LL`, `RegisterHotKey` | `voiceisolate_tray::tray::TrayIcon` |
| `PanelForm` | Resizable Win32 floating panel (PT/EN, light/dark, level meter, advanced) | `voiceisolate_tray::panel::PanelWindow` |
| `Strings` | PT-BR / EN localization dictionary with auto OS language detection | `voiceisolate_tray::strings::Strings` |
| `TrayApplication` | Main UI thread coordinator, 33/100/1000 ms timer, reconnect loop, menu | `voiceisolate_tray::app::TrayApp` |
