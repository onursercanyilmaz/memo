use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use windows::core::{PCWSTR, PWSTR};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_WRITE,
    REG_SZ,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiLanguage {
    #[default]
    English,
    Turkish,
    German,
    French,
    Arabic,
}

impl UiLanguage {
    pub fn next(self) -> Self {
        match self {
            UiLanguage::English => UiLanguage::Turkish,
            UiLanguage::Turkish => UiLanguage::German,
            UiLanguage::German => UiLanguage::French,
            UiLanguage::French => UiLanguage::Arabic,
            UiLanguage::Arabic => UiLanguage::English,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UiLanguage::English => "EN · English",
            UiLanguage::Turkish => "TR · Türkçe",
            UiLanguage::German => "DE · Deutsch",
            UiLanguage::French => "FR · Français",
            UiLanguage::Arabic => "AR · العربية",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    Nord,
    Dracula,
    Emerald,
    Amber,
}

impl ThemeMode {
    #[allow(dead_code)]
    pub const ALL: [ThemeMode; 6] = [
        ThemeMode::Dark,
        ThemeMode::Light,
        ThemeMode::Nord,
        ThemeMode::Dracula,
        ThemeMode::Emerald,
        ThemeMode::Amber,
    ];

    pub fn is_dark(self) -> bool {
        self != ThemeMode::Light
    }

    #[allow(dead_code)]
    pub fn next(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Nord,
            ThemeMode::Nord => ThemeMode::Dracula,
            ThemeMode::Dracula => ThemeMode::Emerald,
            ThemeMode::Emerald => ThemeMode::Amber,
            ThemeMode::Amber => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }

    #[allow(dead_code)]
    pub fn label(self, is_tr: bool) -> &'static str {
        match (self, is_tr) {
            (ThemeMode::Dark, false) => "🌌 Midnight",
            (ThemeMode::Dark, true) => "🌌 Gece Mavisi",
            (ThemeMode::Light, false) => "☀ Daylight",
            (ThemeMode::Light, true) => "☀ Gün Işığı",
            (ThemeMode::Nord, _) => "❄ Nord",
            (ThemeMode::Dracula, _) => "🧛 Dracula",
            (ThemeMode::Emerald, false) => "🌲 Emerald",
            (ThemeMode::Emerald, true) => "🌲 Zümrüt",
            (ThemeMode::Amber, false) => "🔥 Amber",
            (ThemeMode::Amber, true) => "🔥 Kehribar",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowPositionMode {
    Center,
    NearCursor,
    RememberLast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuickPasteModifier {
    Alt,
    Ctrl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    pub vk: u32,
}

impl HotkeyBinding {
    pub fn new(ctrl: bool, shift: bool, alt: bool, win: bool, vk: u32) -> Self {
        Self {
            ctrl,
            shift,
            alt,
            win,
            vk,
        }
    }

    #[cfg(target_os = "windows")]
    pub fn win32_modifiers(&self) -> u32 {
        let mut m = MOD_NOREPEAT.0;
        if self.ctrl {
            m |= MOD_CONTROL.0;
        }
        if self.shift {
            m |= MOD_SHIFT.0;
        }
        if self.alt {
            m |= MOD_ALT.0;
        }
        if self.win {
            m |= MOD_WIN.0;
        }
        m
    }

    #[allow(dead_code)]
    pub fn matches(&self, ctrl: bool, shift: bool, alt: bool, vk: u32) -> bool {
        self.ctrl == ctrl && self.shift == shift && self.alt == alt && self.vk == vk
    }

    pub fn format_display(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.alt {
            #[cfg(target_os = "macos")]
            parts.push("Option".to_string());
            #[cfg(not(target_os = "macos"))]
            parts.push("Alt".to_string());
        }
        if self.win {
            #[cfg(target_os = "macos")]
            parts.push("Cmd".to_string());
            #[cfg(not(target_os = "macos"))]
            parts.push("Win".to_string());
        }
        parts.push(vk_to_name(self.vk));
        parts.join(" + ")
    }
}

pub fn vk_to_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x30..=0x39 => format!("{}", (vk as u8) as char),
        0x41..=0x5A => format!("{}", (vk as u8) as char),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        0xC0 => "`".into(),
        0xBD => "-".into(),
        0xBB => "=".into(),
        0xDB => "[".into(),
        0xDD => "]".into(),
        0xDC => "\\".into(),
        0xBA => ";".into(),
        0xDE => "'".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        _ => format!("VK_{:#X}", vk),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyBindings {
    pub toggle_window: HotkeyBinding,
    pub toggle_pause: Option<HotkeyBinding>,
    pub paste_plain: HotkeyBinding,
    pub copy_only: HotkeyBinding,
    pub pin_toggle: HotkeyBinding,
    pub delete_item: HotkeyBinding,
    pub quick_paste_modifier: QuickPasteModifier,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            // Ctrl + Shift + V (does not conflict with Windows Win + V)
            toggle_window: HotkeyBinding::new(true, true, false, false, 'V' as u32),
            toggle_pause: None,
            // Shift + Enter
            paste_plain: HotkeyBinding::new(false, true, false, false, 0x0D),
            // Ctrl + C
            copy_only: HotkeyBinding::new(true, false, false, false, 'C' as u32),
            // Ctrl + P
            pin_toggle: HotkeyBinding::new(true, false, false, false, 'P' as u32),
            // Delete
            delete_item: HotkeyBinding::new(false, false, false, false, 0x2E),
            quick_paste_modifier: QuickPasteModifier::Alt,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub max_items: usize,
    pub retention_days: u32,
    pub max_text_bytes: usize,
    pub max_image_bytes: usize,
    pub theme: ThemeMode,
    pub language: UiLanguage,
    pub window_pos: WindowPositionMode,
    pub last_x: Option<i32>,
    pub last_y: Option<i32>,
    pub window_width: i32,
    pub window_height: i32,
    pub autostart: bool,
    pub paused: bool,
    pub pin_window: bool,
    pub voice_wake_enabled: bool,
    pub voice_sensitivity: u8, // 0 = Yakın (Sıkı), 1 = Orta, 2 = Geniş
    pub blacklisted_apps: Vec<String>,
    pub keybindings: KeyBindings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_items: 2000,
            retention_days: 30,
            max_text_bytes: 1_048_576,   // 1 MB
            max_image_bytes: 15_728_640, // 15 MB
            theme: ThemeMode::Dark,
            language: UiLanguage::English,
            window_pos: WindowPositionMode::Center,
            last_x: None,
            last_y: None,
            window_width: 860,
            window_height: 540,
            autostart: false,
            paused: false,
            pin_window: false,
            voice_wake_enabled: false,
            voice_sensitivity: 1,
            blacklisted_apps: vec![
                "keepass.exe".into(),
                "keepassxc.exe".into(),
                "1password.exe".into(),
                "bitwarden.exe".into(),
                "1password".into(),
                "bitwarden".into(),
                "keepassxc".into(),
                "passwords".into(),
                "keychain access".into(),
            ],
            keybindings: KeyBindings::default(),
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support"))
        .unwrap_or_else(|| PathBuf::from("."));

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));

    let dir = base.join("memo");
    let _ = fs::create_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("images"));
    dir
}

pub fn db_path() -> PathBuf {
    app_data_dir().join("memo.db")
}

pub fn images_dir() -> PathBuf {
    app_data_dir().join("images")
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Settings>(&content) {
                return parsed;
            }
        }
        let default = Self::default();
        let _ = default.save();
        default
    }

