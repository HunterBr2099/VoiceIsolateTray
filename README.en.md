# VoiceIsolate Tray

A Windows 10/11 x64 tray application: **physical microphone → local RNNoise → virtual cable → calling app**.

[Documentação em português](README.md). [Architecture and design decisions (C#)](docs/ARCHITECTURE.md). [Rust port ADRs](rust/DECISIONS.md).

### Version **0.2.1 (Pure Rust — recommended)**
Complete **pure Rust** rewrite under [`rust/`](rust/) producing a **single ~800 KB portable `.exe`** (no .NET runtime, no runtime DLL extraction):
- **Statically linked RNNoise v0.1** (`vendor/rnnoise` + `native/rnn_optimized.c`) with **runtime AVX2 dispatch** (`is_x86_feature_detected!("avx2")`) and automatic x64 fallback.
- **Direct event-driven shared WASAPI** via the official `windows` crate, backed by a **wait-free SPSC ring buffer** and 2-minute automatic reconnect on `AUDCLNT_E_DEVICE_INVALIDATED`.
- **Custom SDF anti-aliased dark/light launcher UI** with per-monitor DPI scaling, pill toggle switches, custom slider, **Studio / Advanced** segmented tabs, live editable global hotkey, contextual hover hints, and drop-in compatibility with existing `settings.json`, HKCU autostart, and `--diagnostics`.
- **Build from source (Rust):**
  ```powershell
  cd rust
  cargo test --workspace
  cargo build --release
  # Output: rust\target\release\VoiceIsolateTray.exe
  ```

> The earlier C#/.NET 10 implementation (`v0.1.x`) remains in the repository root as reference.

Version **0.1.3** (C#): contiguous-memory RNNoise kernels, automatic AVX2 selection and fewer UI updates while minimized. On this machine's Ryzen 5 4500, native median time fell from 0.143 to 0.070 ms/frame, with identical output in the differential fixture. [Measurements and limits](docs/HARDWARE-TUNING.md). Includes 0.1.2 taskbar/window controls and close-to-tray. [Earlier optimizations and loopback configuration](docs/OPTIMIZATION.md). A 20-minute simulated drift/stall check verifies bounded application backlog; OBS/driver/call buffers remain independent.

## What is implemented

This is a working first core, with real native RNNoise inference, shared WASAPI capture/render, a native notification icon and a compact WinForms panel. It does not install or create a driver.

- Left click opens/restores the window; middle click toggles suppression; right click opens quick actions.
- Scroll over the tray icon changes strength by 5%. The global shortcut defaults to Ctrl+Alt+N and is configurable.
- The live tray icon shows RMS input activity, stopped/live/bypass/muted state, and blue when estimated attenuation is at least 10 dB.
- Strength is a 0–100% aligned dry/wet blend with Off/Low/Medium/High/Ultra presets. These are blend levels, not different trained models.
- Speech focus adds a smoothed VAD gate. **RNNoise cannot distinguish your voice from another speaker. Target-speaker isolation is not implemented.**
- Monitoring uses a separate physical headphone endpoint, starts at 18% stream gain and requires headphone confirmation. It is never restored at startup.
- The default screen-sharing setting blocks monitoring. **It cannot prevent other applications from capturing the virtual render stream.**
- Real process CPU usage, estimated latency, DSP callback duration, underrun reads and dropped samples are shown in the panel.
- Automatic/manual Portuguese and English; system/light/dark theme; 10/20/40 ms requested WASAPI buffers.
- Optional Windows startup through HKCU, with an independent opt-in for resuming microphone capture.
- Local diagnostics, bounded logs, single instance, cleanup on errors and suspension, Explorer taskbar icon restoration.

The resizable window has native minimize, maximize/restore and close buttons, a taskbar button and an application icon. It requests rounded corners and a system backdrop on supported Windows 11 builds. An opaque accessible fallback is used; exact acrylic/mica translucency is not guaranteed by this WinForms implementation.

Automatic updates, a custom signed virtual driver, full speaker separation and production certification of every latency/compatibility target are **not implemented**.

## Quick start

1. Have a compatible virtual cable driver already installed. The app never installs or redistributes VB-CABLE. See the [manufacturer's instructions](https://vb-audio.com/Cable/).
2. Run `VoiceIsolateTray.exe` and find its icon in the tray or hidden-icons area.
3. Select a **physical microphone** and the virtual cable's **playback** endpoint.
4. With standard VB-CABLE, select **CABLE Input**, preferably the ordinary endpoint rather than **CABLE In 16ch**.
5. Start the microphone and enable suppression.
6. In Discord, Meet, Zoom, Teams or OBS, select **CABLE Output** as the microphone. Keep physical headphones/speakers as Windows and call **output**.

The names refer to the cable: the app writes to *Input*, the caller reads *Output*. No endpoint named “VoiceIsolate Virtual Microphone” is automatically created. You may rename the recording endpoint in Windows yourself.

Turning **suppression off** keeps the microphone live through bypass. **Mute** sends silence, with some previously buffered audio potentially still in flight. **Stop microphone** ends capture and releases endpoints. **Minimize** keeps the taskbar button; **maximize/restore** uses the available desktop area. **X** or **Alt+F4** hides the window without stopping audio. Reopen it from the tray or by running the executable again. Losing focus no longer hides it. Choose **Exit** from the tray menu to quit. `--tray` launches hidden and is used by Windows autostart.

Capture is not started automatically on first launch. Autostart and resume-capture are separate choices. Missing saved devices are never silently replaced with another microphone. A selected cable that is a Windows default render device is refused to avoid mixing desktop sound into the microphone route.

## Doubled voice during screen sharing

Screen/audio capture may include the virtual cable's **playback** stream as well as the call's microphone stream. This can cause duplication **without monitoring**. Changing cable brands does not universally prevent this.

The [official VB-CABLE manual, page 13](https://vb-audio.com/Cable/VBCABLE_ReferenceManual.pdf) documents **Options → Enable Loopback Streaming** in the driver's control panel. This controls capture of the playback endpoint and is enabled by default according to the manual. Disabling it is a mitigation to test if the sharing tool captures that endpoint. Administrator rights and restarting applications may be needed. Keep the previous value for rollback. VoiceIsolate does not modify this driver setting and cannot guarantee that it affects every capture mechanism.

For Discord/Meet:

1. Keep call input on the cable's recording endpoint and call output on physical headphones.
2. Test one screen share with **system audio disabled**. If duplication stops, that points to the sharing path as the extra route.
3. Share only the intended application's/tab's audio when possible, or exclude `VoiceIsolateTray.exe` if the sharing application supports process exclusions.
4. Check the Windows mixer: communication apps should not render into the microphone cable.
5. Evaluate the driver's loopback setting and repeat the test.

The Parsec documentation specifically says its **New** Echo Cancelling mode can capture all audio outputs, including virtual devices. Review the [official explanation](https://support.parsec.app/hc/en-us/articles/32381681933204-Eliminating-Sound-Echo-While-Co-Op-ing-With-Friends) and [advanced options](https://support.parsec.app/hc/en-us/articles/32381443626516-All-Advanced-Configuration-Options). One process exclusion may not remove several independent processes at once. Google's [device-audio sharing announcement](https://workspaceupdates.googleblog.com/2025/12/share-devices-audio-when-presenting.html?hl=en) explains the additional system-audio path in Meet.

The app includes this guidance under **Advanced → Help: doubled voice while sharing**. Its screen-sharing switch **only blocks its own monitoring**. There is no universal capture-exclusion API enforced by this application.

## Runtime, portability and privacy

A normal user-mode executable cannot create a global WASAPI microphone endpoint by itself. A virtual driver is a separate prerequisite, potentially requiring administrator rights and reboot. Existing compatible render endpoints can be used. Device-name detection is only a hint; unrecognized outputs require explicit confirmation that they are virtual, not speakers. Known virtual capture names are rejected to reduce feedback loops.

Two single-file builds are supported:

| Build | Requirement |
|---|---|
| `dist/portable/VoiceIsolateTray.exe` | Includes the .NET runtime; larger, no runtime installation needed |
| `dist/runtime-required/VoiceIsolateTray.exe` | Smaller; requires .NET Desktop Runtime 10 x64 |

Both contain the trained RNNoise model and native library. No Python, ONNX runtime, MSYS2, service or model download is required on the user's machine. The native library uses Windows/UCRT dependencies. .NET native runtime components use the standard single-file extraction cache. RNNoise is verified/extracted to `%LOCALAPPDATA%\VoiceIsolateTray\native\<SHA256>\rnnoise.dll` and loaded using an absolute path.

Processing is completely local. The application has no HTTP client, telemetry, audio recording or network sender. The selected calling app may transmit the cable audio. Diagnostic JSON contains local device names/IDs and render-session process names, not audio samples; review it before sharing. Technical logs rotate at approximately 256 KB, with one previous log.

Preferences and diagnostics live under `%LOCALAPPDATA%\VoiceIsolateTray`. Autostart uses `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Moving the executable requires updating autostart. Disable autostart before deleting the app if it was enabled.

## Build

Requirements: Windows x64, .NET SDK 10 x64, PowerShell, MSYS2 UCRT64 GCC. Validate the intended Windows/.NET support combination before distributing to older Windows versions.

Install GCC in an MSYS2 UCRT64 terminal if needed:

```sh
pacman -S --needed mingw-w64-ucrt-x86_64-gcc
```

From the project root in PowerShell:

```powershell
# Native library + self-checks + self-contained executable
.\scripts\build.ps1

# Small build requiring an installed Desktop Runtime
.\scripts\build.ps1 -FrameworkDependent

# Native library only, optional compiler path
.\scripts\build-native.ps1 -Gcc 'C:\msys64\ucrt64\bin\gcc.exe'

dotnet build -c Release
dotnet run --project VoiceIsolateTray.csproj -c Release
```

If `.tools\dotnet\dotnet.exe` exists in this working copy, the build script uses it. That ignored folder is only a local development tool, not part of the app. In a clean copy, install the official SDK/use one on PATH. The scripts do not download tools automatically.

RNNoise **v0.1**, commit `2cb77862b17c43eb78e4ed0531763f3e7854e49b`, is vendored unchanged, including model weights. It is a deliberately small classic baseline, not the newest RNNoise model. Five upstream translation units and `native/rnn_optimized.c` are compiled; the latter adapts upstream `rnn.c` loop order and retains its BSD notice. Embedded x64 and AVX2 builds are selected after CPU/OS support detection. `NAudio.Wasapi` and transitive `NAudio.Core` **2.2.1** are intentionally pinned, with NuGet lock files. Do not enable aggressive WinForms trimming.

## Validation

```powershell
New-Item -ItemType Directory -Path artifacts -Force | Out-Null
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- artifacts/benchmark.json

# Enumerates devices/sessions, without starting capture
.\dist\portable\VoiceIsolateTray.exe --diagnostics C:\temp\voice-diagnostics.json

# Opens the panel for one second; no audio or preference/startup changes
.\dist\portable\VoiceIsolateTray.exe --smoke-test C:\temp\voice-panel.png

# Optional 5-second real microphone probe, discarded locally; ONLY silence goes to cable
dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- --probe artifacts/hardware-probe.json
```

Output directories must already exist. GUI executables may return immediately in PowerShell; use `Start-Process -Wait` when collecting reports.

Self-checks cover bounded/concurrent queues, wraparound, offsets, underruns, frame fragmentation, invalid samples, aligned bypass, strength limits, VAD stability, synthetic noise reduction, managed allocations and failed-start cleanup. The UI smoke test exercises creation/destruction, not every physical tray gesture. The optional hardware probe requires an available physical mic and ordinary `CABLE Input`. It processes real audio locally and discards it; cable playback receives only silence.

[Validation results from this machine](docs/VALIDATION.md) distinguish offline DSP timing from hardware probing. Neither test establishes end-to-end latency, speech quality or screen-sharing behavior.

**Under 30–40 ms and under 5–8% CPU are targets, not guarantees.** Displayed latency is the sum of requested capture/render buffers, 10 ms worst-case frame accumulation, 10 ms RNNoise delay, and current output queue time. Actual driver buffers can differ; hardware, the far cable endpoint and the call's codec/network are excluded. CPU is process CPU time divided by elapsed time and logical processor count, i.e. total machine capacity rather than one core.

Queues drop the oldest samples when full, preventing unbounded delay. Independent device clocks can still cause drops or silence insertion; adaptive clock resampling is not implemented. `↓` counts underrun reads, `↑` counts dropped samples. Larger 20/40 ms requested buffers may improve stability at the cost of latency; stop/start audio after changing them.

## Monitoring and recovery

Monitoring is off initially. Disable the screen-sharing monitor block, choose a physical headphone endpoint in Advanced, then confirm headphone use. Gain is per stream and does not change Windows master volume. There is no acoustic echo canceller, so speaker selection or return paths in another app can still create feedback.

If Windows invalidates the active microphone, VoiceIsolate waits up to two minutes for the same capture endpoint and a safe return to the same virtual output. You can cancel from the panel or tray. Mute is retained; monitoring is not restarted. If the device ID changes, the PC sleeps or another stream fails, start manually. Shortcut conflicts are reported and do not override other apps' shortcuts. Tray scrolling uses a low-level hook only for mouse-wheel messages over the icon; it does not store cursor movements, intercept keys or consume events. If the hook is unavailable, the slider remains usable.

## Source layout

`Core` contains WASAPI lifecycle, bounded queues, frame processing, verified native loading, settings and diagnostics. `Platform` contains the Win32 tray/hotkey/wheel integration. `UI` contains the panel and bilingual strings. `TrayApplication` coordinates lifetime, menu actions and metrics. `tests` provides executable assert-based checks and the optional hardware probe. `scripts` builds the native library and publishes executables. `vendor/rnnoise` contains original code/model/licenses. See [the architecture](docs/ARCHITECTURE.md) for the complete data flow and decisions.

## Future work

1. Real target-speaker extraction with local enrollment/embedding, evaluated for distortion, leakage and latency.
2. Compare modern RNNoise and DeepFilterNet/ONNX with consented speech fixtures; use GPU only if measurements justify it.
3. A separate properly signed SysVAD-based virtual driver project.
4. IAudioClient3/MMCSS, adaptive clock drift correction and acoustic end-to-end measurement.
5. Fully composed acrylic, high-contrast accessibility and comprehensive Windows/DPI/Explorer gesture coverage.
6. Opt-in GitHub Releases updater with a real repository, signed manifest, hashes and rollback.
7. Explicit opt-in offline processing/recording; no silent recording.

## Licenses

Application: MIT. RNNoise: BSD notices retained in the vendor tree. NAudio: MIT. .NET and third-party notices are embedded in `THIRD_PARTY_NOTICES.txt` and available from the tray menu. VB-CABLE/other driver terms are separate; no driver is redistributed.
