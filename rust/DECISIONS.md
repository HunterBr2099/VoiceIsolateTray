# Architecture Decision Records (Rust Port)

## ADR-001: Pure Rust Windows Desktop App + CLI Diagnostics
Status: accepted (2026-12-23)
Context: VoiceIsolate Tray is a ~2.3k LOC C#/.NET 10 Windows tray app with `--diagnostics` and `--smoke-test` modes, plus probes/tests. The portable .NET build is ~112 MiB.
Decision: Rewrite the entire application in pure Rust (`x86_64-pc-windows-msvc`) under `rust/`, keeping the C# codebase as reference until cutover.
Consequences: Single self-contained portable `.exe` (~2-4 MiB) with zero .NET runtime requirement and identical user-facing behavior.

## ADR-002: Direct WASAPI / CoreAudio via `windows` crate
Status: accepted (2026-12-23)
Context: The C# app uses `NAudio.Wasapi` / `NAudio.CoreAudioApi` for 48 kHz mono float32 shared event-driven capture, render to virtual cable, optional 18% gain headphone monitor, device enumeration, session diagnostics, and `IMMNotificationClient`.
Decision: Use the official `windows` crate (`Win32::Media::Audio`, `Win32::System::Com`) directly for WASAPI capture/render loops, device enumeration, audio sessions, and endpoint change notifications.
Consequences: Full control over `IAudioClient` initialization, event-driven waits, `AUDCLNT_E_DEVICE_INVALIDATED` detection, and clean shutdown without third-party audio wrapper quirks.

## ADR-003: Native Win32 System Tray and Floating Panel UI
Status: accepted (2026-12-23)
Context: The C# app uses `Shell_NotifyIconW` (v4, fixed GUID), low-level mouse hook (`WH_MOUSE_LL`) for tray wheel scrolling, `RegisterHotKey`, `TaskbarCreated` recovery, and a lightweight WinForms panel with light/dark theme, custom level meter, and collapsible advanced settings.
Decision: Implement the tray icon (`Shell_NotifyIconW` + GDI/32-bit DIB icon cache + `WH_MOUSE_LL` + `RegisterHotKey` + native Win32 popup menu) and the floating panel using native Win32 controls and GDI/DWM via the `windows` crate.
Consequences: Preserves exact tray interactions (left/middle/right click, mouse wheel on icon, global hotkey), dark/light DWM titlebar support, and minimal binary size with zero GPU/WebView2 dependencies.

## ADR-004: Static RNNoise Compilation via `build.rs` (`cc`)
Status: accepted (2026-12-23)
Context: The C# app embeds `rnnoise.dll` and `rnnoise-avx2.dll` (built from `vendor/rnnoise/src/` + `native/rnn_optimized.c`) and extracts them to `%LocalAppData%\VoiceIsolateTray\native\<sha256>\`.
Decision: Compile `vendor/rnnoise/src/{denoise,rnn_data,pitch,kiss_fft,celt_lpc}.c` + `native/rnn_optimized.c` statically into the Rust binary via `cc` in `build.rs` with `/fp:precise` (no fast-math / FMA contraction).
Consequences: Eliminates runtime DLL extraction and hash verification overhead while keeping bit-compatible RNNoise v0.1 DSP behavior.

## ADR-005: Full Compatibility with Existing Settings, Auto-Start, and Diagnostics
Status: accepted (2026-12-23)
Context: Existing users have `%LocalAppData%\VoiceIsolateTray\settings.json`, `app.log`, HKCU `Run\VoiceIsolateTray`, single-instance mutex `Local\VoiceIsolateTray-33403EB8`, and `--diagnostics <path>`.
Decision: Preserve exact JSON field names (PascalCase via `serde`), validation bounds, atomic write (`settings.json.tmp` -> `settings.json`), HKCU auto-start format (`"<exe>" --tray`), mutex name, tray GUID (`33403EB8-4BD9-4494-B5EF-C8719CE60FE3`), and diagnostics JSON schema.
Consequences: Drop-in replacement for existing installations.

## ADR-006: Workspace Layout and Phased Verification
Status: accepted (2026-12-23)
Context: Porting cleanly requires verifying DSP/queue/settings, WASAPI audio engine, and Win32 tray/UI in order.
Decision: Organize `rust/` as a Cargo workspace with `crates/rnnoise-sys` (static C build + FFI), `crates/core` (DSP, AudioQueue, Settings, AudioDevices, AudioEngine, Diagnostics), and `crates/app` (Win32 TrayIcon, Panel, TrayApplication, CLI modes + probes).
Consequences: Core DSP and settings can be unit-tested independently of GUI/hardware, and probes (`--self-test`, `--diagnostics`, `--smoke-test`) validate end-to-end behavior.
