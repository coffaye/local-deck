use crate::dpapi;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub deep_seek_api_key_protected: String,
    #[serde(skip)]
    pub deep_seek_api_key: String,

    pub claude_query_url: String,
    pub claude_api_key_protected: String,
    #[serde(skip)]
    pub claude_api_key: String,

    pub mini_max_query_url: String,
    pub mini_max_api_key_protected: String,
    #[serde(skip)]
    pub mini_max_api_key: String,

    #[serde(skip)]
    pub api_key_came_from_environment: bool,

    pub codex_path: String,
    pub agy_path: String,
    pub network_adapter_id: String,
    pub sample_seconds: i32,
    pub quota_refresh_minutes: i32,
    /// 0 = 性能优先, 1 = 额度优先
    pub ui_theme: i32,
    /// 0 = 赛博朋克, 1 = 极简浅色, 2 = 琥珀终端
    pub ui_palette: i32,
    pub window_opacity: f64,
    pub always_on_top: bool,
    pub start_with_windows: bool,
    pub hide_title_bar_on_deactivation: bool,
    pub window_snap_enabled: bool,

    pub show_codex: bool,
    pub show_antigravity: bool,
    pub show_claude: bool,
    pub show_deepseek: bool,
    pub show_minimax: bool,

    #[serde(skip)]
    pub load_failed: bool,
}

pub const QUOTA_BIT_CODEX: u8 = 1 << 0;
pub const QUOTA_BIT_ANTIGRAVITY: u8 = 1 << 1;
pub const QUOTA_BIT_CLAUDE: u8 = 1 << 2;
pub const QUOTA_BIT_DEEPSEEK: u8 = 1 << 3;
pub const QUOTA_BIT_MINIMAX: u8 = 1 << 4;
pub const QUOTA_MASK_ALL: u8 =
    QUOTA_BIT_CODEX | QUOTA_BIT_ANTIGRAVITY | QUOTA_BIT_CLAUDE | QUOTA_BIT_DEEPSEEK | QUOTA_BIT_MINIMAX;

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            deep_seek_api_key_protected: String::new(),
            deep_seek_api_key: String::new(),
            claude_query_url: String::new(),
            claude_api_key_protected: String::new(),
            claude_api_key: String::new(),
            mini_max_query_url: String::new(),
            mini_max_api_key_protected: String::new(),
            mini_max_api_key: String::new(),
            api_key_came_from_environment: false,
            codex_path: String::new(),
            agy_path: String::new(),
            network_adapter_id: String::new(),
            sample_seconds: 2,
            quota_refresh_minutes: 5,
            ui_theme: 0,
            ui_palette: 0,
            window_opacity: 1.0,
            always_on_top: false,
            start_with_windows: false,
            hide_title_bar_on_deactivation: false,
            window_snap_enabled: true,
            show_codex: true,
            show_antigravity: true,
            show_claude: true,
            show_deepseek: true,
            show_minimax: true,
            load_failed: false,
        }
    }
}

impl AppSettings {
    pub fn deepseek_configured(&self) -> bool {
        !self.deep_seek_api_key.trim().is_empty()
    }

    pub fn minimax_configured(&self) -> bool {
        !self.mini_max_api_key.trim().is_empty()
    }

    /// 5-bit visibility mask; guaranteed non-zero (1..=5 enabled).
    pub fn quota_mask(&self) -> u8 {
        let mut m = 0u8;
        if self.show_codex { m |= QUOTA_BIT_CODEX; }
        if self.show_antigravity { m |= QUOTA_BIT_ANTIGRAVITY; }
        if self.show_claude { m |= QUOTA_BIT_CLAUDE; }
        if self.show_deepseek { m |= QUOTA_BIT_DEEPSEEK; }
        if self.show_minimax { m |= QUOTA_BIT_MINIMAX; }
        if m == 0 { QUOTA_MASK_ALL } else { m }
    }

    pub fn ensure_at_least_one_quota(&mut self) {
        if !self.show_codex
            && !self.show_antigravity
            && !self.show_claude
            && !self.show_deepseek
            && !self.show_minimax
        {
            self.show_codex = true;
        }
    }
}

pub struct AppPaths;

impl AppPaths {
    pub fn executable_path() -> PathBuf {
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("LocalDeck.exe"))
    }

    pub fn executable_dir() -> PathBuf {
        Self::executable_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn data_directory() -> PathBuf {
        if let Ok(custom) = std::env::var("LOCALDECK_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if is_writable(&p) {
                    return p;
                }
            }
        }

        let roaming = std::env::var("APPDATA")
            .map(|a| PathBuf::from(a).join("LocalDeck"))
            .unwrap_or_else(|_| PathBuf::from("LocalDeck-data"));
        let portable = Self::executable_dir().join("LocalDeck-data");

        // Existing portable data is authoritative so DPAPI keys never disappear.
        if portable.join("settings.json").exists() && is_writable(&portable) {
            return portable;
        }
        if is_writable(&roaming) {
            return roaming;
        }
        if is_writable(&portable) {
            return portable;
        }
        let temp = std::env::temp_dir().join("LocalDeck");
        if is_writable(&temp) {
            return temp;
        }
        roaming
    }

    pub fn settings_file() -> PathBuf {
        Self::data_directory().join("settings.json")
    }

    pub fn selftest_file() -> PathBuf {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("LocalDeck-selftest.txt")
    }

    pub fn codex_home() -> PathBuf {
        if let Ok(custom) = std::env::var("CODEX_HOME") {
            if !custom.trim().is_empty() {
                return PathBuf::from(custom.trim());
            }
        }
        user_profile().join(".codex")
    }
}

