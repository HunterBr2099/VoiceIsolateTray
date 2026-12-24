use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::core::PCWSTR;

/// Default hotkey matching C# `(int)(Keys.Control | Keys.Alt | Keys.N)`:
/// Control = 0x20000, Alt = 0x40000, 'N' = 0x4E -> 0x6004E (393294).
pub const DEFAULT_HOTKEY: i32 = 0x0002_0000 | 0x0004_0000 | 0x004E;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct Settings {
    #[serde(default)]
    pub input_id: Option<String>,
    #[serde(default)]
    pub output_id: Option<String>,
    #[serde(default)]
    pub monitor_id: Option<String>,
    #[serde(default = "default_strength")]
    pub strength: i32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub speech_focus: bool,
    #[serde(default = "default_true")]
    pub screen_share_safe: bool,
    #[serde(default)]
    pub resume_audio: bool,
    #[serde(default = "default_buffer_ms")]
    pub buffer_ms: i32,
    #[serde(default = "default_auto")]
    pub theme: String,
    #[serde(default = "default_auto")]
    pub language: String,
    #[serde(default = "default_hotkey")]
    pub hotkey: i32,
}

fn default_strength() -> i32 {
    80
}
fn default_true() -> bool {
    true
}
fn default_buffer_ms() -> i32 {
    10
}
fn default_auto() -> String {
    "auto".to_string()
}
fn default_hotkey() -> i32 {
    DEFAULT_HOTKEY
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input_id: None,
            output_id: None,
            monitor_id: None,
            strength: default_strength(),
            enabled: true,
            speech_focus: false,
            screen_share_safe: true,
            resume_audio: false,
            buffer_ms: default_buffer_ms(),
            theme: default_auto(),
            language: default_auto(),
            hotkey: default_hotkey(),
        }
    }
}

impl Settings {
    pub fn directory_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("VoiceIsolateTray")
    }

    pub fn file_path() -> PathBuf {
        Self::directory_path().join("settings.json")
    }

    pub fn sanitize(&mut self) {
        self.strength = self.strength.clamp(0, 100);
        if !matches!(self.buffer_ms, 10 | 20 | 40) {
            self.buffer_ms = 10;
        }
        if !matches!(self.theme.as_str(), "auto" | "light" | "dark") {
            self.theme = "auto".to_string();
        }
        if !matches!(self.language.as_str(), "auto" | "pt" | "en") {
            self.language = "auto".to_string();
        }
    }

    pub fn load() -> Self {
        Self::load_from(&Self::file_path())
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Settings>(&raw) {
                Ok(mut s) => {
                    s.sanitize();
                    s
                }
                Err(err) => {
                    log_write(&format!("Settings could not be read; defaults loaded: {err}"));
                    Self::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                log_write(&format!("Settings could not be read; defaults loaded: {err}"));
                Self::default()
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::file_path())
    }

    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, payload)?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn auto_start() -> bool {
        let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = to_wide("VoiceIsolateTray");
        let mut hkey = HKEY::default();
        // SAFETY: Valid null-terminated UTF-16 pointers; hkey closed before returning.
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
            return false;
        }
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let query = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut reg_type),
                None,
                Some(&mut size),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        query.is_ok() && reg_type == REG_SZ
    }

    pub fn set_auto_start(enabled: bool) -> Result<(), String> {
        let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = to_wide("VoiceIsolateTray");
        let mut hkey = HKEY::default();
        // SAFETY: Valid null-terminated UTF-16 pointers; hkey closed before returning.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if status.is_err() {
            return Err(format!("Failed to open HKCU Run key: {:?}", status));
        }
        let result = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve executable path: {e}"))?;
            let value = format!("\"{}\" --tray", exe.display());
            let wide = to_wide(&value);
            let bytes = unsafe {
                std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
            };
            unsafe { RegSetValueExW(hkey, PCWSTR(name.as_ptr()), Some(0), REG_SZ, Some(bytes)) }
                .ok()
                .map_err(|e| format!("Failed to write AutoStart value: {e}"))
        } else {
            let del = unsafe { RegDeleteValueW(hkey, PCWSTR(name.as_ptr())) };
            // ERROR_FILE_NOT_FOUND (2) is fine when already removed.
            if del.is_ok() || del.0 == 2 {
                Ok(())
            } else {
                Err(format!("Failed to delete AutoStart value: {:?}", del))
            }
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        result
    }
}

pub fn log_write(message: &str) {
    let dir = Settings::directory_path();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("app.log");
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > 256_000
    {
        let backup = dir.join("app.log.1");
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(&path, &backup);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{ts}] {message}");
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_clamp() {
        let dir = std::env::temp_dir().join(format!("vit_test_{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = Settings {
            input_id: Some("mic-1".into()),
            output_id: Some("cable-1".into()),
            strength: 150,
            buffer_ms: 99,
            theme: "invalid".into(),
            language: "fr".into(),
            ..Settings::default()
        };
        s.save_to(&path).expect("save settings");
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.input_id.as_deref(), Some("mic-1"));
        assert_eq!(loaded.output_id.as_deref(), Some("cable-1"));
        assert_eq!(loaded.strength, 100);
        assert_eq!(loaded.buffer_ms, 10);
        assert_eq!(loaded.theme, "auto");
        assert_eq!(loaded.language, "auto");
        let _ = fs::remove_dir_all(&dir);
    }
}