    pub fn save(&self) -> Result<(), String> {
        let path = settings_path();
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&path, json).map_err(|e| e.to_string())
    }

    pub fn is_app_blacklisted(&self, process_name: &str) -> bool {
        let lower = process_name.trim().to_ascii_lowercase();
        let stripped = lower.strip_suffix(".app").unwrap_or(&lower);
        self.blacklisted_apps.iter().any(|b| {
            let bl = b.trim().to_ascii_lowercase();
            let bl_stripped = bl.strip_suffix(".app").unwrap_or(&bl);
            !bl_stripped.is_empty() && (lower == bl || stripped == bl_stripped)
        })
    }
}

#[cfg(target_os = "windows")]
pub fn apply_autostart(enabled: bool) {
    unsafe {
        let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
            .encode_utf16()
            .collect();
        let value_name: Vec<u16> = "MemoClipboard\0".encode_utf16().collect();
        let mut hkey = Default::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            if enabled {
                if let Ok(exe) = std::env::current_exe() {
                    let exe_str = format!("\"{}\"\0", exe.display());
                    let wide: Vec<u16> = exe_str.encode_utf16().collect();
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * std::mem::size_of::<u16>(),
                    );
                    let _ = RegSetValueExW(
                        hkey,
                        PCWSTR(value_name.as_ptr()),
                        0,
                        REG_SZ,
                        Some(bytes),
                    );
                }
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            }
            let _ = RegCloseKey(hkey);
        }
    }
    let _ = PWSTR::null();
}