pub fn user_profile() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn is_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    if fs::write(&probe, b"localdeck").is_err() {
        return false;
    }
    let _ = fs::remove_file(&probe);
    true
}

pub fn load_settings() -> AppSettings {
    let path = AppPaths::settings_file();
    let mut settings = if !path.exists() {
        AppSettings::default()
    } else {
        match fs::read_to_string(&path)
            .ok()
            .and_then(|txt| serde_json::from_str::<AppSettings>(&txt).ok())
        {
            Some(s) => s,
            None => AppSettings {
                load_failed: true,
                ..Default::default()
            },
        }
    };

    if !settings.deep_seek_api_key_protected.trim().is_empty() {
        settings.deep_seek_api_key = dpapi::unprotect(&settings.deep_seek_api_key_protected)
            .unwrap_or_default();
    }
    if !settings.claude_api_key_protected.trim().is_empty() {
        settings.claude_api_key = dpapi::unprotect(&settings.claude_api_key_protected)
            .unwrap_or_default();
    }
    if !settings.mini_max_api_key_protected.trim().is_empty() {
        settings.mini_max_api_key = dpapi::unprotect(&settings.mini_max_api_key_protected)
            .unwrap_or_default();
    }

    if settings.deep_seek_api_key.trim().is_empty() {
        if let Ok(env_key) = std::env::var("DEEPSEEK_API_KEY") {
            if !env_key.trim().is_empty() {
                settings.deep_seek_api_key = env_key.trim().to_string();
                settings.api_key_came_from_environment = true;
            }
        }
    }

    settings.sample_seconds = settings.sample_seconds.clamp(1, 60);
    settings.quota_refresh_minutes = settings.quota_refresh_minutes.clamp(1, 60);
    settings.ui_theme = settings.ui_theme.clamp(0, 1);
    settings.ui_palette = settings.ui_palette.clamp(0, 2);
    settings.window_opacity = settings.window_opacity.clamp(0.35, 1.0);
    settings.ensure_at_least_one_quota();
    settings
}

pub fn save_settings(
    settings: &mut AppSettings,
    replacement_deepseek: Option<&str>,
    replacement_claude: Option<&str>,
    replacement_minimax: Option<&str>,
) -> Result<(), String> {
    let dir = AppPaths::data_directory();
    fs::create_dir_all(&dir).map_err(|e| format!("create dir failed: {e}"))?;

    if let Some(key) = replacement_deepseek {
        if key.trim().is_empty() {
            settings.deep_seek_api_key.clear();
            settings.deep_seek_api_key_protected.clear();
            settings.api_key_came_from_environment = false;
        } else {
            settings.deep_seek_api_key = key.trim().to_string();
            settings.deep_seek_api_key_protected = dpapi::protect(&settings.deep_seek_api_key)?;
            settings.api_key_came_from_environment = false;
        }
    }

    if let Some(key) = replacement_claude {
        if key.trim().is_empty() {
            settings.claude_api_key.clear();
            settings.claude_api_key_protected.clear();
        } else {
            settings.claude_api_key = key.trim().to_string();
            settings.claude_api_key_protected = dpapi::protect(&settings.claude_api_key)?;
        }
    }

    if let Some(key) = replacement_minimax {
        if key.trim().is_empty() {
            settings.mini_max_api_key.clear();
            settings.mini_max_api_key_protected.clear();
        } else {
            settings.mini_max_api_key = key.trim().to_string();
            settings.mini_max_api_key_protected = dpapi::protect(&settings.mini_max_api_key)?;
        }
    }

    let json = serde_json::to_string_pretty(settings).map_err(|e| format!("json: {e}"))?;
    let temp = dir.join(format!(
        "settings.{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::write(&temp, json).map_err(|e| format!("write temp: {e}"))?;
    let dest = AppPaths::settings_file();
    if let Err(e) = fs::rename(&temp, &dest) {
        let _ = fs::remove_file(&dest);
        if let Err(e2) = fs::rename(&temp, &dest) {
            let _ = fs::remove_file(&temp);
            return Err(format!("rename settings: {e} / {e2}"));
        }
    }
    Ok(())
}

pub fn apply_startup_registration(enabled: bool) {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let val_name: Vec<u16> = "LocalDeck\0".encode_utf16().collect();
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }
        if enabled {
            let cmd = format!("\"{}\"", AppPaths::executable_path().display());
            let cmd_w: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(cmd_w.as_ptr() as *const u8, cmd_w.len() * 2);
            let _ = RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
}
