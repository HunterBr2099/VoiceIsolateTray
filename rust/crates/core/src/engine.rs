use crate::devices::{create_enumerator, ensure_com_mta, get_friendly_name, is_virtual};
use crate::processor::FrameProcessor;
use crate::queue::AudioQueue;
use crate::settings::Settings;
use rnnoise_sys::FRAME_SIZE;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient, IAudioRenderClient,
    IMMEndpoint, WAVEFORMATEX, eCapture, eRender,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::core::{Interface, PCWSTR};

pub const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u16 = 1;
const MONITOR_GAIN: f32 = 0.18;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;

#[derive(Debug, Clone)]
pub enum EngineEvent {
    Failed(String),
    CaptureFailed {
        message: String,
        device_invalidated: bool,
    },
}

struct SharedControls {
    running: AtomicBool,
    muted: AtomicBool,
    enabled: AtomicBool,
    strength: AtomicI32,
    speech_focus: AtomicBool,
    level: AtomicU32,
    reduction_db: AtomicU32,
    dsp_ms_bits: AtomicU64,
    device_latency_ms_bits: AtomicU64,
    monitor_queue: Mutex<Option<Arc<AudioQueue>>>,
}

impl SharedControls {
    fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            enabled: AtomicBool::new(true),
            strength: AtomicI32::new(80),
            speech_focus: AtomicBool::new(false),
            level: AtomicU32::new(0.0f32.to_bits()),
            reduction_db: AtomicU32::new(0.0f32.to_bits()),
            dsp_ms_bits: AtomicU64::new(0.0f64.to_bits()),
            device_latency_ms_bits: AtomicU64::new(0.0f64.to_bits()),
            monitor_queue: Mutex::new(None),
        }
    }
}

struct MonitorHandle {
    stop_flag: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub struct AudioEngine {
    controls: Arc<SharedControls>,
    output_queue: Option<Arc<AudioQueue>>,
    output_device_id: Option<String>,
    capture_thread: Option<JoinHandle<()>>,
    render_thread: Option<JoinHandle<()>>,
    monitor: Option<MonitorHandle>,
    on_event: Arc<dyn Fn(EngineEvent) + Send + Sync>,
}

impl AudioEngine {
    pub fn new<F>(on_event: F) -> Self
    where
        F: Fn(EngineEvent) + Send + Sync + 'static,
    {
        Self {
            controls: Arc::new(SharedControls::new()),
            output_queue: None,
            output_device_id: None,
            capture_thread: None,
            render_thread: None,
            monitor: None,
            on_event: Arc::new(on_event),
        }
    }

    pub fn running(&self) -> bool {
        self.controls.running.load(Ordering::Relaxed)
    }

    pub fn monitoring(&self) -> bool {
        self.monitor.is_some()
    }

    pub fn muted(&self) -> bool {
        self.controls.muted.load(Ordering::Relaxed)
    }

