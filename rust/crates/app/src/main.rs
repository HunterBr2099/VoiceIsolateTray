#![windows_subsystem = "windows"]

mod panel;
mod strings;
mod tray;

use panel::{HitId, PanelWindow, Tab, paint_global};
use rnnoise_sys::{Denoiser, FRAME_SIZE};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use strings::Strings;
use tray::{
    TrayIcon, WM_DEVICE_CHANGED, WM_ENGINE_EVENT, WM_TRAY_CALLBACK, WM_TRAY_WHEEL,
    request_show_panel, show_panel_message, taskbar_created_message, to_wide,
};
use voiceisolate_core::devices::{can_start_automatically, default_outputs, list_devices};
use voiceisolate_core::diagnostics::save_diagnostics;
use voiceisolate_core::notifications::DeviceNotifier;
use voiceisolate_core::{
    AudioDevice, AudioEngine, DataFlow, EngineEvent, FrameProcessor, Settings, log_write,
};
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, FILETIME, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetProcessTimes, ReleaseMutex,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, HMENU, IDC_ARROW, IDC_HAND, IDYES, KillTimer,
    LoadCursorW, LoadIconW, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    MB_YESNO, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOWNORMAL, SetCursor,
    SetForegroundWindow, SetTimer, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TrackPopupMenuEx, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_POWERBROADCAST,
    WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::PCWSTR;

const TIMER_TICK_ID: usize = 1;
const TIMER_SMOKE_ID: usize = 2;
const PBT_APMSUSPEND: usize = 4;
const WM_MOUSELEAVE: u32 = 0x02A3;

// Context menu command IDs
const CMD_OPEN: usize = 1001;
const CMD_TOGGLE_SUPP: usize = 1002;
const CMD_TOGGLE_AUDIO: usize = 1003;
const CMD_TOGGLE_MUTE: usize = 1004;
const CMD_TOGGLE_SHARE: usize = 1005;
const CMD_STRENGTH_0: usize = 1010;
const CMD_STRENGTH_25: usize = 1011;
const CMD_STRENGTH_50: usize = 1012;
const CMD_STRENGTH_80: usize = 1013;
const CMD_STRENGTH_100: usize = 1014;
const CMD_DIAGNOSTICS: usize = 1020;
const CMD_LICENSES: usize = 1021;
const CMD_EXIT: usize = 1022;

struct ReconnectState {
    input_id: String,
    output_id: String,
    muted: bool,
    deadline: Instant,
    next_attempt: Instant,
}

enum DevicePickerRequest {
    Input(Vec<AudioDevice>, Option<String>),
    Output(Vec<AudioDevice>, Option<String>),
    Headphones(Vec<AudioDevice>, Option<String>),
}

