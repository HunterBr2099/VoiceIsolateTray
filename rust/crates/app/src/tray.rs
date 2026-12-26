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

/// Renders a crisp 32x32 anti-aliased ARGB tray icon matching the new VoiceIsolate emblem:
/// rounded obsidian badge + 5 live equalizer/voice-wave bars (animating with level) + optional mute slash.
fn render_tray_icon(state: i32, bars: i32, show_level: bool, muted: bool) -> HICON {
    let accent: (u8, u8, u8) = match state {
        0 => (148, 163, 184), // idle slate
        1 => (248, 113, 113), // muted red
        2 => (251, 191, 36),  // bypass amber
        4 => (56, 189, 248),  // strong reduction sky blue
        _ => (52, 211, 153),  // live emerald
    };

    let sdf_rbox = |px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32| -> f32 {
        let dx = (px - cx).abs() - (hx - r);
        let dy = (py - cy).abs() - (hy - r);
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
    };

    let level_norm = if show_level {
        (bars as f32 / 24.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let wave_bars: [(f32, f32); 5] = [
        (0.24, 0.11 + 0.06 * level_norm),
        (0.37, 0.18 + 0.12 * level_norm),
        (0.50, 0.24 + 0.14 * level_norm),
        (0.63, 0.18 + 0.12 * level_norm),
        (0.76, 0.11 + 0.06 * level_norm),
    ];

    let mut pixels = [0u32; 32 * 32];
    for y in 0..32 {
        let ny = (y as f32 + 0.5) / 32.0;
        for x in 0..32 {
            let nx = (x as f32 + 0.5) / 32.0;
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);

            let blend = |r: &mut f32, g: &mut f32, b: &mut f32, a: &mut f32, fr: f32, fg: f32, fb: f32, fa: f32| {
                let fa = fa.clamp(0.0, 1.0);
                let inv = 1.0 - fa;
                *r = *r * inv + fr * fa;
                *g = *g * inv + fg * fa;
                *b = *b * inv + fb * fa;
                *a = (*a + fa * (1.0 - *a)).clamp(0.0, 1.0);
            };

            let d_bg = sdf_rbox(nx, ny, 0.5, 0.5, 0.47, 0.47, 0.22) * 32.0;
            let cov_bg = (0.5 - d_bg).clamp(0.0, 1.0);
            if cov_bg > 0.0 {
                blend(&mut r, &mut g, &mut b, &mut a, 16.0 / 255.0, 20.0 / 255.0, 32.0 / 255.0, cov_bg);

                // Subtle colored rim border indicating state
                let inner_cov = (0.5 - (d_bg + 1.4)).clamp(0.0, 1.0);
                let rim = (cov_bg - inner_cov).clamp(0.0, 1.0);
                if rim > 0.0 {
                    blend(
                        &mut r,
                        &mut g,
                        &mut b,
                        &mut a,
                        accent.0 as f32 / 255.0,
                        accent.1 as f32 / 255.0,
                        accent.2 as f32 / 255.0,
                        rim * 0.85,
                    );
                }

                // 5 waveform bars
                for (bx, bh) in wave_bars {
                    let d_bar = sdf_rbox(nx, ny, bx, 0.5, 0.048, bh, 0.048) * 32.0;
                    let cov_bar = (0.5 - d_bar).clamp(0.0, 1.0);
                    if cov_bar > 0.0 {
                        blend(
                            &mut r,
                            &mut g,
                            &mut b,
                            &mut a,
                            accent.0 as f32 / 255.0,
                            accent.1 as f32 / 255.0,
                            accent.2 as f32 / 255.0,
                            cov_bar,
                        );
                    }
                }

                // Mute diagonal slash
                if muted {
                    let dist_line = ((nx + ny) - 1.0).abs() * 0.7071 * 32.0;
                    let cov_slash = (1.6 - dist_line).clamp(0.0, 1.0) * cov_bg;
                    if cov_slash > 0.0 {
                        blend(&mut r, &mut g, &mut b, &mut a, 248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0, cov_slash);
                    }
                }
            }

            let pa = (a * 255.0 + 0.5) as u32;
            let pr = ((r * a * 255.0 + 0.5) as u32).min(255);
            let pg = ((g * a * 255.0 + 0.5) as u32).min(255);
            let pb = ((b * a * 255.0 + 0.5) as u32).min(255);
            pixels[y * 32 + x] = (pa << 24) | (pr << 16) | (pg << 8) | pb;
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