#[cfg(not(target_os = "windows"))]
pub fn apply_autostart(enabled: bool) {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        #[cfg(target_os = "macos")]
        {
            let plist = home.join("Library/LaunchAgents/com.memo.clipboard.plist");
            if enabled {
                if let Ok(exe) = std::env::current_exe() {
                    let content = format!(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>com.memo.clipboard</string><key>ProgramArguments</key><array><string>{}</string></array><key>RunAtLoad</key><true/></dict></plist>\n",
                        exe.display()
                    );
                    let _ = fs::create_dir_all(plist.parent().unwrap());
                    let _ = fs::write(plist, content);
                }
            } else {
                let _ = fs::remove_file(plist);
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let desktop = home.join(".config/autostart/memo.desktop");
            if enabled {
                if let Ok(exe) = std::env::current_exe() {
                    let content = format!(
                        "[Desktop Entry]\nType=Application\nName=Memo\nExec={}\nX-GNOME-Autostart-enabled=true\n",
                        exe.display()
                    );
                    let _ = fs::create_dir_all(desktop.parent().unwrap());
                    let _ = fs::write(desktop, content);
                }
            } else {
                let _ = fs::remove_file(desktop);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hotkey_display_and_match() {
        let hk = HotkeyBinding::new(true, true, false, false, 'V' as u32);
        assert_eq!(hk.format_display(), "Ctrl + Shift + V");
        assert!(hk.matches(true, true, false, 'V' as u32));
        assert!(!hk.matches(true, false, false, 'V' as u32));
    }

    #[test]
    fn test_theme_modes_cycle_and_labels() {
        assert_eq!(ThemeMode::default(), ThemeMode::Dark);
        assert_eq!(ThemeMode::ALL.len(), 6);
        let mut cur = ThemeMode::Dark;
        for _ in 0..6 {
            assert!(!cur.label(false).is_empty());
            assert!(!cur.label(true).is_empty());
            cur = cur.next();
        }
        assert_eq!(cur, ThemeMode::Dark);
        assert!(ThemeMode::Nord.is_dark());
        assert!(!ThemeMode::Light.is_dark());
    }

    #[test]
    fn test_settings_json_roundtrip_and_blacklist() {
        let s = Settings::default();
        assert!(s.is_app_blacklisted("KeePass.exe"));
        assert!(s.is_app_blacklisted("1Password"));
        assert!(s.is_app_blacklisted("Bitwarden.app"));
        assert!(!s.is_app_blacklisted("notepad.exe"));
        let json = serde_json::to_string(&s).unwrap();
        let decoded: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.max_items, 2000);
        assert_eq!(decoded.retention_days, 30);
        assert_eq!(
            decoded.keybindings.toggle_window,
            HotkeyBinding::new(true, true, false, false, 'V' as u32)
        );
    }
}
