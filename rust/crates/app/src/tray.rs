use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use voiceisolate_core::log_write;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, CreateIconIndirect, DestroyIcon, FindWindowW, HHOOK,
    HICON, ICONINFO, MSLLHOOKSTRUCT, PostMessageW, RegisterWindowMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_MOUSEWHEEL,
};
use windows::core::{GUID, PCWSTR};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
pub const WM_TRAY_WHEEL: u32 = WM_APP + 2;
pub const WM_ENGINE_EVENT: u32 = WM_APP + 3;
pub const WM_DEVICE_CHANGED: u32 = WM_APP + 4;

pub const TRAY_GUID: GUID = GUID::from_u128(0x33403EB8_4BD9_4494_B5EF_C8719CE60FE3);

static HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

pub fn show_panel_message() -> u32 {
    let name = to_wide("VoiceIsolateTray.ShowPanel");
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

pub fn taskbar_created_message() -> u32 {
    let name = to_wide("TaskbarCreated");
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

pub fn request_show_panel() {
    let title = to_wide("VoiceIsolateTray.MessageWindow");
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, PCWSTR(title.as_ptr()))
            && !hwnd.0.is_null()
        {
            let mut pid = 0u32;
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let _ = PostMessageW(Some(hwnd), show_panel_message(), WPARAM(0), LPARAM(0));
        }
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    data: NOTIFYICONDATAW,
    icons: HashMap<i32, HICON>,
    added: bool,
    last_visual: i32,
    last_tip: String,
    shortcut_id: i32,
    shortcut_keys: i32,
    hook: Option<HHOOK>,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            guidItem: TRAY_GUID,
            ..Default::default()
        };
        copy_wide(&mut data.szTip, "VoiceIsolate Tray");

        HOOK_TARGET_HWND.store(hwnd.0 as isize, Ordering::Release);
        let hook = unsafe {
            let hmod: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
            match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), Some(hmod), 0) {
                Ok(h) => {
                    HOOK_HANDLE.store(h.0 as isize, Ordering::Release);
                    Some(h)
                }
                Err(_) => {
                    log_write("Tray wheel hook unavailable; panel slider remains usable.");
                    None
                }
            }
        };

        let mut tray = Self {
            hwnd,
            data,
            icons: HashMap::new(),
            added: false,
            last_visual: -1,
            last_tip: String::new(),
            shortcut_id: 1,
            shortcut_keys: 0,
            hook,
        };
        tray.update(false, false, false, 0.0, 0.0, "VoiceIsolate Tray");
        tray
    }

    pub fn bounds(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            guidItem: TRAY_GUID,
        };
        unsafe { Shell_NotifyIconGetRect(&id).ok() }
    }

    pub fn handle_taskbar_created(&mut self) {
        self.added = false;
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &self.data).as_bool() {
                self.added = true;
                self.data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &self.data);
            }
        }
    }

    pub fn register_shortcut(&mut self, keys: i32) -> bool {
        let vk = (keys & 0xFFFF) as u32;
        let mods_raw = keys & !0xFFFF;
        // Reject bare modifier keys or missing modifiers.
        if vk == 0 || matches!(vk, 0x10 | 0x11 | 0x12) || mods_raw == 0 {
            return false;
        }
        if self.shortcut_keys == keys {
            return true;
        }
        let mut mods = MOD_NOREPEAT;
        if (mods_raw & 0x0004_0000) != 0 {
            mods |= MOD_ALT;
        }
        if (mods_raw & 0x0002_0000) != 0 {
            mods |= MOD_CONTROL;
        }
        if (mods_raw & 0x0001_0000) != 0 {
            mods |= MOD_SHIFT;
        }
        if mods == MOD_NOREPEAT {
            return false;
        }
        let next_id = if self.shortcut_id == 1 { 2 } else { 1 };
        let ok = unsafe { RegisterHotKey(Some(self.hwnd), next_id, HOT_KEY_MODIFIERS(mods.0), vk) };
        if ok.is_err() {
            return false;
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), self.shortcut_id);
        }
        self.shortcut_id = next_id;
        self.shortcut_keys = keys;
        true
    }

    pub fn notify(&mut self, message: &str) {
        self.data.uFlags |= NIF_INFO;
        copy_wide(&mut self.data.szInfoTitle, "VoiceIsolate Tray");
        copy_wide(&mut self.data.szInfo, message);
        self.data.dwInfoFlags = NIIF_WARNING;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.data);
        }
        self.data.uFlags &= !NIF_INFO;
        self.data.szInfo.fill(0);
    }

    pub fn update(
        &mut self,
        running: bool,
        enabled: bool,
        muted: bool,
        level: f32,
        reduction: f32,
        tooltip: &str,
    ) {
        let bars = ((level.max(0.0).sqrt() * 24.0) as i32).clamp(0, 24);
        let state = if !running {
            0
        } else if muted {
            1
        } else if !enabled {
            2
        } else if reduction >= 10.0 {
            4
        } else {
            3
        };
        let visual = state * 100 + bars;
        if visual == self.last_visual && tooltip == self.last_tip && self.added {
            return;
        }

        if visual != self.last_visual || self.data.hIcon.0.is_null() || !self.added {
            let icon = *self
                .icons
                .entry(visual)
                .or_insert_with(|| render_tray_icon(state, bars, running && !muted, muted));
            self.data.hIcon = icon;
            copy_wide(&mut self.data.szTip, tooltip);
            unsafe {
                let msg = if self.added { NIM_MODIFY } else { NIM_ADD };
                if Shell_NotifyIconW(msg, &self.data).as_bool() && !self.added {
                    self.added = true;
                    self.data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    let _ = Shell_NotifyIconW(NIM_SETVERSION, &self.data);
                }
            }
        } else {
            copy_wide(&mut self.data.szTip, tooltip);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &self.data);
            }
        }

        self.last_visual = visual;
        self.last_tip = tooltip.to_string();
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        HOOK_TARGET_HWND.store(0, Ordering::Release);
        if let Some(h) = self.hook.take() {
            HOOK_HANDLE.store(0, Ordering::Release);
            unsafe {
                let _ = UnhookWindowsHookEx(h);
            }
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), 1);
            let _ = UnregisterHotKey(Some(self.hwnd), 2);
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            for icon in self.icons.values() {
                let _ = DestroyIcon(*icon);
            }
        }
        self.icons.clear();
    }
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 as u32 == WM_MOUSEWHEEL {
        let target_raw = HOOK_TARGET_HWND.load(Ordering::Acquire);
        if target_raw != 0 {
            let hwnd = HWND(target_raw as *mut _);
            let mouse = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let id = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: 1,
                guidItem: TRAY_GUID,
            };
            if let Ok(rect) = unsafe { Shell_NotifyIconGetRect(&id) }
                && pt_in_rect(mouse.pt, rect)
            {
                let delta = ((mouse.mouseData >> 16) as i16) as isize;
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_TRAY_WHEEL, WPARAM(delta as usize), LPARAM(0));
                }
            }
        }
    }
    let h = HOOK_HANDLE.load(Ordering::Acquire);
    unsafe { CallNextHookEx(Some(HHOOK(h as *mut _)), code, wparam, lparam) }
}

