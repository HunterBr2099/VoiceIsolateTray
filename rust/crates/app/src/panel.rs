use crate::strings::Strings;
use crate::tray::{key_name, to_wide};
use std::cell::RefCell;
use voiceisolate_core::{AudioDevice, AudioEngine, Settings};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY,
    GetMonitorInfoW, HFONT, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, GetWindowRect, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
    ShowWindow, WINDOW_EX_STYLE, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::PCWSTR;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Studio,
    Advanced,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Ready,
    Live,
    Strong,
    Bypass,
    Muted,
    Reconnecting,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HitId {
    TabStudio,
    TabAdvanced,
    PickInput,
    PickOutput,
    PickHeadphones,
    StartStop,
    Mute,
    ToggleEnabled,
    SliderStrength,
    ToggleFocus,
    ToggleShare,
    ToggleMonitor,
    ToggleAutoStart,
    ToggleResume,
    ThemeAuto,
    ThemeDark,
    ThemeLight,
    LangAuto,
    LangPt,
    LangEn,
    Buf10,
    Buf20,
    Buf40,
    EditHotkey,
    Refresh,
    SharingHelp,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: (u8, u8, u8),
    pub hero_top: (u8, u8, u8),
    pub hero_bot: (u8, u8, u8),
    pub card: (u8, u8, u8),
    pub card_hover: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub border_subtle: (u8, u8, u8),
    pub track: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub accent_bright: (u8, u8, u8),
    pub accent_text: (u8, u8, u8),
    pub green: (u8, u8, u8),
    pub sky: (u8, u8, u8),
    pub amber: (u8, u8, u8),
    pub red: (u8, u8, u8),
    pub slate: (u8, u8, u8),
}

impl Palette {
    pub fn resolve(theme_setting: &str) -> Self {
        let dark = match theme_setting {
            "dark" => true,
            "light" => false,
            _ => is_system_dark_mode(),
        };
        if dark {
            // RecompLauncher-inspired deep OLED obsidian + luminous indigo/emerald accents
            Self {
                dark: true,
                bg: (11, 13, 18),
                hero_top: (22, 27, 42),
                hero_bot: (13, 16, 24),
                card: (19, 22, 31),
                card_hover: (27, 32, 46),
                border: (40, 47, 66),
                border_subtle: (29, 34, 48),
                track: (33, 39, 54),
                text: (242, 245, 250),
                muted: (138, 150, 173),
                accent: (99, 102, 241),        // luminous indigo
                accent_bright: (129, 140, 248),
                accent_text: (255, 255, 255),
                green: (16, 185, 129),
                sky: (56, 189, 248),
                amber: (245, 158, 11),
                red: (239, 68, 68),
                slate: (100, 116, 139),
            }
        } else {
            Self {
                dark: false,
                bg: (243, 245, 249),
                hero_top: (232, 237, 250),
                hero_bot: (243, 245, 249),
                card: (255, 255, 255),
                card_hover: (246, 248, 252),
                border: (212, 220, 232),
                border_subtle: (226, 232, 240),
                track: (220, 226, 236),
                text: (15, 23, 42),
                muted: (100, 116, 139),
                accent: (79, 70, 229),
                accent_bright: (99, 102, 241),
                accent_text: (255, 255, 255),
                green: (5, 150, 105),
                sky: (2, 132, 199),
                amber: (217, 119, 6),
                red: (220, 38, 38),
                slate: (100, 116, 139),
            }
        }
    }
}

#[derive(Clone)]
struct RenderModel {
    palette: Palette,
    dpi: i32,
    tab: Tab,
    hovered: Option<HitId>,
    pressed: Option<HitId>,
    status_kind: StatusKind,
    status_text: String,
    tagline: String,
    studio_tab: String,
    advanced_tab: String,
    lbl_input: String,
    lbl_output: String,
    input_name: String,
    output_name: String,
    route_text: String,
    start_text: String,
    mute_text: String,
    running: bool,
    muted: bool,
    reconnecting: bool,
    enabled: bool,
    strength: i32,
    strength_badge: String,
    lbl_suppression: String,
    lbl_strength: String,
    lbl_focus: String,
    speech_focus: bool,
    lbl_share: String,
    screen_share_safe: bool,
    lbl_monitor: String,
    monitoring: bool,
    monitor_enabled: bool,
    meter_level: f32,
    meter_suppressed: bool,
    reduction_db: f32,
    metrics_left: String,
    metrics_right: String,
    // Advanced tab
    lbl_monitor_dev: String,
    headphones_name: String,
    lbl_autostart: String,
    autostart: bool,
    lbl_resume: String,
    resume_audio: bool,
    lbl_theme: String,
    theme_setting: String,
    lbl_lang: String,
    lang_setting: String,
    lbl_buffer: String,
    buffer_ms: i32,
    lbl_hotkey: String,
    hotkey_text: String,
    recording_hotkey: bool,
    tip_focus: String,
    tip_share: String,
    tip_hotkey: String,
    strong_suppression_text: String,
    lbl_refresh: String,
    lbl_help: String,
    lbl_local: String,
    hits: Vec<(HitId, RECT)>,
    slider_track: RECT,
}

impl Default for RenderModel {
    fn default() -> Self {
        Self {
            palette: Palette::resolve("dark"),
            dpi: 96,
            tab: Tab::Studio,
            hovered: None,
            pressed: None,
            status_kind: StatusKind::Ready,
            status_text: String::new(),
            tagline: String::new(),
            studio_tab: "Estúdio".into(),
            advanced_tab: "Avançado".into(),
            lbl_input: String::new(),
            lbl_output: String::new(),
            input_name: String::new(),
            output_name: String::new(),
            route_text: String::new(),
            start_text: String::new(),
            mute_text: String::new(),
            running: false,
            muted: false,
            reconnecting: false,
            enabled: true,
            strength: 80,
            strength_badge: "80%".into(),
            lbl_suppression: String::new(),
            lbl_strength: String::new(),
            lbl_focus: String::new(),
            speech_focus: false,
            lbl_share: String::new(),
            screen_share_safe: true,
            lbl_monitor: String::new(),
            monitoring: false,
            monitor_enabled: false,
            meter_level: 0.0,
            meter_suppressed: false,
            reduction_db: 0.0,
            metrics_left: String::new(),
            metrics_right: String::new(),
            lbl_monitor_dev: String::new(),
            headphones_name: String::new(),
            lbl_autostart: String::new(),
            autostart: false,
            lbl_resume: String::new(),
            resume_audio: false,
            lbl_theme: String::new(),
            theme_setting: "auto".into(),
            lbl_lang: String::new(),
            lang_setting: "auto".into(),
            lbl_buffer: String::new(),
            buffer_ms: 10,
            lbl_hotkey: String::new(),
            hotkey_text: "Ctrl+Alt+N".into(),
            recording_hotkey: false,
            tip_focus: String::new(),
            tip_share: String::new(),
            tip_hotkey: String::new(),
            strong_suppression_text: String::new(),
            lbl_refresh: String::new(),
            lbl_help: String::new(),
            lbl_local: String::new(),
            hits: Vec::new(),
            slider_track: RECT::default(),
        }
    }
}