struct AppState {
    settings: Settings,
    text: Strings,
    engine: AudioEngine,
    tray: TrayIcon,
    panel: PanelWindow,
    _notifier: Option<DeviceNotifier>,
    pending_events: Arc<Mutex<Vec<EngineEvent>>>,
    pending_device_id: Arc<Mutex<Option<String>>>,
    device_refresh_after: Option<Instant>,
    reconnect: Option<ReconnectState>,
    error: Option<String>,
    dirty_save_after: Option<Instant>,
    wheel_remainder: i32,
    next_tray_update: Instant,
    last_tray_state: String,
    last_cpu_time: Instant,
    prev_cpu_100ns: u64,
    cpu_percent: f64,
    timer_interval_ms: u32,
    msg_show_panel: u32,
    msg_taskbar_created: u32,
    smoke: bool,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log_write(&format!("PANIC: {info}"));
    }));

    let args: Vec<String> = std::env::args().collect();

    if args.len() == 3 && args[1] == "--diagnostics" {
        let out = PathBuf::from(&args[2]);
        if let Err(err) = save_diagnostics(&out, None, 0.0) {
            log_write(&format!("Diagnostics failed: {err}"));
            std::process::exit(1);
        }
        return;
    }

    if args.len() >= 2 && args[1] == "--self-test" {
        let code = run_self_test(args.get(2).map(PathBuf::from));
        std::process::exit(code);
    }

    let smoke = args.iter().any(|a| a == "--smoke-test");
    let start_in_tray = args.iter().any(|a| a == "--tray");

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // Single-instance mutex matching C# Local\VoiceIsolateTray-33403EB8
    let mutex_name = to_wide(r"Local\VoiceIsolateTray-33403EB8");
    let mutex = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };
    let already_exists = unsafe { GetLastError() == ERROR_ALREADY_EXISTS };
    if already_exists {
        if !smoke && !start_in_tray {
            request_show_panel();
        }
        return;
    }

    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };

    let msg_class = to_wide("VoiceIsolateTrayMessageClass");
    let msg_wc = WNDCLASSW {
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(msg_class.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&msg_wc);
    }
    let msg_title = to_wide("VoiceIsolateTray.MessageWindow");
    let msg_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(msg_class.as_ptr()),
            PCWSTR(msg_title.as_ptr()),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        )
        .expect("create message window")
    };

    let panel_class = to_wide("VoiceIsolateTrayPanelClass");
    let app_icon = unsafe { LoadIconW(Some(hinst), PCWSTR(1 as *const u16)).unwrap_or_default() };
    let arrow = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
    let panel_wc = WNDCLASSW {
        lpfnWndProc: Some(panel_wnd_proc),
        hInstance: hinst,
        hIcon: app_icon,
        hCursor: arrow,
        lpszClassName: PCWSTR(panel_class.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&panel_wc);
    }
    let panel_title = to_wide(concat!("VoiceIsolate Tray v", env!("CARGO_PKG_VERSION")));
    let panel_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(panel_class.as_ptr()),
            PCWSTR(panel_title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            100,
            100,
            420,
            625,
            None,
            None,
            Some(hinst),
            None,
        )
        .expect("create panel window")
    };

    let mut settings = Settings::load();
    let text = Strings::from_settings(&settings);
    let pending_events: Arc<Mutex<Vec<EngineEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let events_for_engine = Arc::clone(&pending_events);
    let msg_hwnd_raw = msg_hwnd.0 as isize;
    let engine = AudioEngine::new(move |ev| {
        if let Ok(mut q) = events_for_engine.lock() {
            q.push(ev);
        }
        unsafe {
            let _ = PostMessageW(
                Some(HWND(msg_hwnd_raw as *mut _)),
                WM_ENGINE_EVENT,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });

    let mut tray = TrayIcon::new(msg_hwnd);
    let mut panel = PanelWindow::create(panel_hwnd, &settings, &text);
    refresh_devices_into(&mut panel, &mut settings, &text, false);

    let pending_device_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let notifier = if !smoke {
        let dev_slot = Arc::clone(&pending_device_id);
        let hwnd_raw = msg_hwnd.0 as isize;
        let saved_in = settings.input_id.clone();
        match DeviceNotifier::register(move |arrived| {
            if arrived.is_some()
                && arrived == saved_in
                && let Ok(mut slot) = dev_slot.lock()
            {
                *slot = arrived;
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_DEVICE_CHANGED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }) {
            Ok(n) => Some(n),
            Err(err) => {
                log_write(&format!("Audio device notification registration failed: {err}"));
                None
            }
        }
    } else {
        None
    };

    if !smoke && !tray.register_shortcut(settings.hotkey) {
        tray.notify(text.get("hotkeyUnavailable"));
    }

    let mut app = AppState {
        settings,
        text,
        engine,
        tray,
        panel,
        _notifier: notifier,
        pending_events,
        pending_device_id,
        device_refresh_after: None,
        reconnect: None,
        error: None,
        dirty_save_after: None,
        wheel_remainder: 0,
        next_tray_update: Instant::now(),
        last_tray_state: String::new(),
        last_cpu_time: Instant::now(),
        prev_cpu_100ns: process_cpu_100ns(),
        cpu_percent: 0.0,
        timer_interval_ms: 100,
        msg_show_panel: show_panel_message(),
        msg_taskbar_created: taskbar_created_message(),
        smoke,
    };

    app.panel.update_state(
        &app.engine,
        &app.settings,
        &app.text,
        0.0,
        None,
        false,
    );

    if !smoke {
        if app.settings.resume_audio {
            let saved = app.settings.input_id.clone();
            app.start_automatically(saved.as_deref());
        }
        if !start_in_tray {
            app.panel.show_near(app.tray.bounds());
        }
    } else {
        app.panel.show_near(app.tray.bounds());
        unsafe {
            SetTimer(Some(msg_hwnd), TIMER_SMOKE_ID, 800, None);
        }
    }

    unsafe {
        SetTimer(Some(msg_hwnd), TIMER_TICK_ID, 100, None);
    }

    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    APP.with(|cell| {
        if let Some(mut app) = cell.borrow_mut().take() {
            unsafe {
                let _ = KillTimer(Some(msg_hwnd), TIMER_TICK_ID);
                let _ = KillTimer(Some(msg_hwnd), TIMER_SMOKE_ID);
            }
            app.engine.stop();
            if app.dirty_save_after.is_some() {
                let _ = app.settings.save();
            }
            unsafe {
                let _ = DestroyWindow(app.panel.hwnd);
                let _ = DestroyWindow(msg_hwnd);
            }
        }
    });

    if let Ok(m) = mutex {
        unsafe {
            let _ = ReleaseMutex(m);
        }
    }
}

impl AppState {
    fn tick(&mut self, msg_hwnd: HWND) {
        let now = Instant::now();

        if let Some(when) = self.device_refresh_after
            && now >= when
        {
            self.device_refresh_after = None;
            let arrived = self
                .pending_device_id
                .lock()
                .ok()
                .and_then(|mut s| s.take());
            refresh_devices_into(&mut self.panel, &mut self.settings, &self.text, true);
            if self.settings.resume_audio && !self.engine.running() && self.reconnect.is_none() {
                self.start_automatically(arrived.as_deref());
            }
        }

        if self
            .reconnect
            .as_ref()
            .is_some_and(|r| now >= r.next_attempt)
        {
            self.try_reconnect();
        }

        let elapsed = now.duration_since(self.last_cpu_time).as_secs_f64();
        if elapsed >= 1.0 {
            let cur = process_cpu_100ns();
            let delta_sec = cur.saturating_sub(self.prev_cpu_100ns) as f64 / 10_000_000.0;
            let cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1) as f64;
            self.cpu_percent = (100.0 * delta_sec / elapsed / cores).clamp(0.0, 100.0);
            self.prev_cpu_100ns = cur;
            self.last_cpu_time = now;
        }

        if let Some(save_at) = self.dirty_save_after
            && now >= save_at
        {
            self.dirty_save_after = None;
            if let Err(err) = self.settings.save() {
                log_write(&format!("Settings save failed: {err}"));
                self.tray.notify(self.text.get("settingsError"));
            }
        }

        let state_key = if self.reconnect.is_some() {
            "reconnectWaiting"
        } else if self.error.is_some() {
            "error"
        } else if !self.engine.running() {
            "ready"
        } else if self.engine.muted() {
            "muted"
        } else if self.settings.enabled {
            "active"
        } else {
            "bypass"
        };

        if now >= self.next_tray_update || state_key != self.last_tray_state {
            self.next_tray_update = now + Duration::from_millis(100);
            self.last_tray_state = state_key.to_string();
            let tip = format!(
                "VoiceIsolate · {} · {}%",
                self.text.get(state_key),
                self.settings.strength
            );
            self.tray.update(
                self.engine.running(),
                self.settings.enabled,
                self.engine.muted(),
                self.engine.level(),
                self.engine.reduction_db(),
                &tip,
            );
        }

        let visible = self.panel.is_visible_and_not_minimized();
        if visible {
            self.panel.update_state(
                &self.engine,
                &self.settings,
                &self.text,
                self.cpu_percent,
                self.error.as_deref(),
                self.reconnect.is_some(),
            );
        }

        let target_ms = if self.engine.running() {
            if visible { 33 } else { 100 }
        } else {
            1000
        };
        if target_ms != self.timer_interval_ms {
            self.timer_interval_ms = target_ms;
            unsafe {
                SetTimer(Some(msg_hwnd), TIMER_TICK_ID, target_ms, None);
            }
        }
    }

    fn settings_changed(&mut self) {
        self.next_tray_update = Instant::now();
        self.engine.set_enabled(self.settings.enabled);
        self.engine.set_strength(self.settings.strength);
        self.engine.set_speech_focus(self.settings.speech_focus);
        if self.settings.screen_share_safe && self.engine.monitoring() {
            self.engine.stop_monitor();
        }
        self.panel.sync_from_settings(&self.settings, &self.text);
        self.panel.update_state(
            &self.engine,
            &self.settings,
            &self.text,
            self.cpu_percent,
            self.error.as_deref(),
            self.reconnect.is_some(),
        );
        if !self.smoke {
            self.dirty_save_after = Some(Instant::now() + Duration::from_millis(500));
        }
    }

    fn toggle_suppression(&mut self) {
        self.settings.enabled = !self.settings.enabled;
        self.settings_changed();
    }

    fn toggle_audio(&mut self) {
        if self.reconnect.is_some() {
            self.reconnect = None;
            self.error = None;
            self.settings_changed();
            return;
        }
        if self.engine.running() {
            self.engine.stop();
            self.settings_changed();
            return;
        }
        let (Some(_in_id), Some(out_id)) = (
            self.settings.input_id.clone(),
            self.settings.output_id.clone(),
        ) else {
            self.tray.notify(self.text.get("missing"));
            self.panel.show_near(self.tray.bounds());
            return;
        };

        let outputs = list_devices(DataFlow::Render).unwrap_or_default();
        let Some(selected) = outputs.iter().find(|d| d.id == out_id) else {
            self.audio_failed(self.text.get("restart").to_string());
            return;
        };
        if !selected.is_virtual
            && !confirm_dialog(self.panel.hwnd, self.text.get("unknownRoute"))
        {
            return;
        }
        if default_outputs().iter().any(|id| id == &out_id) {
            warn_dialog(self.panel.hwnd, self.text.get("defaultCable"));
            return;
        }
        self.error = None;
        match self.engine.start(&self.settings, false) {
            Ok(()) => self.settings_changed(),
            Err(err) => self.audio_failed(err),
        }
    }

    fn start_automatically(&mut self, arrived: Option<&str>) {
        let Some(in_id) = arrived else { return };
        if self.settings.input_id.as_deref() != Some(in_id) {
            return;
        }
        let Some(out_id) = self.settings.output_id.as_deref() else {
            return;
        };
        let inputs = list_devices(DataFlow::Capture).unwrap_or_default();
        let outputs = list_devices(DataFlow::Render).unwrap_or_default();
        if !can_start_automatically(in_id, out_id, &inputs, &outputs, &default_outputs()) {
            return;
        }
        match self.engine.start(&self.settings, false) {
            Ok(()) => self.error = None,
            Err(err) => self.audio_failed(err),
        }
    }

    fn toggle_monitor(&mut self) {
        if self.engine.monitoring() {
            self.engine.stop_monitor();
            self.settings_changed();
            return;
        }
        if !self.engine.running() || self.settings.screen_share_safe {
            return;
        }
        let Some(mon_id) = self.settings.monitor_id.clone() else {
            return;
        };
        if !confirm_dialog(self.panel.hwnd, self.text.get("monitorConfirm")) {
            return;
        }
        if let Err(err) = self.engine.start_monitor(&mon_id) {
            error_dialog(self.panel.hwnd, &err);
        }
        self.settings_changed();
    }

    fn audio_failed(&mut self, msg: String) {
        self.reconnect = None;
        self.engine.stop();
        self.error = Some(msg.clone());
        log_write(&format!("Audio stopped: {msg}"));
        self.tray
            .notify(&format!("{}: {msg}", self.text.get("error")));
        self.panel.update_state(
            &self.engine,
            &self.settings,
            &self.text,
            self.cpu_percent,
            self.error.as_deref(),
            false,
        );
    }

    fn capture_failed(&mut self, msg: String, device_invalidated: bool) {
        if !self.engine.running() {
            return;
        }
        if !device_invalidated {
            self.audio_failed(msg);
            return;
        }
        let (Some(input_id), Some(output_id)) = (
            self.settings.input_id.clone(),
            self.settings.output_id.clone(),
        ) else {
            self.audio_failed(msg);
            return;
        };
        let muted = self.engine.muted();
        self.engine.stop();
        self.error = None;
        self.reconnect = Some(ReconnectState {
            input_id,
            output_id,
            muted,
            deadline: Instant::now() + Duration::from_secs(120),
            next_attempt: Instant::now() + Duration::from_secs(2),
        });
        log_write(&format!(
            "Microphone invalidated; waiting up to 2 min for saved endpoint: {msg}"
        ));
        self.tray.notify(self.text.get("reconnectWaiting"));
    }

    fn try_reconnect(&mut self) {
        let Some(req) = self.reconnect.as_mut() else {
            return;
        };
        let now = Instant::now();
        req.next_attempt = now + Duration::from_secs(2);
        let expired = now >= req.deadline
            || self.settings.input_id.as_deref() != Some(req.input_id.as_str())
            || self.settings.output_id.as_deref() != Some(req.output_id.as_str());
        if expired {
            self.reconnect = None;
            let msg = self.text.get("restart").to_string();
            self.error = Some(msg.clone());
            self.tray.notify(&msg);
            return;
        }
        let input_id = req.input_id.clone();
        let output_id = req.output_id.clone();
        let muted = req.muted;
        let inputs = list_devices(DataFlow::Capture).unwrap_or_default();
        let outputs = list_devices(DataFlow::Render).unwrap_or_default();
        if !can_start_automatically(&input_id, &output_id, &inputs, &outputs, &default_outputs()) {
            return;
        }
        match self.engine.start(&self.settings, muted) {
            Ok(()) => {
                self.reconnect = None;
                self.error = None;
                self.tray.notify(self.text.get("reconnected"));
            }
            Err(err) => {
                log_write(&format!("Microphone reconnect attempt failed: {err}"));
            }
        }
    }

    fn build_context_menu(&self) -> Option<HMENU> {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return None;
            };
            let Ok(strength_menu) = CreatePopupMenu() else {
                let _ = DestroyMenu(menu);
                return None;
            };

            let append = |hmenu, flags, id, label: &str| {
                let w = to_wide(label);
                let _ = AppendMenuW(hmenu, flags, id, PCWSTR(w.as_ptr()));
            };

            append(menu, MF_STRING, CMD_OPEN, self.text.get("open"));
            append(
                menu,
                MF_STRING | if self.settings.enabled { MF_CHECKED } else { Default::default() },
                CMD_TOGGLE_SUPP,
                self.text.get("suppression"),
            );
            let audio_label = if self.reconnect.is_some() {
                "reconnectCancel"
            } else if self.engine.running() {
                "stop"
            } else {
                "start"
            };
            append(menu, MF_STRING, CMD_TOGGLE_AUDIO, self.text.get(audio_label));
            append(
                menu,
                MF_STRING | if self.engine.running() { Default::default() } else { MF_GRAYED },
                CMD_TOGGLE_MUTE,
                self.text.get(if self.engine.muted() { "unmute" } else { "mute" }),
            );
            append(
                menu,
                MF_STRING
                    | if self.settings.screen_share_safe {
                        MF_CHECKED
                    } else {
                        Default::default()
                    },
                CMD_TOGGLE_SHARE,
                self.text.get("share"),
            );

            for (cmd, key, val) in [
                (CMD_STRENGTH_0, "off", 0),
                (CMD_STRENGTH_25, "low", 25),
                (CMD_STRENGTH_50, "medium", 50),
                (CMD_STRENGTH_80, "high", 80),
                (CMD_STRENGTH_100, "ultra", 100),
            ] {
                append(
                    strength_menu,
                    MF_STRING | if self.settings.strength == val { MF_CHECKED } else { Default::default() },
                    cmd,
                    self.text.get(key),
                );
            }
            let str_title = to_wide(self.text.get("strength"));
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                strength_menu.0 as usize,
                PCWSTR(str_title.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(menu, MF_STRING, CMD_DIAGNOSTICS, self.text.get("diagnostics"));
            append(menu, MF_STRING, CMD_LICENSES, self.text.get("licenses"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(menu, MF_STRING, CMD_EXIT, self.text.get("exit"));
            Some(menu)
        }
    }

    fn save_diagnostics_now(&mut self) {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = Settings::directory_path().join(format!("diagnostics-{ts}.json"));
        match save_diagnostics(&path, Some(&self.engine), self.cpu_percent) {
            Ok(()) => self
                .tray
                .notify(&format!("{}: {}", self.text.get("saved"), path.display())),
            Err(err) => error_dialog(self.panel.hwnd, &err.to_string()),
        }
    }

    fn show_licenses(&self) {
        let notices = include_str!("../../../../THIRD_PARTY_NOTICES.txt");
        let dir = Settings::directory_path();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("THIRD_PARTY_NOTICES.txt");
        if let Err(err) = std::fs::write(&path, notices) {
            error_dialog(self.panel.hwnd, &err.to_string());
            return;
        }
        let open = to_wide("open");
        let target = to_wide(&path.to_string_lossy());
        unsafe {
            ShellExecuteW(
                Some(self.panel.hwnd),
                PCWSTR(open.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

fn refresh_devices_into(
    panel: &mut PanelWindow,
    settings: &mut Settings,
    text: &Strings,
    automatic: bool,
) {
    let inputs: Vec<_> = list_devices(DataFlow::Capture)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| !d.is_virtual)
        .collect();
    let outputs = list_devices(DataFlow::Render).unwrap_or_default();
    panel.set_devices(inputs, outputs, settings, text, automatic);
}

fn show_device_picker(hwnd: HWND, devices: &[AudioDevice], current: Option<&str>) -> Option<String> {
    if devices.is_empty() {
        return None;
    }
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return None;
        };
        for (idx, d) in devices.iter().enumerate() {
            let flags = MF_STRING
                | if current == Some(d.id.as_str()) {
                    MF_CHECKED
                } else {
                    Default::default()
                };
            let w = to_wide(&d.name);
            let _ = AppendMenuW(menu, flags, idx + 1, PCWSTR(w.as_ptr()));
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenuEx(
            menu,
            (TPM_LEFTALIGN | TPM_RETURNCMD).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        if chosen.0 > 0 {
            devices.get((chosen.0 as usize) - 1).map(|d| d.id.clone())
        } else {
            None
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mut popup_menu = None;
    let handled = APP.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(app) = borrow.as_mut() else {
            return false;
        };

        if msg == app.msg_show_panel {
            app.panel.show_near(app.tray.bounds());
            return true;
        }
        if msg == app.msg_taskbar_created {
            app.tray.handle_taskbar_created();
            return true;
        }

        match msg {
            WM_TIMER => {
                if wparam.0 == TIMER_TICK_ID {
                    app.tick(hwnd);
                } else if wparam.0 == TIMER_SMOKE_ID {
                    unsafe {
                        PostQuitMessage(0);
                    }
                }
                true
            }
            WM_TRAY_CALLBACK => {
                let notif = (lparam.0 & 0xFFFF) as u32;
                match notif {
                    0x0400 | 0x0401 => app.panel.show_near(app.tray.bounds()),
                    0x0208 => app.toggle_suppression(),
                    0x007B => popup_menu = app.build_context_menu(),
                    _ => {}
                }
                true
            }
            WM_TRAY_WHEEL => {
                let delta = wparam.0 as isize as i32;
                app.wheel_remainder += delta;
                let steps = app.wheel_remainder / 120;
                app.wheel_remainder %= 120;
                if steps != 0 {
                    app.settings.strength = (app.settings.strength + steps * 5).clamp(0, 100);
                    app.settings_changed();
                }
                true
            }
            WM_HOTKEY => {
                app.toggle_suppression();
                true
            }
            WM_ENGINE_EVENT => {
                let events: Vec<EngineEvent> = app
                    .pending_events
                    .lock()
                    .map(|mut q| std::mem::take(&mut *q))
                    .unwrap_or_default();
                for ev in events {
                    match ev {
                        EngineEvent::Failed(m) => app.audio_failed(m),
                        EngineEvent::CaptureFailed {
                            message,
                            device_invalidated,
                        } => app.capture_failed(message, device_invalidated),
                    }
                }
                true
            }
            WM_DEVICE_CHANGED => {
                app.device_refresh_after = Some(Instant::now() + Duration::from_millis(300));
                true
            }
            WM_POWERBROADCAST => {
                if wparam.0 == PBT_APMSUSPEND && (app.engine.running() || app.reconnect.is_some()) {
                    app.reconnect = None;
                    app.engine.stop();
                    app.error = Some(app.text.get("restart").to_string());
                }
                true
            }
            WM_SETTINGCHANGE => {
                app.panel.apply_theme(&app.settings.theme);
                true
            }
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                match id {
                    CMD_OPEN => app.panel.show_near(app.tray.bounds()),
                    CMD_TOGGLE_SUPP => app.toggle_suppression(),
                    CMD_TOGGLE_AUDIO => app.toggle_audio(),
                    CMD_TOGGLE_MUTE => {
                        let m = !app.engine.muted();
                        app.engine.set_muted(m);
                        app.settings_changed();
                    }
                    CMD_TOGGLE_SHARE => {
                        app.settings.screen_share_safe = !app.settings.screen_share_safe;
                        app.settings_changed();
                    }
                    CMD_STRENGTH_0 | CMD_STRENGTH_25 | CMD_STRENGTH_50 | CMD_STRENGTH_80
                    | CMD_STRENGTH_100 => {
                        app.settings.strength = match id {
                            CMD_STRENGTH_0 => 0,
                            CMD_STRENGTH_25 => 25,
                            CMD_STRENGTH_50 => 50,
                            CMD_STRENGTH_80 => 80,
                            _ => 100,
                        };
                        app.settings_changed();
                    }
                    CMD_DIAGNOSTICS => app.save_diagnostics_now(),
                    CMD_LICENSES => app.show_licenses(),
                    CMD_EXIT => unsafe {
                        PostQuitMessage(0);
                    },
                    _ => return false,
                }
                true
            }
            _ => false,
        }
    });

    if let Some(menu) = popup_menu {
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenuEx(
                menu,
                (TPM_LEFTALIGN | TPM_BOTTOMALIGN).0,
                pt.x,
                pt.y,
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }

    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

fn loword_i32(lp: LPARAM) -> i32 {
    (lp.0 & 0xFFFF) as i16 as i32
}

fn hiword_i32(lp: LPARAM) -> i32 {
    ((lp.0 >> 16) & 0xFFFF) as i16 as i32
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u32;
            let mut hide_window = false;
            let mut hotkey_err: Option<String> = None;

            APP.with(|cell| {
                let Ok(mut borrow) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = borrow.as_mut() else { return };

                if app.panel.recording_hotkey {
                    if vk == 0x1B {
                        // Esc cancels shortcut recording without hiding window
                        app.panel.recording_hotkey = false;
                        app.panel.sync_from_settings(&app.settings, &app.text);
                        return;
                    }
                    // Ignore bare modifier keys
                    if matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5) {
                        return;
                    }
                    let mut keys = vk as i32;
                    unsafe {
                        if (GetKeyState(0x11) as u16 & 0x8000) != 0 {
                            keys |= 0x0002_0000; // Ctrl
                        }
                        if (GetKeyState(0x12) as u16 & 0x8000) != 0 {
                            keys |= 0x0004_0000; // Alt
                        }
                        if (GetKeyState(0x10) as u16 & 0x8000) != 0 {
                            keys |= 0x0001_0000; // Shift
                        }
                    }
                    app.panel.recording_hotkey = false;
                    if app.tray.register_shortcut(keys) {
                        app.settings.hotkey = keys;
                        app.settings_changed();
                    } else {
                        app.panel.sync_from_settings(&app.settings, &app.text);
                        hotkey_err = Some(app.text.get("hotkeyError").to_string());
                    }
                    return;
                }

                if vk == 0x1B {
                    hide_window = true;
                }
            });

            if let Some(err) = hotkey_err {
                info_dialog(hwnd, &err);
                return LRESULT(0);
            }
            if hide_window {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                return LRESULT(0);
            }
            if msg == WM_SYSKEYDOWN {
                return LRESULT(0);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            if paint_global(hwnd) {
                return LRESULT(0);
            }
        }
        WM_SIZE => {
            APP.with(|cell| {
                if let Ok(borrow) = cell.try_borrow()
                    && let Some(app) = borrow.as_ref()
                {
                    app.panel.invalidate();
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = loword_i32(lparam);
            let y = hiword_i32(lparam);
            unsafe {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            let is_interactive = APP.with(|cell| {
                let Ok(mut borrow) = cell.try_borrow_mut() else {
                    return false;
                };
                let Some(app) = borrow.as_mut() else {
                    return false;
                };
                if app.panel.dragging_slider {
                    if let Some(val) = app.panel.slider_value_at(x)
                        && val != app.settings.strength
                    {
                        app.settings.strength = val;
                        app.settings_changed();
                    }
                    return true;
                }
                let hit = app.panel.hit_test(x, y);
                app.panel.set_hover(hit);
                hit.is_some()
            });
            unsafe {
                let cursor = LoadCursorW(None, if is_interactive { IDC_HAND } else { IDC_ARROW })
                    .unwrap_or_default();
                SetCursor(Some(cursor));
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(borrow) = cell.try_borrow()
                    && let Some(app) = borrow.as_ref()
                {
                    app.panel.set_hover(None);
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let x = loword_i32(lparam);
            let y = hiword_i32(lparam);
            let mut picker: Option<DevicePickerRequest> = None;

            APP.with(|cell| {
                let Ok(mut borrow) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = borrow.as_mut() else { return };
                let Some(hit) = app.panel.hit_test(x, y) else {
                    return;
                };
                app.panel.set_pressed(Some(hit));
                match hit {
                    HitId::TabStudio => {
                        app.panel.tab = Tab::Studio;
                        app.panel.sync_from_settings(&app.settings, &app.text);
                    }
                    HitId::TabAdvanced => {
                        app.panel.tab = Tab::Advanced;
                        app.panel.sync_from_settings(&app.settings, &app.text);
                    }
                    HitId::SliderStrength => {
                        app.panel.dragging_slider = true;
                        unsafe {
                            SetCapture(hwnd);
                        }
                        if let Some(val) = app.panel.slider_value_at(x) {
                            app.settings.strength = val;
                            app.settings_changed();
                        }
                    }
                    HitId::PickInput => {
                        picker = Some(DevicePickerRequest::Input(
                            app.panel.inputs.clone(),
                            app.settings.input_id.clone(),
                        ));
                    }
                    HitId::PickOutput => {
                        picker = Some(DevicePickerRequest::Output(
                            app.panel.outputs.clone(),
                            app.settings.output_id.clone(),
                        ));
                    }
                    HitId::PickHeadphones => {
                        picker = Some(DevicePickerRequest::Headphones(
                            app.panel.headphones.clone(),
                            app.settings.monitor_id.clone(),
                        ));
                    }
                    HitId::StartStop => app.toggle_audio(),
                    HitId::Mute => {
                        let m = !app.engine.muted();
                        app.engine.set_muted(m);
                        app.settings_changed();
                    }
                    HitId::ToggleEnabled => {
                        app.settings.enabled = !app.settings.enabled;
                        app.settings_changed();
                    }
                    HitId::ToggleFocus => {
                        app.settings.speech_focus = !app.settings.speech_focus;
                        app.settings_changed();
                    }
                    HitId::ToggleShare => {
                        app.settings.screen_share_safe = !app.settings.screen_share_safe;
                        app.settings_changed();
                    }
                    HitId::ToggleMonitor => app.toggle_monitor(),
                    HitId::ToggleAutoStart => {
                        let want = !Settings::auto_start();
                        if let Err(err) = Settings::set_auto_start(want) {
                            error_dialog(app.panel.hwnd, &err);
                        }
                        app.panel.sync_from_settings(&app.settings, &app.text);
                    }
                    HitId::ToggleResume => {
                        app.settings.resume_audio = !app.settings.resume_audio;
                        app.settings_changed();
                    }
                    HitId::ThemeAuto | HitId::ThemeDark | HitId::ThemeLight => {
                        app.settings.theme = match hit {
                            HitId::ThemeDark => "dark",
                            HitId::ThemeLight => "light",
                            _ => "auto",
                        }
                        .to_string();
                        app.panel.apply_theme(&app.settings.theme);
                        app.settings_changed();
                    }
                    HitId::LangAuto | HitId::LangPt | HitId::LangEn => {
                        app.settings.language = match hit {
                            HitId::LangPt => "pt",
                            HitId::LangEn => "en",
                            _ => "auto",
                        }
                        .to_string();
                        app.text = Strings::from_settings(&app.settings);
                        app.settings_changed();
                    }
                    HitId::Buf10 | HitId::Buf20 | HitId::Buf40 => {
                        app.settings.buffer_ms = match hit {
                            HitId::Buf20 => 20,
                            HitId::Buf40 => 40,
                            _ => 10,
                        };
                        app.settings_changed();
                    }
                    HitId::EditHotkey => {
                        app.panel.recording_hotkey = !app.panel.recording_hotkey;
                        app.panel.sync_from_settings(&app.settings, &app.text);
                    }
                    HitId::Refresh => {
                        refresh_devices_into(&mut app.panel, &mut app.settings, &app.text, false);
                    }
                    HitId::SharingHelp => {
                        info_dialog(app.panel.hwnd, app.text.get("sharingHelpBody"));
                    }
                }
            });

            if let Some(req) = picker {
                let chosen = match &req {
                    DevicePickerRequest::Input(list, cur)
                    | DevicePickerRequest::Output(list, cur)
                    | DevicePickerRequest::Headphones(list, cur) => {
                        show_device_picker(hwnd, list, cur.as_deref())
                    }
                };
                if let Some(id) = chosen {
                    APP.with(|cell| {
                        if let Ok(mut borrow) = cell.try_borrow_mut()
                            && let Some(app) = borrow.as_mut()
                        {
                            match req {
                                DevicePickerRequest::Input(_, _) => {
                                    app.settings.input_id = Some(id);
                                }
                                DevicePickerRequest::Output(_, _) => {
                                    app.settings.output_id = Some(id);
                                }
                                DevicePickerRequest::Headphones(_, _) => {
                                    app.settings.monitor_id = Some(id);
                                }
                            }
                            app.settings_changed();
                        }
                    });
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Ok(mut borrow) = cell.try_borrow_mut()
                    && let Some(app) = borrow.as_mut()
                {
                    if app.panel.dragging_slider {
                        app.panel.dragging_slider = false;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                    }
                    app.panel.set_pressed(None);
                }
            });
            return LRESULT(0);
        }
        WM_DESTROY => return LRESULT(0),
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn process_cpu_100ns() -> u64 {
    let mut create = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut create,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if ok.is_ok() {
        let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
        let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
        k + u
    } else {
        0
    }
}

fn confirm_dialog(hwnd: HWND, text: &str) -> bool {
    let body = to_wide(text);
    let title = to_wide("VoiceIsolate Tray");
    unsafe {
        MessageBoxW(
            Some(hwnd),
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}

fn warn_dialog(hwnd: HWND, text: &str) {
    let body = to_wide(text);
    let title = to_wide("VoiceIsolate Tray");
    unsafe {
        let _ = MessageBoxW(
            Some(hwnd),
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONWARNING,
        );
    }
}

fn info_dialog(hwnd: HWND, text: &str) {
    let body = to_wide(text);
    let title = to_wide("VoiceIsolate Tray");
    unsafe {
        let _ = MessageBoxW(
            Some(hwnd),
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn error_dialog(hwnd: HWND, text: &str) {
    let body = to_wide(text);
    let title = to_wide("VoiceIsolate Tray");
    unsafe {
        let _ = MessageBoxW(
            Some(hwnd),
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn run_self_test(report_path: Option<PathBuf>) -> i32 {
    let mut proc = match FrameProcessor::new(true, 100, false) {
        Ok(p) => p,
        Err(e) => {
            log_write(&format!("Self-test init failed: {e}"));
            return 1;
        }
    };
    let mut state: u32 = 0x1234_5678;
    let mut frame = [0.0f32; FRAME_SIZE];
    let frames = 1000usize;
    let mut in_power = 0.0f64;
    let mut out_power = 0.0f64;

    let start = Instant::now();
    for i in 0..frames {
        for s in &mut frame {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *s = (((state >> 8) as f32 / ((1u32 << 24) as f32)) * 2.0 - 1.0) * 0.04;
        }
        if i >= 100 {
            in_power += frame.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>();
        }
        proc.push(&frame, |out| {
            if i >= 100 {
                out_power += out.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>();
            }
        });
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let ms_per_frame = elapsed_ms / frames as f64;
    let reduction_db = 10.0 * (in_power / out_power.max(1e-20)).log10();

    if let Some(path) = report_path {
        let json = serde_json::json!({
            "Backend": Denoiser::backend_name(),
            "Frames": frames,
            "TotalMs": elapsed_ms,
            "MsPerFrame": ms_per_frame,
            "ReductionDb": reduction_db,
            "Passed": reduction_db > 6.0 && ms_per_frame < 5.0
        });
        let _ = std::fs::write(path, serde_json::to_string_pretty(&json).unwrap_or_default());
    }
    if reduction_db > 6.0 && ms_per_frame < 5.0 {
        0
    } else {
        1
    }
}