fn pt_in_rect(pt: POINT, r: RECT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// Renders a crisp 32x32 ARGB tray icon matching the C# design:
/// microphone capsule + stand + live level bar on the right + optional mute slash.
fn render_tray_icon(state: i32, bars: i32, show_level: bool, muted: bool) -> HICON {
    let color: (u8, u8, u8) = match state {
        0 => (148, 163, 184), // idle slate
        1 => (248, 113, 113), // muted red
        2 => (251, 191, 36),  // bypass amber
        4 => (56, 189, 248),  // strong reduction sky blue
        _ => (74, 222, 128),  // live green
    };

    let mut pixels = [0u32; 32 * 32];
    let set_px = |buf: &mut [u32; 32 * 32], x: i32, y: i32, r: u8, g: u8, b: u8, a: u8| {
        if (0..32).contains(&x) && (0..32).contains(&y) {
            // Premultiplied BGRA for 32-bit Windows icons
            let ar = ((r as u32 * a as u32) / 255) & 0xFF;
            let ag = ((g as u32 * a as u32) / 255) & 0xFF;
            let ab = ((b as u32 * a as u32) / 255) & 0xFF;
            buf[(y * 32 + x) as usize] = ((a as u32) << 24) | (ar << 16) | (ag << 8) | ab;
        }
    };

    // Draw microphone capsule (centered around x=12, y=3..19, width=10)
    for y in 3..=19 {
        for x in 7..=17 {
            let dx = if x < 11 {
                11 - x
            } else if x > 13 {
                x - 13
            } else {
                0
            };
            let dy = if y < 7 {
                7 - y
            } else if y > 15 {
                y - 15
            } else {
                0
            };
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            if (2.5..=4.8).contains(&dist) {
                set_px(&mut pixels, x, y, color.0, color.1, color.2, 255);
            }
        }
    }

    // Draw U-shaped cradle arc (center x=12, y=15, radius=8, lower half)
    for y in 15..=24 {
        for x in 3..=21 {
            let dx = (x - 12) as f32;
            let dy = (y - 15) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if (7.2..=9.4).contains(&dist) {
                set_px(&mut pixels, x, y, color.0, color.1, color.2, 255);
            }
        }
    }

    // Stem + base
    for y in 23..=28 {
        set_px(&mut pixels, 11, y, color.0, color.1, color.2, 255);
        set_px(&mut pixels, 12, y, color.0, color.1, color.2, 255);
        set_px(&mut pixels, 13, y, color.0, color.1, color.2, 255);
    }
    for x in 7..=17 {
        set_px(&mut pixels, x, 27, color.0, color.1, color.2, 255);
        set_px(&mut pixels, x, 28, color.0, color.1, color.2, 255);
    }

    // Background level bar track (x=26..30, y=4..28)
    for y in 4..28 {
        for x in 26..30 {
            set_px(&mut pixels, x, y, 148, 163, 184, 80);
        }
    }

    // Active level fill
    if show_level && bars > 0 {
        let top = (28 - bars).clamp(4, 28);
        for y in top..28 {
            for x in 26..30 {
                set_px(&mut pixels, x, y, color.0, color.1, color.2, 255);
            }
        }
    }

    // Mute diagonal slash
    if muted {
        for i in 0..24 {
            let x = 3 + (i * 18) / 24;
            let y = 27 - i;
            for ox in -1..=1 {
                set_px(&mut pixels, x + ox, y, color.0, color.1, color.2, 255);
            }
        }
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 32,
            biHeight: -32, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp_color) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            return HICON::default();
        };
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, 32 * 32);
        }
        let hbmp_mask = CreateBitmap(32, 32, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbmp_mask,
            hbmColor: hbmp_color,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(hbmp_color.into());
        let _ = DeleteObject(hbmp_mask.into());
        icon
    }
}

pub fn key_name(keys: i32) -> String {
    let mut parts = Vec::new();
    if (keys & 0x0002_0000) != 0 {
        parts.push("Ctrl".to_string());
    }
    if (keys & 0x0004_0000) != 0 {
        parts.push("Alt".to_string());
    }
    if (keys & 0x0001_0000) != 0 {
        parts.push("Shift".to_string());
    }
    let vk = (keys & 0xFFFF) as u32;
    let key_str = match vk {
        0x30..=0x39 | 0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x20 => "Space".to_string(),
        _ => format!("VK_{vk:02X}"),
    };
    parts.push(key_str);
    parts.join("+")
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide<const N: usize>(dst: &mut [u16; N], src: &str) {
    dst.fill(0);
    for (slot, ch) in dst.iter_mut().take(N.saturating_sub(1)).zip(src.encode_utf16()) {
        *slot = ch;
    }
}