thread_local! {
    static RENDER: RefCell<RenderModel> = RefCell::new(RenderModel::default());
}

fn sc(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

fn c_ref(c: (u8, u8, u8)) -> COLORREF {
    COLORREF((c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16))
}

fn blend_px(dst: u32, r: u8, g: u8, b: u8, alpha: f32) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let nr = (r as f32 * a + dr * inv).round() as u32;
    let ng = (g as f32 * a + dg * inv).round() as u32;
    let nb = (b as f32 * a + db * inv).round() as u32;
    0xFF00_0000 | (nr << 16) | (ng << 8) | nb
}

fn lerp_color(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * t).round() as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * t).round() as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * t).round() as u8,
    )
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    w: i32,
    h: i32,
}

impl<'a> Canvas<'a> {
    fn fill_solid(&mut self, c: (u8, u8, u8)) {
        let px = 0xFF00_0000 | ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32);
        self.pixels.fill(px);
    }

    fn fill_vgrad(&mut self, r: RECT, top: (u8, u8, u8), bot: (u8, u8, u8)) {
        let x0 = r.left.max(0);
        let x1 = r.right.min(self.w);
        let y0 = r.top.max(0);
        let y1 = r.bottom.min(self.h);
        let span = (r.bottom - r.top).max(1) as f32;
        for y in y0..y1 {
            let t = (y - r.top) as f32 / span;
            let c = lerp_color(top, bot, t);
            let px = 0xFF00_0000 | ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32);
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                self.pixels[row + x as usize] = px;
            }
        }
    }

    /// Anti-aliased SDF rounded rectangle with optional 1px border.
    fn round_rect(
        &mut self,
        r: RECT,
        radius: f32,
        fill: (u8, u8, u8),
        fill_alpha: f32,
        border: Option<(u8, u8, u8)>,
    ) {
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let cx = (r.left + r.right) as f32 * 0.5;
        let cy = (r.top + r.bottom) as f32 * 0.5;
        let hx = (r.right - r.left) as f32 * 0.5;
        let hy = (r.bottom - r.top) as f32 * 0.5;
        let rad = radius.min(hx).min(hy);
        let bx = hx - rad;
        let by = hy - rad;

        let x0 = (r.left - 1).max(0);
        let x1 = (r.right + 1).min(self.w);
        let y0 = (r.top - 1).max(0);
        let y1 = (r.bottom + 1).min(self.h);

        for y in y0..y1 {
            let py = y as f32 + 0.5 - cy;
            let dy = py.abs() - by;
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                let px = x as f32 + 0.5 - cx;
                let dx = px.abs() - bx;
                let ox = dx.max(0.0);
                let oy = dy.max(0.0);
                let dist = (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - rad;

                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let idx = row + x as usize;
                let mut dst = self.pixels[idx];
                if fill_alpha > 0.0 {
                    dst = blend_px(dst, fill.0, fill.1, fill.2, cov * fill_alpha);
                }
                if let Some(bc) = border {
                    let inner_cov = (0.5 - (dist + 1.0)).clamp(0.0, 1.0);
                    let border_cov = (cov - inner_cov).clamp(0.0, 1.0);
                    if border_cov > 0.0 {
                        dst = blend_px(dst, bc.0, bc.1, bc.2, border_cov);
                    }
                }
                self.pixels[idx] = dst;
            }
        }
    }

    fn circle(&mut self, cx: f32, cy: f32, radius: f32, c: (u8, u8, u8), alpha: f32) {
        let x0 = ((cx - radius - 1.5).floor() as i32).max(0);
        let x1 = ((cx + radius + 1.5).ceil() as i32).min(self.w);
        let y0 = ((cy - radius - 1.5).floor() as i32).max(0);
        let y1 = ((cy + radius + 1.5).ceil() as i32).min(self.h);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt() - radius;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let idx = row + x as usize;
                    self.pixels[idx] = blend_px(self.pixels[idx], c.0, c.1, c.2, cov * alpha);
                }
            }
        }
    }

    fn toggle_switch(&mut self, r: RECT, on: bool, enabled: bool, pal: &Palette) {
        let h = (r.bottom - r.top) as f32;
        let rad = h * 0.5;
        let bg = if !enabled {
            pal.track
        } else if on {
            pal.green
        } else {
            pal.track
        };
        let border = if on && enabled { None } else { Some(pal.border) };
        self.round_rect(r, rad, bg, if enabled { 1.0 } else { 0.5 }, border);

        let knob_r = (h * 0.36).max(3.0);
        let cy = (r.top + r.bottom) as f32 * 0.5;
        let cx = if on {
            r.right as f32 - rad
        } else {
            r.left as f32 + rad
        };
        let knob_c = if enabled { (255, 255, 255) } else { pal.muted };
        self.circle(cx, cy, knob_r, knob_c, 1.0);
    }
}

pub fn paint_global(hwnd: HWND) -> bool {
    let mut ps = PAINTSTRUCT::default();
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    let w = (client.right - client.left).max(1);
    let h = (client.bottom - client.top).max(1);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        let mem_dc = CreateCompatibleDC(Some(hdc));
        let Ok(dib) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            let _ = EndPaint(hwnd, &ps);
            return false;
        };
        let old_bmp = SelectObject(mem_dc, dib.into());

        if !bits.is_null() {
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
            RENDER.with(|cell| {
                let mut m = cell.borrow_mut();
                draw_ui(mem_dc, pixels, w, h, &mut m);
            });
        }

        let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem_dc);
        let _ = EndPaint(hwnd, &ps);
    }
    true
}

