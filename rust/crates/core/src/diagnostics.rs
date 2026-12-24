use crate::devices::{
    AudioDevice, DataFlow, create_enumerator, default_outputs, get_friendly_name, list_devices,
};
use crate::engine::AudioEngine;
use rnnoise_sys::Denoiser;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, AudioSessionStateInactive,
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume, eRender,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32,
};
use windows::core::{Interface, PWSTR};

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct AudioDiagnostics {
    running: bool,
    sample_rate: u32,
    channels: u16,
    frame_ms: u32,
    algorithmic_delay_ms: u32,
    dsp_ms_per_callback: Option<f64>,
    estimated_latency_ms: Option<f64>,
    estimate_basis: &'static str,
    estimate_excludes: &'static str,
    dropped_samples: Option<u64>,
    underrun_reads: Option<u64>,
    monitoring: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct RenderSessionRow {
    endpoint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    process: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    muted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    peak: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct DiagnosticsReport {
    app: &'static str,
    version: &'static str,
    timestamp_unix: u64,
    os: &'static str,
    architecture: &'static str,
    logical_processors: usize,
    selected_dsp_backend: &'static str,
    native_dsp_loaded: bool,
    working_set_mi_b: f64,
    cpu_percent_of_whole_machine: f64,
    audio: AudioDiagnostics,
    capture_devices: Vec<AudioDevice>,
    render_devices: Vec<AudioDevice>,
    defaults: Vec<String>,
    audio_recorded_or_transmitted: bool,
    render_sessions: Vec<RenderSessionRow>,
}

pub fn save_diagnostics(
    path: &Path,
    engine: Option<&AudioEngine>,
    cpu_percent: f64,
) -> std::io::Result<()> {
    let running = engine.map(|e| e.running()).unwrap_or(false);
    let report = DiagnosticsReport {
        app: "VoiceIsolate Tray",
        version: env!("CARGO_PKG_VERSION"),
        timestamp_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        os: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        logical_processors: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        selected_dsp_backend: Denoiser::backend_name(),
        native_dsp_loaded: true,
        working_set_mi_b: current_working_set_mib(),
        cpu_percent_of_whole_machine: cpu_percent,
        audio: AudioDiagnostics {
            running,
            sample_rate: 48_000,
            channels: 1,
            frame_ms: 10,
            algorithmic_delay_ms: 10,
            dsp_ms_per_callback: engine.map(|e| e.dsp_ms()),
            estimated_latency_ms: if running {
                engine.map(|e| e.estimated_latency_ms())
            } else {
                None
            },
            estimate_basis: "Requested capture/render buffers + frame accumulation + model delay + current queue",
            estimate_excludes: "Actual driver/hardware deviations, far cable endpoint, communications application",
            dropped_samples: engine.map(|e| e.dropped_samples()),
            underrun_reads: engine.map(|e| e.underruns()),
            monitoring: engine.map(|e| e.monitoring()).unwrap_or(false),
        },
        capture_devices: list_devices(DataFlow::Capture).unwrap_or_default(),
        render_devices: list_devices(DataFlow::Render).unwrap_or_default(),
        defaults: default_outputs(),
        audio_recorded_or_transmitted: false,
        render_sessions: collect_render_sessions(),
    };

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(path, json)
}

fn current_working_set_mib() -> f64 {
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    if ok.is_ok() {
        counters.WorkingSetSize as f64 / 1_048_576.0
    } else {
        0.0
    }
}

fn process_name_for_pid(pid: u32) -> String {
    if pid == 0 {
        return "System".to_string();
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return "Exited".to_string();
        };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        if ok.is_ok() && len > 0 {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Path::new(&full)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(full)
        } else {
            "Unknown".to_string()
        }
    }
}

fn collect_render_sessions() -> Vec<RenderSessionRow> {
    let Ok(enumerator) = create_enumerator() else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    unsafe {
        let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
        else {
            return rows;
        };
        let count = collection.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(device) = collection.Item(i) else {
                continue;
            };
            let endpoint = get_friendly_name(&device);
            let mgr_res: windows::core::Result<IAudioSessionManager2> =
                device.Activate(CLSCTX_ALL, None);
            let mgr = match mgr_res {
                Ok(m) => m,
                Err(e) => {
                    rows.push(RenderSessionRow {
                        endpoint,
                        process: None,
                        pid: None,
                        state: None,
                        muted: None,
                        peak: None,
                        error: Some(e.to_string()),
                    });
                    continue;
                }
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let scount = session_enum.GetCount().unwrap_or(0);
            for j in 0..scount {
                let Ok(ctrl) = session_enum.GetSession(j) else {
                    continue;
                };
                let state = match ctrl.GetState() {
                    Ok(s) if s == AudioSessionStateActive => "Active",
                    Ok(s) if s == AudioSessionStateInactive => "Inactive",
                    Ok(s) if s == AudioSessionStateExpired => "Expired",
                    _ => "Unknown",
                };
                let pid = ctrl
                    .cast::<IAudioSessionControl2>()
                    .and_then(|c2| c2.GetProcessId())
                    .unwrap_or(0);
                let muted = ctrl
                    .cast::<ISimpleAudioVolume>()
                    .and_then(|v| v.GetMute())
                    .map(|b| b.as_bool())
                    .unwrap_or(false);
                let peak = ctrl
                    .cast::<IAudioMeterInformation>()
                    .and_then(|m| m.GetPeakValue())
                    .unwrap_or(0.0);
                rows.push(RenderSessionRow {
                    endpoint: endpoint.clone(),
                    process: Some(process_name_for_pid(pid)),
                    pid: Some(pid),
                    state: Some(state.to_string()),
                    muted: Some(muted),
                    peak: Some(peak),
                    error: None,
                });
            }
        }
    }
    rows
}