    pub fn set_muted(&self, muted: bool) {
        self.controls.muted.store(muted, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.controls.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.controls.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_strength(&self, strength: i32) {
        self.controls
            .strength
            .store(strength.clamp(0, 100), Ordering::Relaxed);
    }

    pub fn set_speech_focus(&self, focus: bool) {
        self.controls.speech_focus.store(focus, Ordering::Relaxed);
    }

    pub fn level(&self) -> f32 {
        if self.muted() {
            0.0
        } else {
            f32::from_bits(self.controls.level.load(Ordering::Relaxed))
        }
    }

    pub fn reduction_db(&self) -> f32 {
        f32::from_bits(self.controls.reduction_db.load(Ordering::Relaxed))
    }

    pub fn dsp_ms(&self) -> f64 {
        f64::from_bits(self.controls.dsp_ms_bits.load(Ordering::Relaxed))
    }

    pub fn estimated_latency_ms(&self) -> f64 {
        let dev = f64::from_bits(self.controls.device_latency_ms_bits.load(Ordering::Relaxed));
        let queued = self.output_queue.as_ref().map(|q| q.count()).unwrap_or(0) as f64 / 48.0;
        dev + 20.0 + queued
    }

    pub fn dropped_samples(&self) -> u64 {
        self.output_queue
            .as_ref()
            .map(|q| q.dropped_samples())
            .unwrap_or(0)
    }

    pub fn underruns(&self) -> u64 {
        self.output_queue
            .as_ref()
            .map(|q| q.underruns())
            .unwrap_or(0)
    }

    pub fn start(&mut self, settings: &Settings, muted_on_start: bool) -> Result<(), String> {
        self.stop();

        let input_id = settings
            .input_id
            .clone()
            .ok_or_else(|| "Select an input microphone.".to_string())?;
        let output_id = settings
            .output_id
            .clone()
            .ok_or_else(|| "Select a virtual cable playback endpoint.".to_string())?;

        // Validate endpoints up front before spawning audio threads.
        let enumerator = create_enumerator().map_err(|e| format!("COM enumerator failed: {e}"))?;
        let input_wide = to_wide(&input_id);
        let output_wide = to_wide(&output_id);
        unsafe {
            let in_dev = enumerator
                .GetDevice(PCWSTR(input_wide.as_ptr()))
                .map_err(|e| format!("Input device unavailable: {e}"))?;
            let out_dev = enumerator
                .GetDevice(PCWSTR(output_wide.as_ptr()))
                .map_err(|e| format!("Output device unavailable: {e}"))?;

            let in_ep: IMMEndpoint = in_dev
                .cast()
                .map_err(|e| format!("Failed to inspect input endpoint: {e}"))?;
            let out_ep: IMMEndpoint = out_dev
                .cast()
                .map_err(|e| format!("Failed to inspect output endpoint: {e}"))?;

            if in_ep.GetDataFlow().map_err(|e| e.to_string())? != eCapture
                || out_ep.GetDataFlow().map_err(|e| e.to_string())? != eRender
            {
                return Err("Invalid capture/render endpoint direction.".to_string());
            }

            let in_name = get_friendly_name(&in_dev);
            if is_virtual(&in_name) {
                return Err(
                    "Choose a physical input microphone to avoid a routing loop.".to_string(),
                );
            }
        }

        let buffer_ms = settings.buffer_ms.clamp(10, 40) as u32;
        let queue_cap = (1440usize).max((buffer_ms as usize) * 48 * 2);
        let output_queue = Arc::new(AudioQueue::new(queue_cap));

        self.controls.enabled.store(settings.enabled, Ordering::Relaxed);
        self.controls
            .strength
            .store(settings.strength.clamp(0, 100), Ordering::Relaxed);
        self.controls
            .speech_focus
            .store(settings.speech_focus, Ordering::Relaxed);
        self.controls.muted.store(muted_on_start, Ordering::Relaxed);
        self.controls.device_latency_ms_bits.store(
            ((buffer_ms * 2) as f64).to_bits(),
            Ordering::Relaxed,
        );
        self.controls.running.store(true, Ordering::Release);

        // Start render thread first so playback is ready when capture produces frames.
        let render_ready = Arc::new((Mutex::new(None::<Result<(), String>>), std::sync::Condvar::new()));
        let render_ready_clone = Arc::clone(&render_ready);
        let controls_render = Arc::clone(&self.controls);
        let queue_render = Arc::clone(&output_queue);
        let out_id_clone = output_id.clone();
        let on_event_render = Arc::clone(&self.on_event);

        let render_thread = thread::Builder::new()
            .name("vit-render".into())
            .spawn(move || {
                run_render_loop(
                    &out_id_clone,
                    buffer_ms,
                    1.0,
                    queue_render,
                    controls_render,
                    None,
                    render_ready_clone,
                    on_event_render,
                    "Virtual output stopped unexpectedly.",
                );
            })
            .map_err(|e| format!("Failed to spawn render thread: {e}"))?;

        if let Err(err) = wait_startup(&render_ready) {
            self.controls.running.store(false, Ordering::Release);
            let _ = render_thread.join();
            return Err(err);
        }

        // Start capture + RNNoise thread.
        let cap_ready = Arc::new((Mutex::new(None::<Result<(), String>>), std::sync::Condvar::new()));
        let cap_ready_clone = Arc::clone(&cap_ready);
        let controls_cap = Arc::clone(&self.controls);
        let queue_cap_ref = Arc::clone(&output_queue);
        let on_event_cap = Arc::clone(&self.on_event);

        let capture_thread = thread::Builder::new()
            .name("vit-capture".into())
            .spawn(move || {
                run_capture_loop(
                    &input_id,
                    buffer_ms,
                    queue_cap_ref,
                    controls_cap,
                    cap_ready_clone,
                    on_event_cap,
                );
            })
            .map_err(|e| format!("Failed to spawn capture thread: {e}"))?;

        if let Err(err) = wait_startup(&cap_ready) {
            self.controls.running.store(false, Ordering::Release);
            let _ = capture_thread.join();
            let _ = render_thread.join();
            return Err(err);
        }

        self.output_queue = Some(output_queue);
        self.output_device_id = Some(output_id);
        self.render_thread = Some(render_thread);
        self.capture_thread = Some(capture_thread);
        Ok(())
    }

    pub fn start_monitor(&mut self, device_id: &str) -> Result<(), String> {
        if !self.running() {
            return Err("Start audio before monitoring.".to_string());
        }
        self.stop_monitor();

        if self.output_device_id.as_deref() == Some(device_id) {
            return Err("Monitoring requires a separate physical headphone endpoint.".to_string());
        }

        let enumerator = create_enumerator().map_err(|e| e.to_string())?;
        let wide = to_wide(device_id);
        unsafe {
            let dev = enumerator
                .GetDevice(PCWSTR(wide.as_ptr()))
                .map_err(|e| format!("Monitor device unavailable: {e}"))?;
            let ep: IMMEndpoint = dev.cast().map_err(|e| e.to_string())?;
            let name = get_friendly_name(&dev);
            if ep.GetDataFlow().map_err(|e| e.to_string())? != eRender || is_virtual(&name) {
                return Err(
                    "Monitoring requires a separate physical headphone endpoint.".to_string(),
                );
            }
        }

        let mon_queue = Arc::new(AudioQueue::new(2880));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let ready = Arc::new((Mutex::new(None::<Result<(), String>>), std::sync::Condvar::new()));
        let ready_clone = Arc::clone(&ready);
        let controls = Arc::clone(&self.controls);
        let mon_queue_clone = Arc::clone(&mon_queue);
        let stop_clone = Arc::clone(&stop_flag);
        let dev_id = device_id.to_string();
        let on_event = Arc::clone(&self.on_event);

        {
            let mut slot = self
                .controls
                .monitor_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *slot = Some(mon_queue);
        }

        let handle = thread::Builder::new()
            .name("vit-monitor".into())
            .spawn(move || {
                run_render_loop(
                    &dev_id,
                    20,
                    MONITOR_GAIN,
                    mon_queue_clone,
                    controls,
                    Some(stop_clone),
                    ready_clone,
                    on_event,
                    "Monitor stopped unexpectedly.",
                );
            })
            .map_err(|e| format!("Failed to spawn monitor thread: {e}"))?;

        if let Err(err) = wait_startup(&ready) {
            self.stop_monitor();
            let _ = handle.join();
            return Err(err);
        }

        self.monitor = Some(MonitorHandle {
            stop_flag,
            thread: Some(handle),
        });
        Ok(())
    }

    pub fn stop_monitor(&mut self) {
        {
            let mut slot = self
                .controls
                .monitor_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *slot = None;
        }
        if let Some(mut mon) = self.monitor.take() {
            mon.stop_flag.store(true, Ordering::Release);
            if let Some(t) = mon.thread.take() {
                let _ = t.join();
            }
        }
    }

    pub fn stop(&mut self) {
        self.controls.running.store(false, Ordering::Release);
        // Join capture thread before freeing render or monitor resources.
        if let Some(t) = self.capture_thread.take() {
            let _ = t.join();
        }
        self.stop_monitor();
        if let Some(t) = self.render_thread.take() {
            let _ = t.join();
        }
        self.output_queue = None;
        self.output_device_id = None;
        self.controls.muted.store(false, Ordering::Relaxed);
        self.controls
            .level
            .store(0.0f32.to_bits(), Ordering::Relaxed);
        self.controls
            .reduction_db
            .store(0.0f32.to_bits(), Ordering::Relaxed);
        self.controls
            .dsp_ms_bits
            .store(0.0f64.to_bits(), Ordering::Relaxed);
        self.controls
            .device_latency_ms_bits
            .store(0.0f64.to_bits(), Ordering::Relaxed);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn wait_startup(
    pair: &Arc<(Mutex<Option<Result<(), String>>>, std::sync::Condvar)>,
) -> Result<(), String> {
    let (lock, cvar) = &**pair;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    while guard.is_none() {
        guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
    }
    guard.take().unwrap()
}

fn signal_startup(
    pair: &Arc<(Mutex<Option<Result<(), String>>>, std::sync::Condvar)>,
    result: Result<(), String>,
) {
    let (lock, cvar) = &**pair;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(result);
    cvar.notify_all();
}

fn mono_48k_float_format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
        nChannels: CHANNELS,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * 4,
        nBlockAlign: 4,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

fn run_capture_loop(
    device_id: &str,
    buffer_ms: u32,
    output_queue: Arc<AudioQueue>,
    controls: Arc<SharedControls>,
    ready: Arc<(Mutex<Option<Result<(), String>>>, std::sync::Condvar)>,
    on_event: Arc<dyn Fn(EngineEvent) + Send + Sync>,
) {
    ensure_com_mta();
    let mut processor = match FrameProcessor::new(
        controls.enabled.load(Ordering::Relaxed),
        controls.strength.load(Ordering::Relaxed),
        controls.speech_focus.load(Ordering::Relaxed),
    ) {
        Ok(p) => p,
        Err(e) => {
            signal_startup(&ready, Err(e.to_string()));
            return;
        }
    };

    let init = (|| -> windows::core::Result<(IAudioClient, IAudioCaptureClient, HANDLE)> {
        let enumerator = create_enumerator()?;
        let wide = to_wide(device_id);
        unsafe {
            let dev = enumerator.GetDevice(PCWSTR(wide.as_ptr()))?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
            let fmt = mono_48k_float_format();
            let hns_duration = (buffer_ms as i64) * 10_000;
            let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, hns_duration, 0, &fmt, None)?;
            let event = CreateEventW(None, false, false, None)?;
            client.SetEventHandle(event)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok((client, capture, event))
        }
    })();

    let (client, capture, event) = match init {
        Ok(v) => {
            signal_startup(&ready, Ok(()));
            v
        }
        Err(e) => {
            signal_startup(&ready, Err(format!("Capture init failed: {e}")));
            return;
        }
    };

    let silence = [0.0f32; FRAME_SIZE];
    let mut scratch = Vec::<f32>::with_capacity(2048);

    while controls.running.load(Ordering::Acquire) {
        let wait = unsafe { WaitForSingleObject(event, 100) };
        if !controls.running.load(Ordering::Acquire) {
            break;
        }
        if wait != WAIT_OBJECT_0 {
            continue;
        }

        processor.set_enabled(controls.enabled.load(Ordering::Relaxed));
        processor.set_strength(controls.strength.load(Ordering::Relaxed));
        processor.set_speech_focus(controls.speech_focus.load(Ordering::Relaxed));

        let start = Instant::now();
        let mut loop_err: Option<windows::core::Error> = None;

        loop {
            let packet_len = match unsafe { capture.GetNextPacketSize() } {
                Ok(n) => n,
                Err(e) => {
                    loop_err = Some(e);
                    break;
                }
            };
            if packet_len == 0 {
                break;
            }
            let mut data_ptr = std::ptr::null_mut();
            let mut num_frames = 0u32;
            let mut flags = 0u32;
            if let Err(e) = unsafe {
                capture.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
            } {
                loop_err = Some(e);
                break;
            }

            scratch.clear();
            let n = num_frames as usize;
            if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null() {
                scratch.resize(n, 0.0);
            } else {
                // SAFETY: WASAPI guarantees `num_frames` mono f32 samples at `data_ptr` until ReleaseBuffer.
                let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const f32, n) };
                scratch.extend_from_slice(slice);
            }

            if let Err(e) = unsafe { capture.ReleaseBuffer(num_frames) } {
                loop_err = Some(e);
                break;
            }

            let muted = controls.muted.load(Ordering::Relaxed);
            processor.push(&scratch, |frame| {
                let out: &[f32] = if muted { &silence } else { frame };
                output_queue.write(out);
                if let Ok(mon_guard) = controls.monitor_queue.try_lock()
                    && let Some(mon_q) = mon_guard.as_ref()
                {
                    mon_q.write(out);
                }
            });
        }

        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        controls
            .dsp_ms_bits
            .store(elapsed_ms.to_bits(), Ordering::Relaxed);
        controls
            .level
            .store(processor.level().to_bits(), Ordering::Relaxed);
        controls
            .reduction_db
            .store(processor.reduction_db().to_bits(), Ordering::Relaxed);

        if let Some(err) = loop_err {
            if controls.running.load(Ordering::Acquire) {
                let invalidated = err.code() == AUDCLNT_E_DEVICE_INVALIDATED;
                on_event(EngineEvent::CaptureFailed {
                    message: format!("Microphone stopped unexpectedly: {err}"),
                    device_invalidated: invalidated,
                });
            }
            break;
        }
    }

    unsafe {
        let _ = client.Stop();
        let _ = SetEvent(event);
        let _ = CloseHandle(event);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_render_loop(
    device_id: &str,
    buffer_ms: u32,
    gain: f32,
    queue: Arc<AudioQueue>,
    controls: Arc<SharedControls>,
    local_stop: Option<Arc<AtomicBool>>,
    ready: Arc<(Mutex<Option<Result<(), String>>>, std::sync::Condvar)>,
    on_event: Arc<dyn Fn(EngineEvent) + Send + Sync>,
    unexpected_msg: &str,
) {
    ensure_com_mta();

    let init = (|| -> windows::core::Result<(IAudioClient, IAudioRenderClient, u32, HANDLE)> {
        let enumerator = create_enumerator()?;
        let wide = to_wide(device_id);
        unsafe {
            let dev = enumerator.GetDevice(PCWSTR(wide.as_ptr()))?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
            let fmt = mono_48k_float_format();
            let hns_duration = (buffer_ms as i64) * 10_000;
            let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, hns_duration, 0, &fmt, None)?;
            let buf_frames = client.GetBufferSize()?;
            let event = CreateEventW(None, false, false, None)?;
            client.SetEventHandle(event)?;
            let render: IAudioRenderClient = client.GetService()?;
            // Prime initial buffer with silence before starting.
            let ptr = render.GetBuffer(buf_frames)?;
            std::ptr::write_bytes(ptr, 0, (buf_frames as usize) * 4);
            render.ReleaseBuffer(buf_frames, 0)?;
            client.Start()?;
            Ok((client, render, buf_frames, event))
        }
    })();

    let (client, render, buf_frames, event) = match init {
        Ok(v) => {
            signal_startup(&ready, Ok(()));
            v
        }
        Err(e) => {
            signal_startup(&ready, Err(format!("Render init failed: {e}")));
            return;
        }
    };

    let mut temp = vec![0.0f32; buf_frames as usize];

    while controls.running.load(Ordering::Acquire) {
        if let Some(ref stop) = local_stop
            && stop.load(Ordering::Acquire)
        {
            break;
        }
        let wait = unsafe { WaitForSingleObject(event, 100) };
        if !controls.running.load(Ordering::Acquire) {
            break;
        }
        if let Some(ref stop) = local_stop
            && stop.load(Ordering::Acquire)
        {
            break;
        }
        if wait != WAIT_OBJECT_0 {
            continue;
        }

        let padding = match unsafe { client.GetCurrentPadding() } {
            Ok(p) => p,
            Err(err) => {
                if controls.running.load(Ordering::Acquire) {
                    on_event(EngineEvent::Failed(format!("{unexpected_msg}: {err}")));
                }
                break;
            }
        };
        let avail = buf_frames.saturating_sub(padding) as usize;
        if avail == 0 {
            continue;
        }

        if temp.len() < avail {
            temp.resize(avail, 0.0);
        }
        queue.read(&mut temp[..avail]);
        if (gain - 1.0).abs() > f32::EPSILON {
            for s in &mut temp[..avail] {
                *s *= gain;
            }
        }

        let write_res = unsafe {
            render.GetBuffer(avail as u32).and_then(|ptr| {
                let dst = std::slice::from_raw_parts_mut(ptr as *mut f32, avail);
                dst.copy_from_slice(&temp[..avail]);
                render.ReleaseBuffer(avail as u32, 0)
            })
        };

        if let Err(err) = write_res {
            if controls.running.load(Ordering::Acquire) {
                on_event(EngineEvent::Failed(format!("{unexpected_msg}: {err}")));
            }
            break;
        }
    }

    unsafe {
        let _ = client.Stop();
        let _ = SetEvent(event);
        let _ = CloseHandle(event);
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