fn draw_ui(hdc: windows::Win32::Graphics::Gdi::HDC, pixels: &mut [u32], w: i32, h: i32, m: &mut RenderModel) {
    let dpi = m.dpi;
    let s = |v: i32| sc(v, dpi);
    let pal = m.palette;
    m.hits.clear();
    m.slider_track = RECT::default();

    let mut canvas = Canvas { pixels, w, h };
    canvas.fill_solid(pal.bg);

    // Top Hero Banner (RecompLauncher-inspired atmospheric gradient)
    let hero_h = s(106);
    canvas.fill_vgrad(
        RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: hero_h,
        },
        pal.hero_top,
        pal.hero_bot,
    );

    let status_color = match m.status_kind {
        StatusKind::Live => pal.green,
        StatusKind::Strong => pal.sky,
        StatusKind::Bypass | StatusKind::Reconnecting => pal.amber,
        StatusKind::Muted | StatusKind::Error => pal.red,
        StatusKind::Ready => pal.accent,
    };

    // Luminous 3px accent strip at top edge
    canvas.fill_vgrad(
        RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: s(3),
        },
        status_color,
        status_color,
    );

    let pad = s(16);
    let cw = w - pad * 2;
    let inner = s(14);
    let ix = pad + inner;
    let iw = cw - inner * 2;

    // Status pill (top-right inside hero)
    let pill_w = s(156);
    let pill_h = s(26);
    let status_pill = RECT {
        left: w - pad - pill_w,
        top: s(18),
        right: w - pad,
        bottom: s(18) + pill_h,
    };
    // Version badge pill right beside title
    let ver_rc = RECT {
        left: pad + s(134),
        top: s(20),
        right: pad + s(182),
        bottom: s(39),
    };
    canvas.round_rect(ver_rc, s(6) as f32, pal.accent, 0.22, Some(pal.accent));
    canvas.round_rect(
        status_pill,
        pill_h as f32 * 0.5,
        pal.card,
        0.92,
        Some(pal.border),
    );
    // Glowing status dot
    canvas.circle(
        (status_pill.left + s(13)) as f32,
        (status_pill.top + status_pill.bottom) as f32 * 0.5,
        s(6) as f32,
        status_color,
        0.25,
    );
    canvas.circle(
        (status_pill.left + s(13)) as f32,
        (status_pill.top + status_pill.bottom) as f32 * 0.5,
        s(4) as f32,
        status_color,
        1.0,
    );

    // VU Meter bar inside hero bottom
    let meter_rect = RECT {
        left: pad,
        top: s(78),
        right: pad + cw,
        bottom: s(86),
    };
    canvas.round_rect(meter_rect, s(4) as f32, pal.track, 1.0, None);
    let fill_w =
        ((meter_rect.right - meter_rect.left) as f32 * (m.meter_level.max(0.0).sqrt() * 2.0).clamp(0.0, 1.0))
            as i32;
    if fill_w > 2 {
        let mc = if m.meter_suppressed {
            pal.sky
        } else {
            pal.green
        };
        canvas.round_rect(
            RECT {
                left: meter_rect.left,
                top: meter_rect.top,
                right: (meter_rect.left + fill_w.max(s(8))).min(meter_rect.right),
                bottom: meter_rect.bottom,
            },
            s(4) as f32,
            mc,
            1.0,
            None,
        );
    }

    // Segmented Tab Switcher (Studio | Advanced)
    let tab_y = s(104);
    let tab_h = s(34);
    let tab_bar = RECT {
        left: pad,
        top: tab_y,
        right: pad + cw,
        bottom: tab_y + tab_h,
    };
    canvas.round_rect(tab_bar, s(10) as f32, pal.card, 1.0, Some(pal.border_subtle));
    let tab_inset = s(3);
    let half_tab = (cw - tab_inset * 3) / 2;
    let tab_studio_rc = RECT {
        left: pad + tab_inset,
        top: tab_y + tab_inset,
        right: pad + tab_inset + half_tab,
        bottom: tab_y + tab_h - tab_inset,
    };
    let tab_adv_rc = RECT {
        left: tab_studio_rc.right + tab_inset,
        top: tab_y + tab_inset,
        right: pad + cw - tab_inset,
        bottom: tab_y + tab_h - tab_inset,
    };
    m.hits.push((HitId::TabStudio, tab_studio_rc));
    m.hits.push((HitId::TabAdvanced, tab_adv_rc));

    for (tid, rc, active) in [
        (HitId::TabStudio, tab_studio_rc, m.tab == Tab::Studio),
        (HitId::TabAdvanced, tab_adv_rc, m.tab == Tab::Advanced),
    ] {
        if active {
            canvas.round_rect(rc, s(8) as f32, pal.accent, 1.0, None);
        } else if m.hovered == Some(tid) {
            canvas.round_rect(rc, s(8) as f32, pal.card_hover, 1.0, None);
        }
    }

    // Collect text draw commands so GDI text renders AFTER all pixel drawing!
    struct TextItem {
        rect: RECT,
        text: String,
        color: (u8, u8, u8),
        font_kind: u8, // 0=reg, 1=bold, 2=title, 3=small
        flags: u32,
    }
    let mut texts: Vec<TextItem> = Vec::with_capacity(32);

    texts.push(TextItem {
        rect: RECT {
            left: pad,
            top: s(14),
            right: ver_rc.left - s(4),
            bottom: s(44),
        },
        text: "VoiceIsolate".into(),
        color: pal.text,
        font_kind: 2,
        flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
    });
    texts.push(TextItem {
        rect: ver_rc,
        text: concat!("v", env!("CARGO_PKG_VERSION")).into(),
        color: pal.accent_bright,
        font_kind: 3,
        flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
    });
    texts.push(TextItem {
        rect: RECT {
            left: pad,
            top: s(44),
            right: w - pad,
            bottom: s(64),
        },
        text: m.tagline.clone(),
        color: pal.muted,
        font_kind: 3,
        flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
    });
    texts.push(TextItem {
        rect: RECT {
            left: status_pill.left + s(24),
            top: status_pill.top,
            right: status_pill.right - s(10),
            bottom: status_pill.bottom,
        },
        text: m.status_text.clone(),
        color: pal.text,
        font_kind: 3,
        flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
    });
    texts.push(TextItem {
        rect: tab_studio_rc,
        text: m.studio_tab.clone(),
        color: if m.tab == Tab::Studio {
            pal.accent_text
        } else {
            pal.muted
        },
        font_kind: 1,
        flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
    });
    texts.push(TextItem {
        rect: tab_adv_rc,
        text: m.advanced_tab.clone(),
        color: if m.tab == Tab::Advanced {
            pal.accent_text
        } else {
            pal.muted
        },
        font_kind: 1,
        flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
    });

    let mut y = tab_y + tab_h + s(12);

    if m.tab == Tab::Studio {
        // Card 1: Audio Route
        let card1_top = y;
        let card1_h = s(150);
        let card1 = RECT {
            left: pad,
            top: card1_top,
            right: pad + cw,
            bottom: card1_top + card1_h,
        };
        canvas.round_rect(card1, s(12) as f32, pal.card, 1.0, Some(pal.border_subtle));

        let mut cy = card1_top + s(10);
        texts.push(TextItem {
            rect: RECT {
                left: ix,
                top: cy,
                right: ix + iw,
                bottom: cy + s(14),
            },
            text: m.lbl_input.clone(),
            color: pal.muted,
            font_kind: 3,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
        });
        cy += s(17);

        let in_rc = RECT {
            left: ix,
            top: cy,
            right: ix + iw,
            bottom: cy + s(32),
        };
        let can_edit_dev = !m.running && !m.reconnecting;
        let in_bg = if can_edit_dev && m.hovered == Some(HitId::PickInput) {
            pal.card_hover
        } else {
            pal.bg
        };
        canvas.round_rect(in_rc, s(8) as f32, in_bg, 1.0, Some(pal.border));
        if can_edit_dev {
            m.hits.push((HitId::PickInput, in_rc));
        }
        texts.push(TextItem {
            rect: RECT {
                left: in_rc.left + s(10),
                top: in_rc.top,
                right: in_rc.right - s(24),
                bottom: in_rc.bottom,
            },
            text: m.input_name.clone(),
            color: if can_edit_dev { pal.text } else { pal.muted },
            font_kind: 0,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
        });
        texts.push(TextItem {
            rect: RECT {
                left: in_rc.right - s(22),
                top: in_rc.top,
                right: in_rc.right - s(8),
                bottom: in_rc.bottom,
            },
            text: "▾".into(),
            color: pal.muted,
            font_kind: 0,
            flags: (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
        });
        cy += s(40);

        texts.push(TextItem {
            rect: RECT {
                left: ix,
                top: cy,
                right: ix + iw,
                bottom: cy + s(14),
            },
            text: m.lbl_output.clone(),
            color: pal.muted,
            font_kind: 3,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
        });
        cy += s(17);

        let out_rc = RECT {
            left: ix,
            top: cy,
            right: ix + iw,
            bottom: cy + s(32),
        };
        let out_bg = if can_edit_dev && m.hovered == Some(HitId::PickOutput) {
            pal.card_hover
        } else {
            pal.bg
        };
        canvas.round_rect(out_rc, s(8) as f32, out_bg, 1.0, Some(pal.border));
        if can_edit_dev {
            m.hits.push((HitId::PickOutput, out_rc));
        }
        texts.push(TextItem {
            rect: RECT {
                left: out_rc.left + s(10),
                top: out_rc.top,
                right: out_rc.right - s(24),
                bottom: out_rc.bottom,
            },
            text: m.output_name.clone(),
            color: if can_edit_dev { pal.text } else { pal.muted },
            font_kind: 0,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
        });
        texts.push(TextItem {
            rect: RECT {
                left: out_rc.right - s(22),
                top: out_rc.top,
                right: out_rc.right - s(8),
                bottom: out_rc.bottom,
            },
            text: "▾".into(),
            color: pal.muted,
            font_kind: 0,
            flags: (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
        });
        cy += s(36);

        texts.push(TextItem {
            rect: RECT {
                left: ix,
                top: cy,
                right: ix + iw,
                bottom: cy + s(18),
            },
            text: m.route_text.clone(),
            color: pal.muted,
            font_kind: 3,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
        });

        y = card1.bottom + s(12);

        // Action Row: Primary Start/Stop + Mute
        let btn_h = s(40);
        let gap = s(8);
        let mute_w = s(126);
        let start_rc = RECT {
            left: pad,
            top: y,
            right: pad + cw - mute_w - gap,
            bottom: y + btn_h,
        };
        let mute_rc = RECT {
            left: start_rc.right + gap,
            top: y,
            right: pad + cw,
            bottom: y + btn_h,
        };
        m.hits.push((HitId::StartStop, start_rc));
        if m.running {
            m.hits.push((HitId::Mute, mute_rc));
        }

        let start_base = if m.running || m.reconnecting {
            pal.red
        } else {
            pal.green
        };
        let start_col = if m.pressed == Some(HitId::StartStop) {
            lerp_color(start_base, (0, 0, 0), 0.18)
        } else if m.hovered == Some(HitId::StartStop) {
            lerp_color(start_base, (255, 255, 255), 0.10)
        } else {
            start_base
        };
        canvas.round_rect(start_rc, s(10) as f32, start_col, 1.0, None);
        texts.push(TextItem {
            rect: start_rc,
            text: m.start_text.clone(),
            color: if m.running || m.reconnecting {
                (255, 255, 255)
            } else {
                (6, 24, 18)
            },
            font_kind: 1,
            flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
        });

        let mute_bg = if m.running && m.muted {
            pal.red
        } else if m.running && m.hovered == Some(HitId::Mute) {
            pal.card_hover
        } else {
            pal.card
        };
        canvas.round_rect(
            mute_rc,
            s(10) as f32,
            mute_bg,
            if m.running { 1.0 } else { 0.5 },
            Some(if m.running && m.muted {
                pal.red
            } else {
                pal.border
            }),
        );
        texts.push(TextItem {
            rect: mute_rc,
            text: m.mute_text.clone(),
            color: if !m.running {
                pal.muted
            } else if m.muted {
                (255, 255, 255)
            } else {
                pal.text
            },
            font_kind: 1,
            flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
        });

        y += btn_h + s(12);

        // Card 2: Filters & Slider
        let card2_top = y;
        let card2_h = s(212);
        let card2 = RECT {
            left: pad,
            top: card2_top,
            right: pad + cw,
            bottom: card2_top + card2_h,
        };
        canvas.round_rect(card2, s(12) as f32, pal.card, 1.0, Some(pal.border_subtle));

        let sw_w = s(40);
        let sw_h = s(22);
        let mut fy = card2_top + s(12);

        // Row: Noise suppression toggle
        let row_en = RECT {
            left: ix,
            top: fy,
            right: ix + iw,
            bottom: fy + s(26),
        };
        let sw_en = RECT {
            left: row_en.right - sw_w,
            top: fy + s(2),
            right: row_en.right,
            bottom: fy + s(2) + sw_h,
        };
        canvas.toggle_switch(sw_en, m.enabled, true, &pal);
        m.hits.push((HitId::ToggleEnabled, row_en));
        texts.push(TextItem {
            rect: RECT {
                left: row_en.left,
                top: row_en.top,
                right: sw_en.left - s(8),
                bottom: row_en.bottom,
            },
            text: m.lbl_suppression.clone(),
            color: pal.text,
            font_kind: 1,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
        });
        fy += s(34);

        // Row: Strength label + badge + custom slider
        texts.push(TextItem {
            rect: RECT {
                left: ix,
                top: fy,
                right: ix + iw - s(90),
                bottom: fy + s(18),
            },
            text: m.lbl_strength.clone(),
            color: pal.muted,
            font_kind: 3,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
        });
        texts.push(TextItem {
            rect: RECT {
                left: ix + iw - s(110),
                top: fy,
                right: ix + iw,
                bottom: fy + s(18),
            },
            text: m.strength_badge.clone(),
            color: pal.accent_bright,
            font_kind: 1,
            flags: (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
        });
        fy += s(22);

        let slider_hit = RECT {
            left: ix,
            top: fy,
            right: ix + iw,
            bottom: fy + s(24),
        };
        let track_y = fy + s(10);
        let track_rc = RECT {
            left: ix,
            top: track_y,
            right: ix + iw,
            bottom: track_y + s(6),
        };
        m.slider_track = track_rc;
        m.hits.push((HitId::SliderStrength, slider_hit));
        canvas.round_rect(track_rc, s(3) as f32, pal.track, 1.0, None);
        let pct = (m.strength.clamp(0, 100) as f32) / 100.0;
        let thumb_x = track_rc.left as f32 + (track_rc.right - track_rc.left) as f32 * pct;
        if thumb_x > track_rc.left as f32 + 2.0 {
            canvas.round_rect(
                RECT {
                    left: track_rc.left,
                    top: track_rc.top,
                    right: thumb_x.round() as i32,
                    bottom: track_rc.bottom,
                },
                s(3) as f32,
                pal.accent,
                1.0,
                None,
            );
        }
        let thumb_r = if m.hovered == Some(HitId::SliderStrength)
            || m.pressed == Some(HitId::SliderStrength)
        {
            s(9) as f32
        } else {
            s(7) as f32
        };
        canvas.circle(thumb_x, (track_rc.top + track_rc.bottom) as f32 * 0.5, thumb_r + 2.0, pal.accent, 0.28);
        canvas.circle(thumb_x, (track_rc.top + track_rc.bottom) as f32 * 0.5, thumb_r, (255, 255, 255), 1.0);
        fy += s(34);

        // Toggle rows: Focus, ScreenShare, Monitor
        let toggles = [
            (HitId::ToggleFocus, m.lbl_focus.clone(), m.speech_focus, true),
            (HitId::ToggleShare, m.lbl_share.clone(), m.screen_share_safe, true),
            (HitId::ToggleMonitor, m.lbl_monitor.clone(), m.monitoring, m.monitor_enabled),
        ];
        for (hid, label, on, enabled) in toggles {
            let row = RECT {
                left: ix,
                top: fy,
                right: ix + iw,
                bottom: fy + s(26),
            };
            let sw = RECT {
                left: row.right - sw_w,
                top: fy + s(2),
                right: row.right,
                bottom: fy + s(2) + sw_h,
            };
            canvas.toggle_switch(sw, on, enabled, &pal);
            if enabled {
                m.hits.push((hid, row));
            }
            texts.push(TextItem {
                rect: RECT {
                    left: row.left,
                    top: row.top,
                    right: sw.left - s(8),
                    bottom: row.bottom,
                },
                text: label,
                color: if enabled { pal.text } else { pal.muted },
                font_kind: 0,
                flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
            });
            fy += s(34);
        }

        y = card2.bottom + s(10);

        // Telemetry footer strip (shows contextual hover tooltip when hovering Focus/Share)
        let foot_rc = RECT {
            left: pad,
            top: y,
            right: pad + cw,
            bottom: y + s(34),
        };
        let hover_tip = match m.hovered {
            Some(HitId::ToggleFocus) => Some(m.tip_focus.as_str()),
            Some(HitId::ToggleShare) => Some(m.tip_share.as_str()),
            _ => None,
        };
        canvas.round_rect(
            foot_rc,
            s(8) as f32,
            pal.card,
            0.85,
            Some(if hover_tip.is_some() {
                pal.accent
            } else {
                pal.border_subtle
            }),
        );
        if let Some(tip) = hover_tip {
            texts.push(TextItem {
                rect: RECT {
                    left: foot_rc.left + s(10),
                    top: foot_rc.top,
                    right: foot_rc.right - s(10),
                    bottom: foot_rc.bottom,
                },
                text: tip.to_string(),
                color: pal.text,
                font_kind: 3,
                flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
            });
        } else {
            let right_w = if m.meter_suppressed && m.running && !m.muted && m.enabled {
                s(168)
            } else {
                s(78)
            };
            texts.push(TextItem {
                rect: RECT {
                    left: foot_rc.left + s(10),
                    top: foot_rc.top,
                    right: foot_rc.right - right_w - s(6),
                    bottom: foot_rc.bottom,
                },
                text: m.metrics_left.clone(),
                color: pal.muted,
                font_kind: 3,
                flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
            });
            if m.meter_suppressed && m.running && !m.muted && m.enabled {
                let chip = RECT {
                    left: foot_rc.right - right_w,
                    top: foot_rc.top + s(6),
                    right: foot_rc.right - s(8),
                    bottom: foot_rc.bottom - s(6),
                };
                canvas.round_rect(chip, s(6) as f32, pal.sky, 0.18, Some(pal.sky));
                texts.push(TextItem {
                    rect: chip,
                    text: format!("{} · {}", m.strong_suppression_text, m.metrics_right),
                    color: pal.sky,
                    font_kind: 3,
                    flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
                });
            } else {
                texts.push(TextItem {
                    rect: RECT {
                        left: foot_rc.right - right_w,
                        top: foot_rc.top,
                        right: foot_rc.right - s(10),
                        bottom: foot_rc.bottom,
                    },
                    text: m.metrics_right.clone(),
                    color: pal.muted,
                    font_kind: 3,
                    flags: (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
                });
            }
        }
    } else {
        // Tab 2: Advanced
        let card_top = y;
        let card_h = s(404);
        let card = RECT {
            left: pad,
            top: card_top,
            right: pad + cw,
            bottom: card_top + card_h,
        };
        canvas.round_rect(card, s(12) as f32, pal.card, 1.0, Some(pal.border_subtle));
        let mut ay = card_top + s(12);
        let sw_w = s(40);
        let sw_h = s(22);

        // Headphones selector
        texts.push(TextItem {
            rect: RECT { left: ix, top: ay, right: ix + iw, bottom: ay + s(14) },
            text: m.lbl_monitor_dev.clone(),
            color: pal.muted,
            font_kind: 3,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
        });
        ay += s(17);
        let hp_rc = RECT { left: ix, top: ay, right: ix + iw, bottom: ay + s(32) };
        let can_hp = !m.monitoring;
        canvas.round_rect(
            hp_rc,
            s(8) as f32,
            if can_hp && m.hovered == Some(HitId::PickHeadphones) {
                pal.card_hover
            } else {
                pal.bg
            },
            1.0,
            Some(pal.border),
        );
        if can_hp {
            m.hits.push((HitId::PickHeadphones, hp_rc));
        }
        texts.push(TextItem {
            rect: RECT { left: hp_rc.left + s(10), top: hp_rc.top, right: hp_rc.right - s(24), bottom: hp_rc.bottom },
            text: m.headphones_name.clone(),
            color: if can_hp { pal.text } else { pal.muted },
            font_kind: 0,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
        });
        texts.push(TextItem {
            rect: RECT { left: hp_rc.right - s(22), top: hp_rc.top, right: hp_rc.right - s(8), bottom: hp_rc.bottom },
            text: "▾".into(),
            color: pal.muted,
            font_kind: 0,
            flags: (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
        });
        ay += s(42);

        // AutoStart + Resume toggles
        for (hid, label, on) in [
            (HitId::ToggleAutoStart, m.lbl_autostart.clone(), m.autostart),
            (HitId::ToggleResume, m.lbl_resume.clone(), m.resume_audio),
        ] {
            let row = RECT { left: ix, top: ay, right: ix + iw, bottom: ay + s(26) };
            let sw = RECT { left: row.right - sw_w, top: ay + s(2), right: row.right, bottom: ay + s(2) + sw_h };
            canvas.toggle_switch(sw, on, true, &pal);
            m.hits.push((hid, row));
            texts.push(TextItem {
                rect: RECT { left: row.left, top: row.top, right: sw.left - s(8), bottom: row.bottom },
                text: label,
                color: pal.text,
                font_kind: 0,
                flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
            });
            ay += s(34);
        }

        // Helper for 3-option segmented pills
        let mut draw_seg = |ay_ref: &mut i32, title: &str, opts: [(HitId, &str, bool); 3], enabled: bool| {
            texts.push(TextItem {
                rect: RECT { left: ix, top: *ay_ref, right: ix + iw, bottom: *ay_ref + s(14) },
                text: title.to_string(),
                color: pal.muted,
                font_kind: 3,
                flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
            });
            *ay_ref += s(18);
            let bar = RECT { left: ix, top: *ay_ref, right: ix + iw, bottom: *ay_ref + s(30) };
            canvas.round_rect(bar, s(8) as f32, pal.bg, 1.0, Some(pal.border_subtle));
            let seg_w = (iw - s(6)) / 3;
            for (idx, (hid, label, active)) in opts.iter().enumerate() {
                let rc = RECT {
                    left: bar.left + s(3) + seg_w * idx as i32,
                    top: bar.top + s(3),
                    right: if idx == 2 {
                        bar.right - s(3)
                    } else {
                        bar.left + s(3) + seg_w * (idx as i32 + 1)
                    },
                    bottom: bar.bottom - s(3),
                };
                if *active {
                    canvas.round_rect(rc, s(6) as f32, pal.accent, if enabled { 1.0 } else { 0.5 }, None);
                } else if enabled && m.hovered == Some(*hid) {
                    canvas.round_rect(rc, s(6) as f32, pal.card_hover, 1.0, None);
                }
                if enabled {
                    m.hits.push((*hid, rc));
                }
                texts.push(TextItem {
                    rect: rc,
                    text: (*label).to_string(),
                    color: if *active {
                        pal.accent_text
                    } else if enabled {
                        pal.muted
                    } else {
                        pal.slate
                    },
                    font_kind: 1,
                    flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
                });
            }
            *ay_ref += s(40);
        };

        let t_lbl = m.lbl_theme.clone();
        let t_cur = m.theme_setting.clone();
        draw_seg(
            &mut ay,
            &t_lbl,
            [
                (HitId::ThemeAuto, "Auto", t_cur == "auto"),
                (HitId::ThemeDark, "Escuro", t_cur == "dark"),
                (HitId::ThemeLight, "Claro", t_cur == "light"),
            ],
            true,
        );

        let l_lbl = m.lbl_lang.clone();
        let l_cur = m.lang_setting.clone();
        draw_seg(
            &mut ay,
            &l_lbl,
            [
                (HitId::LangAuto, "Auto", l_cur == "auto"),
                (HitId::LangPt, "PT-BR", l_cur == "pt"),
                (HitId::LangEn, "EN", l_cur == "en"),
            ],
            true,
        );

        let b_lbl = m.lbl_buffer.clone();
        let b_cur = m.buffer_ms;
        draw_seg(
            &mut ay,
            &b_lbl,
            [
                (HitId::Buf10, "10 ms", b_cur == 10),
                (HitId::Buf20, "20 ms", b_cur == 20),
                (HitId::Buf40, "40 ms", b_cur == 40),
            ],
            !m.running && !m.reconnecting,
        );

        // Hotkey editable pill row
        texts.push(TextItem {
            rect: RECT { left: ix, top: ay, right: ix + iw - s(136), bottom: ay + s(26) },
            text: m.lbl_hotkey.clone(),
            color: pal.muted,
            font_kind: 3,
            flags: (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
        });
        let hk_rc = RECT { left: ix + iw - s(134), top: ay, right: ix + iw, bottom: ay + s(26) };
        m.hits.push((HitId::EditHotkey, hk_rc));
        let hk_bg = if m.recording_hotkey {
            pal.accent
        } else if m.hovered == Some(HitId::EditHotkey) {
            pal.card_hover
        } else {
            pal.bg
        };
        canvas.round_rect(
            hk_rc,
            s(6) as f32,
            hk_bg,
            if m.recording_hotkey { 0.25 } else { 1.0 },
            Some(if m.recording_hotkey {
                pal.accent_bright
            } else {
                pal.border
            }),
        );
        texts.push(TextItem {
            rect: hk_rc,
            text: if m.recording_hotkey {
                "Ctrl/Alt/Shift + ...".into()
            } else {
                m.hotkey_text.clone()
            },
            color: if m.recording_hotkey {
                pal.accent_bright
            } else {
                pal.text
            },
            font_kind: 1,
            flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
        });
        ay += s(34);

        // Refresh + Sharing Help buttons
        let gap = s(8);
        let half = (iw - gap) / 2;
        let ref_rc = RECT { left: ix, top: ay, right: ix + half, bottom: ay + s(32) };
        let help_rc = RECT { left: ix + half + gap, top: ay, right: ix + iw, bottom: ay + s(32) };
        m.hits.push((HitId::Refresh, ref_rc));
        m.hits.push((HitId::SharingHelp, help_rc));
        for (hid, rc, txt) in [
            (HitId::Refresh, ref_rc, m.lbl_refresh.clone()),
            (HitId::SharingHelp, help_rc, m.lbl_help.clone()),
        ] {
            let bg = if m.hovered == Some(hid) {
                pal.card_hover
            } else {
                pal.bg
            };
            canvas.round_rect(rc, s(8) as f32, bg, 1.0, Some(pal.border));
            texts.push(TextItem {
                rect: rc,
                text: txt,
                color: pal.text,
                font_kind: 3,
                flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
            });
        }

        y = card.bottom + s(10);
        let footer_txt = if m.recording_hotkey || m.hovered == Some(HitId::EditHotkey) {
            m.tip_hotkey.clone()
        } else {
            m.lbl_local.clone()
        };
        texts.push(TextItem {
            rect: RECT { left: pad, top: y, right: pad + cw, bottom: y + s(20) },
            text: footer_txt,
            color: if m.recording_hotkey {
                pal.accent_bright
            } else {
                pal.muted
            },
            font_kind: 3,
            flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS).0,
        });
    }

    // Draw all texts cleanly with ClearType GDI fonts
    let f_reg = create_ui_font("Segoe UI", -s(13), 400);
    let f_bold = create_ui_font("Segoe UI Semibold", -s(13), 600);
    let f_title = create_ui_font("Segoe UI Semibold", -s(23), 700);
    let f_small = create_ui_font("Segoe UI", -s(11), 600);

    unsafe {
        SetBkMode(hdc, TRANSPARENT);
        for item in &texts {
            let f = match item.font_kind {
                1 => f_bold,
                2 => f_title,
                3 => f_small,
                _ => f_reg,
            };
            let old = SelectObject(hdc, f.into());
            SetTextColor(hdc, c_ref(item.color));
            let mut wide: Vec<u16> = item.text.encode_utf16().collect();
            let mut rc = item.rect;
            DrawTextW(
                hdc,
                &mut wide,
                &mut rc,
                windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(item.flags),
            );
            SelectObject(hdc, old);
        }
        let _ = DeleteObject(f_reg.into());
        let _ = DeleteObject(f_bold.into());
        let _ = DeleteObject(f_title.into());
        let _ = DeleteObject(f_small.into());
    }
}

pub struct PanelWindow {
    pub hwnd: HWND,
    dpi: i32,
    pub tab: Tab,
    pub dragging_slider: bool,
    pub recording_hotkey: bool,
    pub inputs: Vec<AudioDevice>,
    pub outputs: Vec<AudioDevice>,
    pub headphones: Vec<AudioDevice>,
    meter_level: f32,
}

impl PanelWindow {
    pub fn create(hwnd: HWND, settings: &Settings, text: &Strings) -> Self {
        let dpi = unsafe { GetDpiForWindow(hwnd) as i32 }.max(96);
        let mut panel = Self {
            hwnd,
            dpi,
            tab: Tab::Studio,
            dragging_slider: false,
            recording_hotkey: false,
            inputs: Vec::new(),
            outputs: Vec::new(),
            headphones: Vec::new(),
            meter_level: 0.0,
        };
        panel.apply_theme(&settings.theme);
        panel.resize_to_dpi();
        panel.sync_from_settings(settings, text);
        panel
    }

    fn resize_to_dpi(&self) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: sc(420, self.dpi),
            bottom: sc(612, self.dpi),
        };
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        unsafe {
            let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), self.dpi as u32);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                rc.right - rc.left,
                rc.bottom - rc.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
            );
        }
    }

    pub fn apply_theme(&mut self, theme_setting: &str) {
        let pal = Palette::resolve(theme_setting);
        RENDER.with(|cell| {
            let mut m = cell.borrow_mut();
            m.palette = pal;
            m.dpi = self.dpi;
            m.theme_setting = theme_setting.to_string();
        });
        unsafe {
            let dark_val: i32 = if pal.dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn sync_from_settings(&self, settings: &Settings, text: &Strings) {
        let level_key = match settings.strength {
            0 => "off",
            1..=30 => "low",
            31..=60 => "medium",
            61..=85 => "high",
            _ => "ultra",
        };
        let in_name = settings
            .input_id
            .as_deref()
            .and_then(|id| self.inputs.iter().find(|d| d.id == id))
            .map(|d| d.name.as_str())
            .unwrap_or_else(|| text.get("deviceMissing"));
        let out_name = settings
            .output_id
            .as_deref()
            .and_then(|id| self.outputs.iter().find(|d| d.id == id))
            .map(|d| d.name.as_str())
            .unwrap_or_else(|| text.get("deviceMissing"));
        let hp_name = settings
            .monitor_id
            .as_deref()
            .and_then(|id| self.headphones.iter().find(|d| d.id == id))
            .map(|d| d.name.as_str())
            .unwrap_or_else(|| text.get("deviceMissing"));
        let dest = if out_name.to_ascii_lowercase().starts_with("cable input") {
            "CABLE Output"
        } else {
            text.get("routeOtherEnd")
        };

        RENDER.with(|cell| {
            let mut m = cell.borrow_mut();
            m.tab = self.tab;
            m.tagline = text.get("tagline").to_string();
            m.studio_tab = if settings.language == "en" {
                "Studio".into()
            } else {
                "Estúdio".into()
            };
            m.advanced_tab = if settings.language == "en" {
                "Advanced".into()
            } else {
                "Avançado".into()
            };
            m.lbl_input = text.get("input").to_string();
            m.lbl_output = text.get("output").to_string();
            m.input_name = in_name.to_string();
            m.output_name = out_name.to_string();
            m.route_text = format!("{} -> {dest}", text.get("routeDestination"));
            m.enabled = settings.enabled;
            m.strength = settings.strength;
            m.strength_badge = format!("{}% · {}", settings.strength, text.get(level_key));
            m.lbl_suppression = text.get("suppression").to_string();
            m.lbl_strength = text.get("strength").to_string();
            m.lbl_focus = text.get("focus").to_string();
            m.speech_focus = settings.speech_focus;
            m.lbl_share = text.get("share").to_string();
            m.screen_share_safe = settings.screen_share_safe;
            m.lbl_monitor = text.get("monitor").to_string();
            m.lbl_monitor_dev = text.get("monitorDevice").to_string();
            m.headphones_name = hp_name.to_string();
            m.lbl_autostart = text.get("autostart").to_string();
            m.autostart = Settings::auto_start();
            m.lbl_resume = text.get("resume").to_string();
            m.resume_audio = settings.resume_audio;
            m.lbl_theme = text.get("theme").to_string();
            m.theme_setting = settings.theme.clone();
            m.lbl_lang = text.get("language").to_string();
            m.lang_setting = settings.language.clone();
            m.lbl_buffer = text.get("buffer").to_string();
            m.buffer_ms = settings.buffer_ms;
            m.lbl_hotkey = text.get("hotkey").to_string();
            m.hotkey_text = key_name(settings.hotkey);
            m.recording_hotkey = self.recording_hotkey;
            m.tip_focus = text.get("focusTip").to_string();
            m.tip_share = text.get("shareTip").to_string();
            m.tip_hotkey = text.get("hotkeyHint").to_string();
            m.strong_suppression_text = text.get("strongSuppression").to_string();
            m.lbl_refresh = text.get("refresh").to_string();
            m.lbl_help = text.get("sharingHelp").to_string();
            m.lbl_local = format!("{} · v{}", text.get("local"), env!("CARGO_PKG_VERSION"));
        });
        self.invalidate();
    }

    pub fn set_devices(
        &mut self,
        inputs: Vec<AudioDevice>,
        mut outputs: Vec<AudioDevice>,
        settings: &mut Settings,
        text: &Strings,
        automatic: bool,
    ) {
        outputs.sort_by(|a, b| {
            b.is_virtual.cmp(&a.is_virtual).then_with(|| {
                b.name
                    .to_ascii_lowercase()
                    .starts_with("cable input")
                    .cmp(&a.name.to_ascii_lowercase().starts_with("cable input"))
            })
        });
        let headphones: Vec<AudioDevice> = outputs
            .iter()
            .filter(|d| !d.is_virtual)
            .cloned()
            .collect();

        if settings.input_id.is_none() && !automatic {
            settings.input_id = inputs.first().map(|d| d.id.clone());
        }
        if settings.output_id.is_none() && !automatic {
            settings.output_id = outputs.iter().find(|d| d.is_virtual).map(|d| d.id.clone());
        }
        if settings.monitor_id.is_none() && !automatic {
            settings.monitor_id = headphones.first().map(|d| d.id.clone());
        }

        self.inputs = inputs;
        self.outputs = outputs;
        self.headphones = headphones;
        self.sync_from_settings(settings, text);
    }

    pub fn update_state(
        &mut self,
        engine: &AudioEngine,
        settings: &Settings,
        text: &Strings,
        cpu: f64,
        error: Option<&str>,
        reconnecting: bool,
    ) {
        let suppressed = engine.reduction_db() >= 10.0;
        let kind = if reconnecting {
            StatusKind::Reconnecting
        } else if error.is_some() {
            StatusKind::Error
        } else if !engine.running() {
            StatusKind::Ready
        } else if engine.muted() {
            StatusKind::Muted
        } else if !settings.enabled {
            StatusKind::Bypass
        } else if suppressed {
            StatusKind::Strong
        } else {
            StatusKind::Live
        };

        let pt_br = settings.language == "pt"
            || (settings.language == "auto" && text.get("open") == "Abrir painel");
        let status_txt = if reconnecting {
            if pt_br { "Reconectando..." } else { "Reconnecting..." }
        } else if error.is_some() {
            if pt_br { "Áudio parado" } else { "Audio stopped" }
        } else if !engine.running() {
            if pt_br { "Pronto" } else { "Ready" }
        } else if engine.muted() {
            if pt_br { "Silenciado" } else { "Muted" }
        } else if settings.enabled {
            if pt_br { "Ao vivo · ativo" } else { "Live · active" }
        } else if pt_br {
            "Ao vivo · bypass"
        } else {
            "Live · bypass"
        };
        let mute_short = if engine.muted() {
            if pt_br { "Reativar" } else { "Unmute" }
        } else if pt_br {
            "Silenciar"
        } else {
            "Mute"
        };

        let start_key = if reconnecting {
            "reconnectCancel"
        } else if engine.running() {
            "stop"
        } else {
            "start"
        };

        self.meter_level = if engine.running() {
            self.meter_level + (engine.level() - self.meter_level) * 0.35
        } else {
            0.0
        };

        let (m_left, m_right) = if engine.running() {
            (
                format!(
                    "~{:.0} ms  ·  CPU {:.1}%  ·  DSP {:.2} ms",
                    engine.estimated_latency_ms(),
                    cpu,
                    engine.dsp_ms()
                ),
                format!("-{:.0} dB", engine.reduction_db()),
            )
        } else if reconnecting {
            (text.get("reconnectDetail").to_string(), String::new())
        } else {
            (
                error.unwrap_or_else(|| text.get("privacy")).to_string(),
                "48 kHz".into(),
            )
        };

        let can_mon = engine.running()
            && !settings.screen_share_safe
            && settings.monitor_id.is_some();

        RENDER.with(|cell| {
            let mut m = cell.borrow_mut();
            m.status_kind = kind;
            m.status_text = status_txt.to_string();
            m.start_text = text.get(start_key).to_string();
            m.mute_text = mute_short.to_string();
            m.running = engine.running();
            m.muted = engine.muted();
            m.reconnecting = reconnecting;
            m.monitoring = engine.monitoring();
            m.monitor_enabled = can_mon;
            m.meter_level = self.meter_level;
            m.meter_suppressed = suppressed;
            m.reduction_db = engine.reduction_db();
            m.metrics_left = m_left;
            m.metrics_right = m_right;
        });
        self.invalidate();
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitId> {
        RENDER.with(|cell| {
            let m = cell.borrow();
            m.hits
                .iter()
                .rev()
                .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                .map(|(id, _)| *id)
        })
    }

    pub fn slider_value_at(&self, x: i32) -> Option<i32> {
        RENDER.with(|cell| {
            let m = cell.borrow();
            let w = m.slider_track.right - m.slider_track.left;
            if w <= 0 {
                return None;
            }
            let pct = ((x - m.slider_track.left) as f32 / w as f32).clamp(0.0, 1.0);
            Some((pct * 100.0).round() as i32)
        })
    }

    pub fn set_hover(&self, hit: Option<HitId>) {
        let changed = RENDER.with(|cell| {
            let mut m = cell.borrow_mut();
            if m.hovered != hit {
                m.hovered = hit;
                true
            } else {
                false
            }
        });
        if changed {
            self.invalidate();
        }
    }

    pub fn set_pressed(&self, hit: Option<HitId>) {
        let changed = RENDER.with(|cell| {
            let mut m = cell.borrow_mut();
            if m.pressed != hit {
                m.pressed = hit;
                true
            } else {
                false
            }
        });
        if changed {
            self.invalidate();
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn show_near(&self, anchor: Option<RECT>) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            if !IsWindowVisible(self.hwnd).as_bool() {
                let mut wr = RECT::default();
                let _ = GetWindowRect(self.hwnd, &mut wr);
                let w = (wr.right - wr.left).max(sc(420, self.dpi));
                let h = (wr.bottom - wr.top).max(sc(625, self.dpi));

                let pt = match anchor {
                    Some(r) => POINT {
                        x: r.right,
                        y: r.top,
                    },
                    None => {
                        let mut p = POINT::default();
                        let _ = GetCursorPos(&mut p);
                        p
                    }
                };
                let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let work = if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    mi.rcWork
                } else {
                    RECT {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1040,
                    }
                };

                let x = (pt.x - w).clamp(work.left + 8, (work.right - w - 8).max(work.left + 8));
                let y =
                    (pt.y - h - 8).clamp(work.top + 8, (work.bottom - h - 8).max(work.top + 8));
                let _ = SetWindowPos(self.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.invalidate();
    }

    pub fn is_visible_and_not_minimized(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
    }
}

fn is_system_dark_mode() -> bool {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = to_wide("AppsUseLightTheme");
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if status.is_err() {
        return true;
    }
    let mut val = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok.is_ok() && val == 0
}

fn create_ui_font(face: &str, height: i32, weight: i32) -> HFONT {
    let w = to_wide(face);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            FONT_CHARSET(0),
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(5),
            0,
            PCWSTR(w.as_ptr()),
        )
    }
}
