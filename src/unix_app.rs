use crate::config::{
    apply_autostart, db_path, images_dir, HotkeyBinding, Settings, ThemeMode, UiLanguage,
};
use crate::db::{
    expand_snippet_variables, now_unix, ClipItem, ClipKind, Database, FilterTab, Folder,
};
use crate::unix_clipboard::{sha256_hex, start_clipboard_worker, ClipboardCmd, ClipboardEvent};
use crate::unix_platform::{
    activate_app_and_paste, activate_self_app, frontmost_app_info, hotkey_to_global,
    is_accessibility_trusted, load_tray_icon, load_window_icon, open_accessibility_settings,
    open_url, write_pasteboard_files, write_pasteboard_image_png, write_pasteboard_rich_text,
};
use crate::voice::{
    has_voice_profile, set_voice_sensitivity, start_voice_enrollment_cb, start_voice_listener_cb,
    stop_voice_listener, VoiceNotify, VoiceProfile,
};
use arboard::Clipboard;
use eframe::egui;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

fn tr<'a>(is_tr: bool, en: &'a str, tr_text: &'a str) -> &'a str {
    if is_tr {
        tr_text
    } else {
        en
    }
}

pub fn format_relative_time_lang(ts: i64, is_tr: bool) -> String {
    let diff = (now_unix() - ts).max(0);
    if diff < 60 {
        if is_tr { "şimdi".to_string() } else { "now".to_string() }
    } else if diff < 3600 {
        if is_tr {
            format!("{} dk", diff / 60)
        } else {
            format!("{}m", diff / 60)
        }
    } else if diff < 86_400 {
        if is_tr {
            format!("{} sa", diff / 3600)
        } else {
            format!("{}h", diff / 3600)
        }
    } else if is_tr {
        format!("{} gün", diff / 86_400)
    } else {
        format!("{}d", diff / 86_400)
    }
}

#[allow(dead_code)]
pub fn format_relative_time(ts: i64) -> String {
    format_relative_time_lang(ts, false)
}

#[derive(Clone, Copy)]
struct UiPalette {
    bg: egui::Color32,
    surface: egui::Color32,
    card_bg: egui::Color32,
    card_hover: egui::Color32,
    card_selected: egui::Color32,
    input_bg: egui::Color32,
    border: egui::Color32,
    accent: egui::Color32,
    text_on_accent: egui::Color32,
    text_primary: egui::Color32,
    text_secondary: egui::Color32,
    selected_text: egui::Color32,
    selected_subtext: egui::Color32,
}

fn ui_palette(mode: ThemeMode) -> UiPalette {
    use egui::Color32;
    match mode {
        ThemeMode::Dark => UiPalette {
            bg: Color32::from_rgb(15, 23, 42),
            surface: Color32::from_rgb(22, 32, 50),
            card_bg: Color32::from_rgb(27, 38, 59),
            card_hover: Color32::from_rgb(36, 51, 77),
            card_selected: Color32::from_rgb(28, 58, 98),
            input_bg: Color32::from_rgb(10, 16, 30),
            border: Color32::from_rgb(51, 65, 85),
            accent: Color32::from_rgb(56, 189, 248),
            text_on_accent: Color32::from_rgb(10, 16, 30),
            text_primary: Color32::from_rgb(248, 250, 252),
            text_secondary: Color32::from_rgb(192, 205, 224),
            selected_text: Color32::from_rgb(255, 255, 255),
            selected_subtext: Color32::from_rgb(219, 234, 254),
        },
        ThemeMode::Light => UiPalette {
            bg: Color32::from_rgb(241, 245, 249),
            surface: Color32::from_rgb(248, 250, 252),
            card_bg: Color32::from_rgb(255, 255, 255),
            card_hover: Color32::from_rgb(234, 242, 252),
            card_selected: Color32::from_rgb(219, 234, 254),
            input_bg: Color32::from_rgb(255, 255, 255),
            border: Color32::from_rgb(203, 213, 225),
            accent: Color32::from_rgb(37, 99, 235),
            text_on_accent: Color32::from_rgb(255, 255, 255),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(71, 85, 105),
            selected_text: Color32::from_rgb(15, 23, 42),
            selected_subtext: Color32::from_rgb(30, 64, 175),
        },
        ThemeMode::Nord => UiPalette {
            bg: Color32::from_rgb(36, 41, 51),
            surface: Color32::from_rgb(43, 49, 61),
            card_bg: Color32::from_rgb(49, 56, 70),
            card_hover: Color32::from_rgb(61, 70, 87),
            card_selected: Color32::from_rgb(56, 76, 98),
            input_bg: Color32::from_rgb(29, 33, 42),
            border: Color32::from_rgb(76, 86, 106),
            accent: Color32::from_rgb(136, 192, 208),
            text_on_accent: Color32::from_rgb(29, 33, 42),
            text_primary: Color32::from_rgb(236, 239, 244),
            text_secondary: Color32::from_rgb(206, 214, 228),
            selected_text: Color32::from_rgb(255, 255, 255),
            selected_subtext: Color32::from_rgb(216, 238, 246),
        },
        ThemeMode::Dracula => UiPalette {
            bg: Color32::from_rgb(28, 29, 38),
            surface: Color32::from_rgb(36, 38, 49),
            card_bg: Color32::from_rgb(43, 45, 59),
            card_hover: Color32::from_rgb(55, 58, 76),
            card_selected: Color32::from_rgb(66, 56, 102),
            input_bg: Color32::from_rgb(21, 22, 30),
            border: Color32::from_rgb(86, 90, 116),
            accent: Color32::from_rgb(189, 147, 249),
            text_on_accent: Color32::from_rgb(21, 22, 30),
            text_primary: Color32::from_rgb(248, 248, 242),
            text_secondary: Color32::from_rgb(206, 210, 235),
            selected_text: Color32::from_rgb(255, 255, 255),
            selected_subtext: Color32::from_rgb(235, 224, 255),
        },
        ThemeMode::Emerald => UiPalette {
            bg: Color32::from_rgb(14, 24, 21),
            surface: Color32::from_rgb(19, 33, 29),
            card_bg: Color32::from_rgb(24, 41, 36),
            card_hover: Color32::from_rgb(34, 56, 49),
            card_selected: Color32::from_rgb(24, 70, 57),
            input_bg: Color32::from_rgb(9, 17, 15),
            border: Color32::from_rgb(45, 76, 66),
            accent: Color32::from_rgb(52, 211, 153),
            text_on_accent: Color32::from_rgb(9, 17, 15),
            text_primary: Color32::from_rgb(240, 253, 244),
            text_secondary: Color32::from_rgb(187, 224, 206),
            selected_text: Color32::from_rgb(255, 255, 255),
            selected_subtext: Color32::from_rgb(209, 250, 229),
        },
        ThemeMode::Amber => UiPalette {
            bg: Color32::from_rgb(23, 20, 18),
            surface: Color32::from_rgb(31, 27, 24),
            card_bg: Color32::from_rgb(38, 33, 29),
            card_hover: Color32::from_rgb(52, 45, 39),
            card_selected: Color32::from_rgb(74, 53, 28),
            input_bg: Color32::from_rgb(16, 14, 12),
            border: Color32::from_rgb(82, 70, 59),
            accent: Color32::from_rgb(245, 158, 11),
            text_on_accent: Color32::from_rgb(16, 14, 12),
            text_primary: Color32::from_rgb(250, 250, 249),
            text_secondary: Color32::from_rgb(216, 210, 203),
            selected_text: Color32::from_rgb(255, 255, 255),
            selected_subtext: Color32::from_rgb(254, 243, 199),
        },
    }
}

fn kind_badge_colors(kind: ClipKind, is_dark: bool) -> (egui::Color32, egui::Color32) {
    use egui::Color32;
    if is_dark {
        match kind {
            ClipKind::Code => (Color32::from_rgb(91, 56, 176), Color32::from_rgb(245, 238, 255)),
            ClipKind::Link => (Color32::from_rgb(24, 94, 182), Color32::from_rgb(230, 244, 255)),
            ClipKind::Image => (Color32::from_rgb(18, 112, 80), Color32::from_rgb(218, 252, 235)),
            ClipKind::Files => (Color32::from_rgb(148, 84, 18), Color32::from_rgb(255, 244, 214)),
            ClipKind::Text => (Color32::from_rgb(56, 70, 92), Color32::from_rgb(241, 245, 249)),
        }
    } else {
        match kind {
            ClipKind::Code => (Color32::from_rgb(237, 233, 254), Color32::from_rgb(109, 40, 217)),
            ClipKind::Link => (Color32::from_rgb(219, 234, 254), Color32::from_rgb(29, 78, 216)),
            ClipKind::Image => (Color32::from_rgb(209, 250, 229), Color32::from_rgb(4, 120, 87)),
            ClipKind::Files => (Color32::from_rgb(254, 243, 199), Color32::from_rgb(180, 83, 9)),
            ClipKind::Text => (Color32::from_rgb(226, 232, 240), Color32::from_rgb(51, 65, 85)),
        }
    }
}

fn apply_theme_style(ctx: &egui::Context, mode: ThemeMode) {
    let pal = ui_palette(mode);
    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(14.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(13.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(13.5, egui::FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(12.0, egui::FontFamily::Proportional),
    );
    style.spacing.button_padding = egui::vec2(9.0, 5.0);
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);

    let mut vis = if mode.is_dark() {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    vis.panel_fill = pal.bg;
    vis.window_fill = pal.surface;
    vis.extreme_bg_color = pal.input_bg;
    vis.code_bg_color = pal.input_bg;
    vis.faint_bg_color = pal.card_bg;
    vis.window_stroke = egui::Stroke::new(1.0_f32, pal.border);

    vis.widgets.noninteractive.bg_fill = pal.surface;
    vis.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, pal.border);
    vis.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, pal.text_primary);

    vis.widgets.inactive.bg_fill = pal.card_bg;
    vis.widgets.inactive.weak_bg_fill = pal.card_bg;
    vis.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, pal.border);
    vis.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, pal.text_primary);
    vis.widgets.inactive.rounding = egui::Rounding::same(6.0);

    vis.widgets.hovered.bg_fill = pal.card_hover;
    vis.widgets.hovered.weak_bg_fill = pal.card_hover;
    vis.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, pal.accent);
    vis.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, pal.text_primary);
    vis.widgets.hovered.rounding = egui::Rounding::same(6.0);

    vis.widgets.active.bg_fill = pal.accent;
    vis.widgets.active.weak_bg_fill = pal.accent;
    vis.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, pal.accent);
    vis.widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, pal.text_on_accent);
    vis.widgets.active.rounding = egui::Rounding::same(6.0);

    vis.selection.bg_fill = pal.accent;
    vis.selection.stroke = egui::Stroke::new(1.0_f32, pal.text_on_accent);

    style.visuals = vis;
    ctx.set_style(style);
}

pub fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let t = s.trim();
    let hex = t.strip_prefix('#')?;
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some([r, g, b])
    } else if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        Some([r, g, b])
    } else {
        None
    }
}

pub fn try_pretty_json(s: &str) -> Option<String> {
    let t = s.trim();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(t).ok()?;
    serde_json::to_string_pretty(&val).ok()
}

pub fn merge_clip_texts(items: &[&ClipItem]) -> String {
    items
        .iter()
        .map(|it| it.content_text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn egui_key_to_vk(key: egui::Key) -> Option<u32> {
    use egui::Key;
    Some(match key {
        Key::A => 0x41,
        Key::B => 0x42,
        Key::C => 0x43,
        Key::D => 0x44,
        Key::E => 0x45,
        Key::F => 0x46,
        Key::G => 0x47,
        Key::H => 0x48,
        Key::I => 0x49,
        Key::J => 0x4A,
        Key::K => 0x4B,
        Key::L => 0x4C,
        Key::M => 0x4D,
        Key::N => 0x4E,
        Key::O => 0x4F,
        Key::P => 0x50,
        Key::Q => 0x51,
        Key::R => 0x52,
        Key::S => 0x53,
        Key::T => 0x54,
        Key::U => 0x55,
        Key::V => 0x56,
        Key::W => 0x57,
        Key::X => 0x58,
        Key::Y => 0x59,
        Key::Z => 0x5A,
        Key::Num0 => 0x30,
        Key::Num1 => 0x31,
        Key::Num2 => 0x32,
        Key::Num3 => 0x33,
        Key::Num4 => 0x34,
        Key::Num5 => 0x35,
        Key::Num6 => 0x36,
        Key::Num7 => 0x37,
        Key::Num8 => 0x38,
        Key::Num9 => 0x39,
        Key::Space => 0x20,
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7A,
        Key::F12 => 0x7B,
        Key::Backtick => 0xC0,
        _ => return None,
    })
}

struct CachedPreview {
    clip_id: i64,
    updated_at: i64,
    pretty_json: Option<String>,
    hex_color: Option<[u8; 3]>,
    file_list: Option<Vec<String>>,
}

struct TrayHandles {
    _tray: TrayIcon,
    pause_item: MenuItem,
}

enum WakeEvent {
    ToggleWindow,
    ShowWindow,
    OpenSettings,
    TogglePause,
    Quit,
    VoiceWake,
    VoiceEnroll(usize),
}

struct UnixMemoApp {
    db: Database,
    settings: Settings,
    clipboard: Option<Clipboard>,
    cmd_tx: Sender<ClipboardCmd>,
    evt_rx: Receiver<ClipboardEvent>,
    wake_tx: Sender<WakeEvent>,
    wake_rx: Receiver<WakeEvent>,
    hotkey_manager: Option<GlobalHotKeyManager>,
    registered_toggle_hotkey: Option<global_hotkey::hotkey::HotKey>,
    active_hotkey_id: Arc<Mutex<Option<u32>>>,
    tray_handles: Option<TrayHandles>,

    items: Vec<ClipItem>,
    folders: Vec<Folder>,
    loaded_limit: usize,
    has_more: bool,
    selected_idx: usize,
    selected_ids: HashSet<i64>,
    anchor_idx: Option<usize>,
    search_query: String,
    active_tab: FilterTab,
    focus_search: bool,

    new_folder_name: String,
    creating_folder: bool,
    editing_clip_id: Option<i64>,
    edit_buffer: String,
    show_settings: bool,
    recording_hotkey: bool,
    draft_hotkey: HotkeyBinding,
    blacklist_input: String,
    max_items_input: String,
    retention_days_input: String,

    status_msg: Option<(String, Instant)>,
    window_visible: bool,
    force_quit: bool,
    prev_frontmost_pid: Option<i32>,
    stats: (usize, usize),

    cached_preview: Option<CachedPreview>,
    applied_theme: Option<ThemeMode>,
    texture_cache: HashMap<String, egui::TextureHandle>,
    texture_order: Vec<String>,
    voice_enrolling: u8,
}

impl UnixMemoApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        let db = Database::open(&db_path()).expect("Failed to open SQLite database");
        let _ = db.enforce_retention(
            settings.max_items,
            settings.retention_days,
            Some(&images_dir()),
        );
        let clipboard = Clipboard::new().ok();

        let (cmd_tx, evt_rx) = start_clipboard_worker(settings.clone(), cc.egui_ctx.clone());
        let (wake_tx, wake_rx) = mpsc::channel::<WakeEvent>();

        // Setup Global Hotkey
        let hotkey_manager = GlobalHotKeyManager::new().ok();
        let mut registered_toggle_hotkey = None;
        if let Some(ref mgr) = hotkey_manager {
            if let Some(hk) = hotkey_to_global(&settings.keybindings.toggle_window) {
                if mgr.register(hk).is_ok() {
                    registered_toggle_hotkey = Some(hk);
                }
            }
        }

        let active_hotkey_id = Arc::new(Mutex::new(registered_toggle_hotkey.map(|h| h.id())));
        {
            let ctx_hk = cc.egui_ctx.clone();
            let tx_hk = wake_tx.clone();
            let hk_id_ref = Arc::clone(&active_hotkey_id);
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                let expected = hk_id_ref.lock().ok().and_then(|g| *g);
                if event.state == HotKeyState::Pressed && Some(event.id) == expected {
                    let _ = tx_hk.send(WakeEvent::ToggleWindow);
                    ctx_hk.request_repaint();
                }
            }));
        }

        // Setup Tray Icon
        let tray_handles = Self::build_tray(settings.paused, wake_tx.clone(), cc.egui_ctx.clone());

        let draft_hotkey = settings.keybindings.toggle_window.clone();
        let blacklist_input = settings.blacklisted_apps.join(", ");
        let max_items_input = settings.max_items.to_string();
        let retention_days_input = settings.retention_days.to_string();

        if settings.voice_wake_enabled && has_voice_profile() {
            let tx_v = wake_tx.clone();
            let ctx_v = cc.egui_ctx.clone();
            start_voice_listener_cb(settings.voice_sensitivity, move |ev| {
                if let VoiceNotify::Wake = ev {
                    let _ = tx_v.send(WakeEvent::VoiceWake);
                    ctx_v.request_repaint();
                }
            });
        }

        let mut app = Self {
            db,
            settings,
            clipboard,
            cmd_tx,
            evt_rx,
            wake_tx,
            wake_rx,
            hotkey_manager,
            registered_toggle_hotkey,
            active_hotkey_id,
            tray_handles,
            items: Vec::new(),
            folders: Vec::new(),
            loaded_limit: 200,
            has_more: false,
            selected_idx: 0,
            selected_ids: HashSet::new(),
            anchor_idx: None,
            search_query: String::new(),
            active_tab: FilterTab::All,
            focus_search: true,
            new_folder_name: String::new(),
            creating_folder: false,
            editing_clip_id: None,
            edit_buffer: String::new(),
            show_settings: false,
            recording_hotkey: false,
            draft_hotkey,
            blacklist_input,
            max_items_input,
            retention_days_input,
            status_msg: None,
            window_visible: true,
            force_quit: false,
            prev_frontmost_pid: frontmost_app_info().map(|(_, pid)| pid),
            stats: (0, 0),
            cached_preview: None,
            applied_theme: None,
            texture_cache: HashMap::new(),
            texture_order: Vec::new(),
            voice_enrolling: 0,
        };
        app.reload();
        app
    }

    fn build_tray(
        paused: bool,
        wake_tx: Sender<WakeEvent>,
        ctx: egui::Context,
    ) -> Option<TrayHandles> {
        let icon = load_tray_icon()?;
        let menu = Menu::new();
        let item_open = MenuItem::new("Open Memo", true, None);
        let item_pause = MenuItem::new(
            if paused {
                "Resume Monitoring"
            } else {
                "Pause Monitoring"
            },
            true,
            None,
        );
        let item_settings = MenuItem::new("Settings...", true, None);
        let item_quit = MenuItem::new("Quit Memo", true, None);

        let id_open = item_open.id().clone();
        let id_pause = item_pause.id().clone();
        let id_settings = item_settings.id().clone();
        let id_quit = item_quit.id().clone();

        let _ = menu.append(&item_open);
        let _ = menu.append(&item_pause);
        let _ = menu.append(&item_settings);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_quit);

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Memo Clipboard Manager")
            .with_icon(icon)
            .build()
            .ok()?;

        let id_open_c = id_open.clone();
        let id_pause_c = id_pause.clone();
        let id_settings_c = id_settings.clone();
        let id_quit_c = id_quit.clone();
        let tx_menu = wake_tx.clone();
        let ctx_menu = ctx.clone();

        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == id_open_c {
                let _ = tx_menu.send(WakeEvent::ShowWindow);
            } else if event.id == id_pause_c {
                let _ = tx_menu.send(WakeEvent::TogglePause);
            } else if event.id == id_settings_c {
                let _ = tx_menu.send(WakeEvent::OpenSettings);
            } else if event.id == id_quit_c {
                let _ = tx_menu.send(WakeEvent::Quit);
            }
            ctx_menu.request_repaint();
        }));

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = wake_tx.send(WakeEvent::ToggleWindow);
                ctx.request_repaint();
            }
        }));

        Some(TrayHandles {
            _tray: tray,
            pause_item: item_pause,
        })
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = Some((msg.into(), Instant::now()));
    }

    fn reload(&mut self) {
        self.folders = self.db.list_folders().unwrap_or_default();
        let mut fetched = self
            .db
            .query_clips(&self.search_query, self.active_tab, self.loaded_limit + 1, 0)
            .unwrap_or_default();
        if fetched.len() > self.loaded_limit {
            self.has_more = true;
            fetched.truncate(self.loaded_limit);
        } else {
            self.has_more = false;
        }
        self.items = fetched;
        self.stats = self.db.stats();
        if self.selected_idx >= self.items.len() {
            self.selected_idx = self.items.len().saturating_sub(1);
        }
        self.cached_preview = None;
    }

    fn ensure_preview_cache(&mut self) {
        let Some(item) = self.items.get(self.selected_idx) else {
            self.cached_preview = None;
            return;
        };
        if let Some(ref c) = self.cached_preview {
            if c.clip_id == item.id && c.updated_at == item.updated_at {
                return;
            }
        }
        let file_list = item
            .file_paths
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok());
        self.cached_preview = Some(CachedPreview {
            clip_id: item.id,
            updated_at: item.updated_at,
            pretty_json: try_pretty_json(&item.content_text),
            hex_color: parse_hex_color(&item.content_text),
            file_list,
        });
    }

    fn get_or_load_texture(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.texture_cache.get(path) {
            return Some(tex.clone());
        }
        let img = image::open(path).ok()?;
        let resized = if img.width() > 1024 || img.height() > 1024 {
            img.resize(1024, 1024, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let rgba = resized.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        let tex = ctx.load_texture(path, color_img, egui::TextureOptions::LINEAR);

        // Keep texture cache bounded to 24 images to prevent memory bloat
        if self.texture_order.len() >= 24 {
            if let Some(oldest) = self.texture_order.first().cloned() {
                self.texture_order.remove(0);
                self.texture_cache.remove(&oldest);
            }
        }
        self.texture_order.push(path.to_string());
        self.texture_cache.insert(path.to_string(), tex.clone());
        Some(tex)
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        if !self.window_visible {
            if let Some((_, pid)) = frontmost_app_info() {
                self.prev_frontmost_pid = Some(pid);
            }
        }
        self.window_visible = true;
        self.focus_search = true;
        self.reload();
        activate_self_app();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        self.window_visible = false;
        self.editing_clip_id = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    fn toggle_pause(&mut self) {
        self.settings.paused = !self.settings.paused;
        let _ = self.settings.save();
        let _ = self
            .cmd_tx
            .send(ClipboardCmd::UpdateSettings(self.settings.clone()));
        if let Some(ref th) = self.tray_handles {
            th.pause_item.set_text(if self.settings.paused {
                "Resume Monitoring"
            } else {
                "Pause Monitoring"
            });
        }
        self.set_status(if self.settings.paused {
            "Clipboard monitoring paused"
        } else {
            "Clipboard monitoring resumed"
        });
    }

    fn begin_recording_hotkey(&mut self) {
        self.recording_hotkey = true;
        if let Some(ref mgr) = self.hotkey_manager {
            if let Some(old) = self.registered_toggle_hotkey.take() {
                let _ = mgr.unregister(old);
            }
        }
    }

    fn cancel_recording_hotkey(&mut self) {
        self.recording_hotkey = false;
        if let Some(ref mgr) = self.hotkey_manager {
            if self.registered_toggle_hotkey.is_none() {
                if let Some(hk) = hotkey_to_global(&self.settings.keybindings.toggle_window) {
                    if mgr.register(hk).is_ok() {
                        self.registered_toggle_hotkey = Some(hk);
                        if let Ok(mut g) = self.active_hotkey_id.lock() {
                            *g = Some(hk.id());
                        }
                    }
                }
            }
        }
    }

    fn update_global_hotkey(&mut self, new_binding: HotkeyBinding) {
        let is_tr = self.settings.language == UiLanguage::Turkish;
        if !(new_binding.ctrl || new_binding.shift || new_binding.alt || new_binding.win)
            && !(0x70..=0x7B).contains(&new_binding.vk)
        {
            self.set_status(tr(
                is_tr,
                "Please select at least one modifier key (or F1-F12)",
                "Lütfen en az bir yardımcı tuş (Ctrl/Shift/Option/Cmd) veya F1-F12 seçin",
            ));
            return;
        }
        if let Some(ref mgr) = self.hotkey_manager {
            if let Some(old) = self.registered_toggle_hotkey.take() {
                let _ = mgr.unregister(old);
            }
            if let Some(hk) = hotkey_to_global(&new_binding) {
                if mgr.register(hk).is_ok() {
                    self.registered_toggle_hotkey = Some(hk);
                    if let Ok(mut g) = self.active_hotkey_id.lock() {
                        *g = Some(hk.id());
                    }
                    self.settings.keybindings.toggle_window = new_binding.clone();
                    self.draft_hotkey = new_binding;
                    let _ = self.settings.save();
                    self.set_status(tr(
                        is_tr,
                        "Global shortcut updated!",
                        "Genel kısayol güncellendi!",
                    ));
                } else {
                    // Rollback: re-register previous working hotkey
                    if let Some(prev_hk) = hotkey_to_global(&self.settings.keybindings.toggle_window)
                    {
                        if mgr.register(prev_hk).is_ok() {
                            self.registered_toggle_hotkey = Some(prev_hk);
                            if let Ok(mut g) = self.active_hotkey_id.lock() {
                                *g = Some(prev_hk.id());
                            }
                        }
                    }
                    self.set_status(tr(
                        is_tr,
                        "Shortcut is already used by macOS or another app",
                        "Bu kısayol sistem veya başka bir uygulama tarafından kullanılıyor",
                    ));
                }
            }
        } else {
            self.settings.keybindings.toggle_window = new_binding.clone();
            self.draft_hotkey = new_binding;
            let _ = self.settings.save();
        }
    }

    fn copy_item_to_clipboard(&mut self, item: &ClipItem, plain_only: bool) -> bool {
        let Some(ref mut cb) = self.clipboard else {
            return false;
        };
        if item.kind == ClipKind::Image {
            if let Some(ref p) = item.image_path {
                if let Ok(png_bytes) = std::fs::read(p) {
                    let h_str = sha256_hex(&png_bytes);
                    let _ = self.cmd_tx.send(ClipboardCmd::IgnoreHash(h_str));
                    if write_pasteboard_image_png(&png_bytes) {
                        let _ = self.db.touch_clip(item.id);
                        self.reload();
                        return true;
                    }
                }
                if let Ok(img) = image::open(p) {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let raw = rgba.into_raw();
                    let h_str = sha256_hex(&raw);
                    let _ = self.cmd_tx.send(ClipboardCmd::IgnoreHash(h_str));
                    if cb
                        .set_image(arboard::ImageData {
                            width: w as usize,
                            height: h as usize,
                            bytes: std::borrow::Cow::Owned(raw),
                        })
                        .is_ok()
                    {
                        let _ = self.db.touch_clip(item.id);
                        self.reload();
                        return true;
                    }
                }
            }
            return false;
        }

        if item.kind == ClipKind::Files && !plain_only {
            let paths: Vec<String> = item
                .file_paths
                .as_deref()
                .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                .unwrap_or_else(|| {
                    item.content_text
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect()
                });
            if !paths.is_empty() {
                let joined = paths.join("\n");
                let h_files = sha256_hex(format!("files:{}", joined).as_bytes());
                let _ = self.cmd_tx.send(ClipboardCmd::IgnoreHash(h_files));
                if write_pasteboard_files(&paths) {
                    let _ = self.db.touch_clip(item.id);
                    self.reload();
                    return true;
                }
            }
        }

        let final_text = expand_snippet_variables(&item.content_text);
        let h_str = sha256_hex(format!("text:{}", final_text).as_bytes());
        let _ = self.cmd_tx.send(ClipboardCmd::IgnoreHash(h_str));
        let wrote = if !plain_only
            && final_text == item.content_text
            && (item.html_data.is_some() || item.rtf_data.is_some())
        {
            write_pasteboard_rich_text(
                &final_text,
                item.html_data.as_deref(),
                item.rtf_data.as_deref(),
            ) || cb.set_text(final_text.clone()).is_ok()
        } else {
            cb.set_text(final_text).is_ok()
        };
        if wrote {
            let _ = self.db.touch_clip(item.id);
            self.reload();
            return true;
        }
        false
    }

    fn paste_selected_or_merged(&mut self, ctx: &egui::Context, plain_only: bool) {
        if self.selected_ids.len() > 1 {
            let selected_items: Vec<ClipItem> = self
                .items
                .iter()
                .filter(|it| self.selected_ids.contains(&it.id) && it.kind != ClipKind::Image)
                .cloned()
                .collect();
            if !selected_items.is_empty() {
                let refs: Vec<&ClipItem> = selected_items.iter().collect();
                let merged = merge_clip_texts(&refs);
                let h_str = sha256_hex(format!("text:{}", merged).as_bytes());
                let _ = self.cmd_tx.send(ClipboardCmd::IgnoreHash(h_str));
                if let Some(ref mut cb) = self.clipboard {
                    let _ = cb.set_text(merged);
                }
                for it in &selected_items {
                    let _ = self.db.touch_clip(it.id);
                }
                self.selected_ids.clear();
                self.finish_paste(ctx);
                return;
            }
        }

        if let Some(item) = self.items.get(self.selected_idx).cloned() {
            if self.copy_item_to_clipboard(&item, plain_only) {
                self.finish_paste(ctx);
            }
        }
    }

    fn finish_paste(&mut self, ctx: &egui::Context) {
        let target_pid = self.prev_frontmost_pid;
        if self.tray_handles.is_some() {
            self.hide_window(ctx);
        }
        let pasted = activate_app_and_paste(target_pid);
        if !pasted {
            self.set_status("Copied to clipboard (enable Accessibility for auto-paste)");
        }
    }

    fn handle_wake_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.evt_rx.try_recv() {
            match ev {
                ClipboardEvent::NewClipCaptured => {
                    self.reload();
                }
            }
        }
        while let Ok(w) = self.wake_rx.try_recv() {
            match w {
                WakeEvent::ToggleWindow => {
                    if self.window_visible {
                        self.hide_window(ctx);
                    } else {
                        self.show_window(ctx);
                    }
                }
                WakeEvent::ShowWindow => {
                    self.show_window(ctx);
                }
                WakeEvent::OpenSettings => {
                    self.show_window(ctx);
                    self.show_settings = true;
                }
                WakeEvent::TogglePause => {
                    self.toggle_pause();
                }
                WakeEvent::Quit => {
                    stop_voice_listener();
                    let _ = self.cmd_tx.send(ClipboardCmd::Shutdown);
                    self.force_quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                WakeEvent::VoiceWake => {
                    if !self.window_visible {
                        self.show_window(ctx);
                    }
                }
                WakeEvent::VoiceEnroll(step) => {
                    match step {
                        1..=3 => {
                            self.voice_enrolling = step as u8;
                            self.set_status(if self.settings.language == UiLanguage::Turkish {
                                format!("Ses kaydı {}/3: Şimdi 'Memo' deyin...", step)
                            } else {
                                format!("Recording {}/3: Say 'Memo' now...", step)
                            });
                        }
                        4 => {
                            self.voice_enrolling = 0;
                            self.settings.voice_wake_enabled = true;
                            let _ = self.settings.save();
                            let tx_v = self.wake_tx.clone();
                            let ctx_v = ctx.clone();
                            start_voice_listener_cb(self.settings.voice_sensitivity, move |ev| {
                                if let VoiceNotify::Wake = ev {
                                    let _ = tx_v.send(WakeEvent::VoiceWake);
                                    ctx_v.request_repaint();
                                }
                            });
                            self.set_status(tr(
                                self.settings.language == UiLanguage::Turkish,
                                "Voice profile saved and enabled!",
                                "Ses profili kaydedildi ve aktif edildi!",
                            ));
                        }
                        _ => {
                            self.voice_enrolling = 0;
                            self.set_status(tr(
                                self.settings.language == UiLanguage::Turkish,
                                "Voice enrollment failed (check microphone).",
                                "Ses kaydı tamamlanamadı (mikrofonu kontrol edin).",
                            ));
                        }
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let any_text_focused = ctx.memory(|m| m.focused().is_some()) && self.editing_clip_id.is_some();

        ctx.input(|i| {
            let cmd_or_ctrl = i.modifiers.command || i.modifiers.ctrl;

            if i.key_pressed(egui::Key::Escape) {
                if self.recording_hotkey {
                    // Handled inside Settings shortcut recorder so Settings stays open
                    return;
                }
                if self.editing_clip_id.is_some() {
                    self.editing_clip_id = None;
                } else if self.show_settings {
                    self.show_settings = false;
                } else if !self.search_query.is_empty() {
                    self.search_query.clear();
                    self.selected_idx = 0;
                    self.reload();
                } else if self.tray_handles.is_some() {
                    self.hide_window(ctx);
                }
                return;
            }

            if self.editing_clip_id.is_some() {
                if cmd_or_ctrl && i.key_pressed(egui::Key::S) {
                    if let Some(id) = self.editing_clip_id.take() {
                        let h = sha256_hex(format!("text:{}", self.edit_buffer).as_bytes());
                        let _ = self.db.update_clip_text(id, &self.edit_buffer, &h);
                        self.reload();
                        self.set_status("Clip updated");
                    }
                }
                return;
            }

            if self.show_settings || self.creating_folder || any_text_focused {
                return;
            }

            if i.key_pressed(egui::Key::ArrowDown) && !self.items.is_empty() {
                self.selected_idx = (self.selected_idx + 1).min(self.items.len() - 1);
                self.selected_ids.clear();
            } else if i.key_pressed(egui::Key::ArrowUp) && !self.items.is_empty() {
                self.selected_idx = self.selected_idx.saturating_sub(1);
                self.selected_ids.clear();
            } else if i.key_pressed(egui::Key::Enter) {
                let plain = i.modifiers.shift;
                self.paste_selected_or_merged(ctx, plain);
            } else if cmd_or_ctrl && i.key_pressed(egui::Key::E) {
                if let Some(item) = self.items.get(self.selected_idx) {
                    if item.kind != ClipKind::Image && item.kind != ClipKind::Files {
                        self.editing_clip_id = Some(item.id);
                        self.edit_buffer = item.content_text.clone();
                    }
                }
            } else if cmd_or_ctrl && i.key_pressed(egui::Key::P) {
                if let Some(item) = self.items.get(self.selected_idx).cloned() {
                    let _ = self.db.toggle_pin(item.id);
                    self.reload();
                }
            } else if i.key_pressed(egui::Key::Delete)
                || (cfg!(target_os = "macos") && i.modifiers.command && i.key_pressed(egui::Key::Backspace))
            {
                if let Some(item) = self.items.get(self.selected_idx).cloned() {
                    let _ = self.db.delete_clip(item.id);
                    self.reload();
                    self.set_status("Clip deleted");
                }
            } else if i.modifiers.alt {
                let num_keys = [
                    egui::Key::Num1,
                    egui::Key::Num2,
                    egui::Key::Num3,
                    egui::Key::Num4,
                    egui::Key::Num5,
                    egui::Key::Num6,
                    egui::Key::Num7,
                    egui::Key::Num8,
                    egui::Key::Num9,
                ];
                for (idx, k) in num_keys.iter().enumerate() {
                    if i.key_pressed(*k) {
                        if let Some(item) = self.items.get(idx).cloned() {
                            if self.copy_item_to_clipboard(&item, false) {
                                self.finish_paste(ctx);
                            }
                        }
                        break;
                    }
                }
            }
        });
    }
}

impl eframe::App for UnixMemoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_wake_events(ctx);

        // Close button hides to menu bar / tray instead of quitting if tray is active
        if self.tray_handles.is_some()
            && !self.force_quit
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }

        // Expire transient status toast after 3 seconds
        if let Some((_, ts)) = self.status_msg {
            if ts.elapsed() >= Duration::from_secs(3) {
                self.status_msg = None;
            }
        }

        self.handle_shortcuts(ctx);

        if self.applied_theme != Some(self.settings.theme) {
            apply_theme_style(ctx, self.settings.theme);
            self.applied_theme = Some(self.settings.theme);
        }
        let pal = ui_palette(self.settings.theme);
        let is_tr = self.settings.language == UiLanguage::Turkish;

        // Top Bar
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(pal.surface)
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let search_edit = egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text(
                        egui::RichText::new(tr(
                            is_tr,
                            "Search clipboard history... (Enter: paste, Esc: clear/hide)",
                            "Pano geçmişinde ara... (Enter: yapıştır, Esc: temizle/gizle)",
                        ))
                        .color(pal.text_secondary),
                    )
                    .text_color(pal.text_primary)
                    .desired_width((ui.available_width() - 255.0).max(160.0));
                let resp = ui.add(search_edit);
                if self.focus_search {
                    resp.request_focus();
                    self.focus_search = false;
                }
                if resp.changed() {
                    self.selected_idx = 0;
                    self.loaded_limit = 200;
                    self.selected_ids.clear();
                    self.reload();
                }

                if ui
                    .button(if self.settings.paused { "▶" } else { "⏸" })
                    .on_hover_text(if self.settings.paused {
                        tr(is_tr, "Resume clipboard monitoring", "Pano izlemeyi sürdür")
                    } else {
                        tr(is_tr, "Pause clipboard monitoring", "Pano izlemeyi duraklat")
                    })
                    .clicked()
                {
                    self.toggle_pause();
                }

                if ui
                    .button(if is_tr { "TR" } else { "EN" })
                    .on_hover_text(tr(is_tr, "Switch language (EN / TR)", "Dili değiştir (TR / EN)"))
                    .clicked()
                {
                    self.settings.language = match self.settings.language {
                        UiLanguage::English => UiLanguage::Turkish,
                        UiLanguage::Turkish => UiLanguage::English,
                    };
                    let _ = self.settings.save();
                }

                egui::ComboBox::from_id_salt("top_theme_combo")
                    .width(120.0)
                    .selected_text(self.settings.theme.label(is_tr))
                    .show_ui(ui, |ui| {
                        for mode in ThemeMode::ALL {
                            if ui
                                .selectable_label(self.settings.theme == mode, mode.label(is_tr))
                                .clicked()
                            {
                                self.settings.theme = mode;
                                let _ = self.settings.save();
                            }
                        }
                    });

                if ui
                    .button("⚙")
                    .on_hover_text(tr(is_tr, "Settings", "Ayarlar"))
                    .clicked()
                {
                    self.show_settings = !self.show_settings;
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (label, tab) in [
                    (tr(is_tr, "All", "Tümü"), FilterTab::All),
                    (tr(is_tr, "📌 Pinned", "📌 Sabit"), FilterTab::Pinned),
                    (tr(is_tr, "Text", "Metin"), FilterTab::Text),
                    (tr(is_tr, "Image", "Görsel"), FilterTab::Image),
                    (tr(is_tr, "Link", "Link"), FilterTab::Link),
                    (tr(is_tr, "Files", "Dosya"), FilterTab::Files),
                ] {
                    if ui.selectable_label(self.active_tab == tab, label).clicked() {
                        self.active_tab = tab;
                        self.selected_idx = 0;
                        self.loaded_limit = 200;
                        self.selected_ids.clear();
                        self.reload();
                    }
                }

                let mut folder_to_delete: Option<i64> = None;
                let mut folder_to_select: Option<i64> = None;
                for folder in &self.folders {
                    let fid = folder.id;
                    let is_active = self.active_tab == FilterTab::Folder(fid);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if ui
                            .selectable_label(is_active, format!("📁 {}", folder.name))
                            .clicked()
                        {
                            folder_to_select = Some(fid);
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text(tr(is_tr, "Delete folder", "Klasörü sil"))
                            .clicked()
                        {
                            folder_to_delete = Some(fid);
                        }
                    });
                }
                if let Some(fid) = folder_to_select {
                    self.active_tab = FilterTab::Folder(fid);
                    self.selected_idx = 0;
                    self.loaded_limit = 200;
                    self.selected_ids.clear();
                    self.reload();
                }
                if let Some(fid) = folder_to_delete {
                    let _ = self.db.delete_folder(fid);
                    if self.active_tab == FilterTab::Folder(fid) {
                        self.active_tab = FilterTab::All;
                    }
                    self.reload();
                }

                if self.creating_folder {
                    let f_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.new_folder_name)
                            .hint_text(tr(is_tr, "Folder name", "Klasör adı"))
                            .desired_width(110.0),
                    );
                    let enter_save = f_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button(tr(is_tr, "Save", "Kaydet")).clicked() || enter_save)
                        && !self.new_folder_name.trim().is_empty()
                    {
                        let _ = self.db.create_folder(self.new_folder_name.trim(), "#4F8CFF");
                        self.new_folder_name.clear();
                        self.creating_folder = false;
                        self.reload();
                    }
                    if ui.button(tr(is_tr, "Cancel", "İptal")).clicked() {
                        self.new_folder_name.clear();
                        self.creating_folder = false;
                    }
                } else if ui.button(tr(is_tr, "+ Folder", "+ Klasör")).clicked() {
                    self.creating_folder = true;
                }
            });
            ui.add_space(4.0);
        });

        // Settings Window
        if self.show_settings {
            let mut open = self.show_settings;
            egui::Window::new(tr(is_tr, "Memo Settings", "Memo Ayarları"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
                .show(ctx, |ui| {
                    ui.label(if is_tr {
                        format!("Veritabanı: {} kayıt ({} sabitlenmiş)", self.stats.0, self.stats.1)
                    } else {
                        format!("Database: {} clips ({} pinned)", self.stats.0, self.stats.1)
                    });
                    ui.separator();

                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(is_tr, "Theme:", "Tema:"));
                        for mode in ThemeMode::ALL {
                            if ui
                                .selectable_label(self.settings.theme == mode, mode.label(is_tr))
                                .clicked()
                            {
                                self.settings.theme = mode;
                                let _ = self.settings.save();
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label(tr(is_tr, "Language:", "Dil:"));
                        if ui
                            .selectable_label(self.settings.language == UiLanguage::English, "English")
                            .clicked()
                        {
                            self.settings.language = UiLanguage::English;
                            let _ = self.settings.save();
                        }
                        if ui
                            .selectable_label(self.settings.language == UiLanguage::Turkish, "Türkçe")
                            .clicked()
                        {
                            self.settings.language = UiLanguage::Turkish;
                            let _ = self.settings.save();
                        }
                    });

                    if ui
                        .checkbox(
                            &mut self.settings.paused,
                            tr(is_tr, "Pause clipboard monitoring", "Pano izlemeyi duraklat"),
                        )
                        .changed()
                    {
                        let _ = self.settings.save();
                        let _ = self
                            .cmd_tx
                            .send(ClipboardCmd::UpdateSettings(self.settings.clone()));
                    }
                    if ui
                        .checkbox(
                            &mut self.settings.autostart,
                            tr(is_tr, "Start on login", "Sistem açılışında başlat"),
                        )
                        .changed()
                    {
                        apply_autostart(self.settings.autostart);
                        let _ = self.settings.save();
                    }

                    ui.separator();
                    ui.label(
                        egui::RichText::new(tr(
                            is_tr,
                            "Open / Hide Memo Shortcut:",
                            "Memo'yu Aç / Gizle Kısayolu:",
                        ))
                        .strong(),
                    );
                    let current_label = self.settings.keybindings.toggle_window.format_display();
                    ui.horizontal_wrapped(|ui| {
                        if self.recording_hotkey {
                            let held_mods = ctx.input(|i| {
                                let mut parts = Vec::new();
                                if i.modifiers.ctrl {
                                    parts.push("Ctrl");
                                }
                                if i.modifiers.shift {
                                    parts.push("Shift");
                                }
                                if i.modifiers.alt {
                                    parts.push(if cfg!(target_os = "macos") { "Option" } else { "Alt" });
                                }
                                if i.modifiers.mac_cmd || i.modifiers.command {
                                    parts.push(if cfg!(target_os = "macos") { "Cmd" } else { "Win" });
                                }
                                parts.join(" + ")
                            });
                            let prompt = if held_mods.is_empty() {
                                tr(
                                    is_tr,
                                    "Press any key combo... (Esc cancels)",
                                    "Yeni tuş kombinasyonuna basın... (Esc iptal)",
                                )
                                .to_string()
                            } else if is_tr {
                                format!("Basılı: {} + ... (Tuş bekleniyor)", held_mods)
                            } else {
                                format!("Held: {} + ... (Press key)", held_mods)
                            };
                            if ui.button(prompt).clicked() {
                                self.cancel_recording_hotkey();
                            }
                            let mut captured: Option<HotkeyBinding> = None;
                            let mut cancelled = false;
                            ctx.input(|i| {
                                if i.key_pressed(egui::Key::Escape) {
                                    cancelled = true;
                                    return;
                                }
                                for ev in &i.events {
                                    if let egui::Event::Key {
                                        key,
                                        pressed: true,
                                        modifiers,
                                        ..
                                    } = ev
                                    {
                                        if let Some(vk) = egui_key_to_vk(*key) {
                                            let any_mod = modifiers.ctrl
                                                || modifiers.shift
                                                || modifiers.alt
                                                || modifiers.mac_cmd
                                                || modifiers.command;
                                            if any_mod || (0x70..=0x7B).contains(&vk) {
                                                let win_mod = if cfg!(target_os = "macos") {
                                                    modifiers.mac_cmd || modifiers.command
                                                } else {
                                                    false
                                                };
                                                let ctrl_mod = if cfg!(target_os = "macos") {
                                                    modifiers.ctrl
                                                } else {
                                                    modifiers.ctrl || modifiers.command
                                                };
                                                captured = Some(HotkeyBinding::new(
                                                    ctrl_mod,
                                                    modifiers.shift,
                                                    modifiers.alt,
                                                    win_mod,
                                                    vk,
                                                ));
                                            }
                                        }
                                    }
                                }
                            });
                            if cancelled {
                                self.cancel_recording_hotkey();
                            } else if let Some(binding) = captured {
                                self.recording_hotkey = false;
                                self.update_global_hotkey(binding);
                            }
                        } else {
                            egui::ComboBox::from_id_salt("hotkey_preset")
                                .width(175.0)
                                .selected_text(&current_label)
                                .show_ui(ui, |ui| {
                                    let presets = [
                                        ("Ctrl + Shift + V", HotkeyBinding::new(true, true, false, false, 'V' as u32)),
                                        ("Option + Shift + V", HotkeyBinding::new(false, true, true, false, 'V' as u32)),
                                        ("Option + Space", HotkeyBinding::new(false, false, true, false, 0x20)),
                                        ("Cmd + Shift + V", HotkeyBinding::new(false, true, false, true, 'V' as u32)),
                                        ("Ctrl + Option + V", HotkeyBinding::new(true, false, true, false, 'V' as u32)),
                                    ];
                                    for (name, binding) in presets {
                                        if ui
                                            .selectable_label(
                                                self.settings.keybindings.toggle_window == binding,
                                                name,
                                            )
                                            .clicked()
                                        {
                                            self.update_global_hotkey(binding);
                                        }
                                    }
                                });
                            if ui
                                .button(tr(is_tr, "🎙 Record Key", "🎙 Tuşa Basarak Ata"))
                                .clicked()
                            {
                                self.begin_recording_hotkey();
                            }
                        }
                    });

                    // Custom modifier + key builder (works even for OS-reserved combos)
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut self.draft_hotkey.ctrl, "Ctrl");
                        ui.checkbox(&mut self.draft_hotkey.shift, "Shift");
                        ui.checkbox(
                            &mut self.draft_hotkey.alt,
                            if cfg!(target_os = "macos") { "Option" } else { "Alt" },
                        );
                        ui.checkbox(
                            &mut self.draft_hotkey.win,
                            if cfg!(target_os = "macos") { "Cmd" } else { "Win" },
                        );
                        egui::ComboBox::from_id_salt("draft_hotkey_key")
                            .width(85.0)
                            .selected_text(crate::config::vk_to_name(self.draft_hotkey.vk))
                            .show_ui(ui, |ui| {
                                let mut keys: Vec<u32> = Vec::new();
                                keys.push(0x20); // Space
                                keys.extend('A' as u32..='Z' as u32);
                                keys.extend('0' as u32..='9' as u32);
                                keys.extend(0x70..=0x7B); // F1-F12
                                keys.push(0xC0); // `
                                for vk in keys {
                                    ui.selectable_value(
                                        &mut self.draft_hotkey.vk,
                                        vk,
                                        crate::config::vk_to_name(vk),
                                    );
                                }
                            });
                        if ui.button(tr(is_tr, "Apply", "Uygula")).clicked() {
                            let b = self.draft_hotkey.clone();
                            self.update_global_hotkey(b);
                        }
                    });

                    #[cfg(target_os = "macos")]
                    {
                        ui.horizontal(|ui| {
                            let trusted = is_accessibility_trusted();
                            ui.label(if trusted {
                                tr(
                                    is_tr,
                                    "Auto-Paste (Accessibility): ✅ Enabled",
                                    "Otomatik Yapıştırma (Erişilebilirlik): ✅ Aktif",
                                )
                            } else {
                                tr(
                                    is_tr,
                                    "Auto-Paste (Accessibility): ⚠ Not granted",
                                    "Otomatik Yapıştırma (Erişilebilirlik): ⚠ İzin yok",
                                )
                            });
                            if !trusted
                                && ui
                                    .button(tr(
                                        is_tr,
                                        "Open Accessibility Settings",
                                        "Erişilebilirlik Ayarlarını Aç",
                                    ))
                                    .clicked()
                            {
                                open_accessibility_settings();
                            }
                        });
                    }

                    ui.separator();
                    // Optional Personal Voice Wake-Word ("Memo")
                    ui.horizontal(|ui| {
                        let has_prof = has_voice_profile();
                        let voice_lbl = if self.voice_enrolling > 0 {
                            if is_tr {
                                format!("🎙 Kayıt {}/3: 'Memo' de...", self.voice_enrolling)
                            } else {
                                format!("🎙 Rec {}/3: Say 'Memo'...", self.voice_enrolling)
                            }
                        } else if self.settings.voice_wake_enabled {
                            tr(is_tr, "🎙 Voice Wake: ON", "🎙 Sesle Aç: Açık").to_string()
                        } else {
                            tr(is_tr, "🎙 Voice Wake: OFF", "🎙 Sesle Aç: Kapalı").to_string()
                        };
                        if ui.button(voice_lbl).clicked() {
                            if !self.settings.voice_wake_enabled {
                                if has_prof {
                                    self.settings.voice_wake_enabled = true;
                                    let _ = self.settings.save();
                                    let tx_v = self.wake_tx.clone();
                                    let ctx_v = ctx.clone();
                                    start_voice_listener_cb(
                                        self.settings.voice_sensitivity,
                                        move |ev| {
                                            if let VoiceNotify::Wake = ev {
                                                let _ = tx_v.send(WakeEvent::VoiceWake);
                                                ctx_v.request_repaint();
                                            }
                                        },
                                    );
                                } else {
                                    self.voice_enrolling = 1;
                                    let tx_v = self.wake_tx.clone();
                                    let ctx_v = ctx.clone();
                                    start_voice_enrollment_cb(
                                        self.settings.voice_sensitivity,
                                        move |ev| {
                                            if let VoiceNotify::EnrollStep(s) = ev {
                                                let _ = tx_v.send(WakeEvent::VoiceEnroll(s));
                                                ctx_v.request_repaint();
                                            }
                                        },
                                    );
                                }
                            } else {
                                self.settings.voice_wake_enabled = false;
                                let _ = self.settings.save();
                                stop_voice_listener();
                            }
                        }
                        let enroll_lbl = if has_prof {
                            tr(is_tr, "Re-record", "Yeniden Kaydet")
                        } else {
                            tr(is_tr, "Record 3× 'Memo'", "3× 'Memo' Kaydet")
                        };
                        if ui.button(enroll_lbl).clicked() {
                            self.voice_enrolling = 1;
                            let tx_v = self.wake_tx.clone();
                            let ctx_v = ctx.clone();
                            start_voice_enrollment_cb(
                                self.settings.voice_sensitivity,
                                move |ev| {
                                    if let VoiceNotify::EnrollStep(s) = ev {
                                        let _ = tx_v.send(WakeEvent::VoiceEnroll(s));
                                        ctx_v.request_repaint();
                                    }
                                },
                            );
                        }
                        let sens_lbl = match self.settings.voice_sensitivity {
                            0 => tr(is_tr, "Range: Close", "Mesafe: Yakın"),
                            2 => tr(is_tr, "Range: Wide", "Mesafe: Geniş"),
                            _ => tr(is_tr, "Range: Medium", "Mesafe: Orta"),
                        };
                        if ui.button(sens_lbl).clicked() {
                            self.settings.voice_sensitivity =
                                (self.settings.voice_sensitivity + 1) % 3;
                            let _ = self.settings.save();
                            set_voice_sensitivity(self.settings.voice_sensitivity);
                        }
                        if has_prof && ui.button(tr(is_tr, "Delete", "Sil")).clicked() {
                            self.settings.voice_wake_enabled = false;
                            let _ = self.settings.save();
                            stop_voice_listener();
                            VoiceProfile::delete();
                        }
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(tr(is_tr, "Max unpinned items:", "Maks. kayıt:"));
                        if ui
                            .add(egui::TextEdit::singleline(&mut self.max_items_input).desired_width(70.0))
                            .lost_focus()
                        {
                            if let Ok(v) = self.max_items_input.trim().parse::<usize>() {
                                self.settings.max_items = v.max(50);
                                let _ = self.settings.save();
                                let _ = self
                                    .cmd_tx
                                    .send(ClipboardCmd::UpdateSettings(self.settings.clone()));
                            }
                        }
                        ui.label(tr(is_tr, "Retention (days):", "Saklama (gün):"));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.retention_days_input)
                                    .desired_width(50.0),
                            )
                            .lost_focus()
                        {
                            if let Ok(v) = self.retention_days_input.trim().parse::<u32>() {
                                self.settings.retention_days = v;
                                let _ = self.settings.save();
                                let _ = self
                                    .cmd_tx
                                    .send(ClipboardCmd::UpdateSettings(self.settings.clone()));
                            }
                        }
                    });

                    ui.label(tr(
                        is_tr,
                        "Blacklisted apps (comma-separated):",
                        "Kara listedeki uygulamalar (virgülle ayırın):",
                    ));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.blacklist_input)
                                .desired_width(ui.available_width()),
                        )
                        .lost_focus()
                    {
                        self.settings.blacklisted_apps = self
                            .blacklist_input
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        let _ = self.settings.save();
                        let _ = self
                            .cmd_tx
                            .send(ClipboardCmd::UpdateSettings(self.settings.clone()));
                    }

                    ui.separator();
                    // Optional Personal Voice Wake-Word ("Memo")
                    ui.horizontal(|ui| {
                        let has_prof = has_voice_profile();
                        let voice_lbl = if self.voice_enrolling > 0 {
                            if is_tr {
                                format!("🎙 Kayıt {}/3: 'Memo' de...", self.voice_enrolling)
                            } else {
                                format!("🎙 Rec {}/3: Say 'Memo'...", self.voice_enrolling)
                            }
                        } else if self.settings.voice_wake_enabled {
                            tr(is_tr, "🎙 Voice Wake: ON", "🎙 Sesle Aç: Açık").to_string()
                        } else {
                            tr(is_tr, "🎙 Voice Wake: OFF", "🎙 Sesle Aç: Kapalı").to_string()
                        };
                        if ui.button(voice_lbl).clicked() {
                            if !self.settings.voice_wake_enabled {
                                if has_prof {
                                    self.settings.voice_wake_enabled = true;
                                    let _ = self.settings.save();
                                    let tx_v = self.wake_tx.clone();
                                    let ctx_v = ctx.clone();
                                    start_voice_listener_cb(
                                        self.settings.voice_sensitivity,
                                        move |ev| {
                                            if let VoiceNotify::Wake = ev {
                                                let _ = tx_v.send(WakeEvent::VoiceWake);
                                                ctx_v.request_repaint();
                                            }
                                        },
                                    );
                                } else {
                                    self.voice_enrolling = 1;
                                    let tx_v = self.wake_tx.clone();
                                    let ctx_v = ctx.clone();
                                    start_voice_enrollment_cb(
                                        self.settings.voice_sensitivity,
                                        move |ev| {
                                            if let VoiceNotify::EnrollStep(s) = ev {
                                                let _ = tx_v.send(WakeEvent::VoiceEnroll(s));
                                                ctx_v.request_repaint();
                                            }
                                        },
                                    );
                                }
                            } else {
                                self.settings.voice_wake_enabled = false;
                                let _ = self.settings.save();
                                stop_voice_listener();
                            }
                        }
                        let enroll_lbl = if has_prof {
                            tr(is_tr, "Re-record", "Yeniden Kaydet")
                        } else {
                            tr(is_tr, "Record 3× 'Memo'", "3× 'Memo' Kaydet")
                        };
                        if ui.button(enroll_lbl).clicked() {
                            self.voice_enrolling = 1;
                            let tx_v = self.wake_tx.clone();
                            let ctx_v = ctx.clone();
                            start_voice_enrollment_cb(
                                self.settings.voice_sensitivity,
                                move |ev| {
                                    if let VoiceNotify::EnrollStep(s) = ev {
                                        let _ = tx_v.send(WakeEvent::VoiceEnroll(s));
                                        ctx_v.request_repaint();
                                    }
                                },
                            );
                        }
                        let sens_lbl = match self.settings.voice_sensitivity {
                            0 => tr(is_tr, "Range: Close", "Mesafe: Yakın"),
                            2 => tr(is_tr, "Range: Wide", "Mesafe: Geniş"),
                            _ => tr(is_tr, "Range: Medium", "Mesafe: Orta"),
                        };
                        if ui.button(sens_lbl).clicked() {
                            self.settings.voice_sensitivity =
                                (self.settings.voice_sensitivity + 1) % 3;
                            let _ = self.settings.save();
                            set_voice_sensitivity(self.settings.voice_sensitivity);
                        }
                        if has_prof && ui.button(tr(is_tr, "Delete", "Sil")).clicked() {
                            self.settings.voice_wake_enabled = false;
                            let _ = self.settings.save();
                            stop_voice_listener();
                            VoiceProfile::delete();
                        }
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .button(tr(
                                is_tr,
                                "🗑 Clear Unpinned History",
                                "🗑 Sabitlenmemiş Geçmişi Temizle",
                            ))
                            .clicked()
                        {
                            if let Ok(removed) = self.db.clear_unpinned() {
                                self.set_status(if is_tr {
                                    format!("{} kayıt temizlendi", removed)
                                } else {
                                    format!("Cleared {} unpinned clips", removed)
                                });
                                self.reload();
                            }
                        }
                        if ui.button(tr(is_tr, "Close", "Kapat")).clicked() {
                            self.show_settings = false;
                        }
                    });
                });
            if !open {
                self.show_settings = false;
            }
        }

        // Left Pane: Clip List
        let mut pending_action: Option<(&'static str, i64, Option<i64>)> = None;

        egui::SidePanel::left("clip_list")
            .default_width(380.0)
            .min_width(270.0)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(pal.bg)
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0)),
            )
            .show(ctx, |ui| {
                if !self.selected_ids.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(if is_tr {
                                format!("{} seçili", self.selected_ids.len())
                            } else {
                                format!("{} selected", self.selected_ids.len())
                            })
                            .strong()
                            .color(pal.text_primary),
                        );
                        if ui
                            .small_button(tr(is_tr, "Merge Paste", "Birleştir Yapıştır"))
                            .clicked()
                        {
                            pending_action = Some(("merge_paste", 0, None));
                        }
                        if ui.small_button(tr(is_tr, "Clear", "Temizle")).clicked() {
                            self.selected_ids.clear();
                        }
                    });
                    ui.separator();
                }

                let mut load_more_clicked = false;
                let is_dark = self.settings.theme.is_dark();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, item) in self.items.iter().enumerate() {
                        let is_selected =
                            idx == self.selected_idx || self.selected_ids.contains(&item.id);
                        let row_id = ui.id().with(("clip_row", item.id));
                        let bg = if is_selected {
                            pal.card_selected
                        } else {
                            pal.card_bg
                        };
                        let border_stroke = if is_selected {
                            egui::Stroke::new(1.5_f32, pal.accent)
                        } else {
                            egui::Stroke::new(1.0_f32, pal.border)
                        };
                        let title_color = if is_selected {
                            pal.selected_text
                        } else {
                            pal.text_primary
                        };
                        let sub_color = if is_selected {
                            pal.selected_subtext
                        } else {
                            pal.text_secondary
                        };

                        let frame_resp = egui::Frame::none()
                            .fill(bg)
                            .stroke(border_stroke)
                            .rounding(8.0)
                            .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (badge_bg, badge_fg) =
                                        kind_badge_colors(item.kind, is_dark);
                                    egui::Frame::none()
                                        .fill(badge_bg)
                                        .rounding(4.0)
                                        .inner_margin(egui::Margin::symmetric(5.0, 1.5))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(
                                                    item.kind.badge_label_lang(is_tr),
                                                )
                                                .size(11.0)
                                                .strong()
                                                .color(badge_fg),
                                            );
                                        });
                                    if item.pinned {
                                        ui.label("📌");
                                    }
                                    if let Some([r, g, b]) = parse_hex_color(&item.content_text) {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(14.0, 14.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            3.0,
                                            egui::Color32::from_rgb(r, g, b),
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            3.0,
                                            egui::Stroke::new(1.0_f32, pal.border),
                                        );
                                    }
                                    let mut title_rt = egui::RichText::new(&item.preview_line)
                                        .size(14.0)
                                        .color(title_color);
                                    if is_selected {
                                        title_rt = title_rt.strong();
                                    }
                                    ui.add(egui::Label::new(title_rt).truncate().selectable(false));
                                });
                                ui.horizontal(|ui| {
                                    let rel = format_relative_time_lang(item.updated_at, is_tr);
                                    let meta = if item.source_app.is_empty() {
                                        rel
                                    } else {
                                        format!("{} · {}", item.source_app, rel)
                                    };
                                    ui.label(
                                        egui::RichText::new(meta)
                                            .size(11.5)
                                            .color(sub_color),
                                    );
                                    if idx < 9 {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!("[{}]", idx + 1))
                                                        .size(11.5)
                                                        .strong()
                                                        .color(sub_color),
                                                );
                                            },
                                        );
                                    }
                                });
                            });

                        let interact =
                            ui.interact(frame_resp.response.rect, row_id, egui::Sense::click());
                        if interact.hovered() && !is_selected {
                            ui.painter().rect_stroke(
                                frame_resp.response.rect,
                                8.0,
                                egui::Stroke::new(1.0_f32, pal.accent),
                            );
                        }
                        ui.add_space(3.0);

                        if interact.double_clicked() {
                            self.selected_idx = idx;
                            pending_action = Some(("paste", item.id, None));
                        } else if interact.clicked() {
                            let mods = ui.input(|i| i.modifiers);
                            if mods.command || mods.ctrl {
                                if self.selected_ids.contains(&item.id) {
                                    self.selected_ids.remove(&item.id);
                                } else {
                                    self.selected_ids.insert(item.id);
                                }
                                self.selected_idx = idx;
                                self.anchor_idx = Some(idx);
                            } else if mods.shift {
                                let start = self.anchor_idx.unwrap_or(self.selected_idx);
                                let (lo, hi) = if start <= idx {
                                    (start, idx)
                                } else {
                                    (idx, start)
                                };
                                self.selected_ids.clear();
                                for j in lo..=hi {
                                    if let Some(it) = self.items.get(j) {
                                        self.selected_ids.insert(it.id);
                                    }
                                }
                                self.selected_idx = idx;
                            } else {
                                self.selected_ids.clear();
                                self.selected_idx = idx;
                                self.anchor_idx = Some(idx);
                                self.editing_clip_id = None;
                            }
                        }

                        interact.context_menu(|ui| {
                            if ui.button(tr(is_tr, "Paste", "Yapıştır")).clicked() {
                                pending_action = Some(("paste_id", item.id, None));
                                ui.close_menu();
                            }
                            if ui
                                .button(tr(is_tr, "Paste Plain Text", "Düz Metin Yapıştır"))
                                .clicked()
                            {
                                pending_action = Some(("paste_plain_id", item.id, None));
                                ui.close_menu();
                            }
                            if ui.button(tr(is_tr, "Copy Only", "Yalnızca Kopyala")).clicked() {
                                pending_action = Some(("copy_id", item.id, None));
                                ui.close_menu();
                            }
                            if ui
                                .button(if item.pinned {
                                    tr(is_tr, "Unpin", "Sabitlemeyi Kaldır")
                                } else {
                                    tr(is_tr, "Pin", "Sabitle")
                                })
                                .clicked()
                            {
                                pending_action = Some(("pin_id", item.id, None));
                                ui.close_menu();
                            }
                            ui.menu_button(tr(is_tr, "Move to Folder", "Klasöre Taşı"), |ui| {
                                if ui.button(tr(is_tr, "(None)", "(Yok)")).clicked() {
                                    pending_action = Some(("folder_id", item.id, None));
                                    ui.close_menu();
                                }
                                for f in &self.folders {
                                    if ui.button(format!("📁 {}", f.name)).clicked() {
                                        pending_action = Some(("folder_id", item.id, Some(f.id)));
                                        ui.close_menu();
                                    }
                                }
                            });
                            if ui.button(tr(is_tr, "Delete", "Sil")).clicked() {
                                pending_action = Some(("delete_id", item.id, None));
                                ui.close_menu();
                            }
                        });
                    }

                    if self.has_more {
                        ui.add_space(6.0);
                        ui.vertical_centered(|ui| {
                            if ui
                                .button(tr(is_tr, "Load more...", "Daha fazla yükle..."))
                                .clicked()
                            {
                                load_more_clicked = true;
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
                if load_more_clicked {
                    self.loaded_limit += 200;
                    self.reload();
                }
            });

        if let Some((act, id, fid)) = pending_action {
            match act {
                "merge_paste" => self.paste_selected_or_merged(ctx, false),
                "paste" => self.paste_selected_or_merged(ctx, false),
                "paste_id" => {
                    if let Some(it) = self.items.iter().find(|x| x.id == id).cloned() {
                        if self.copy_item_to_clipboard(&it, false) {
                            self.finish_paste(ctx);
                        }
                    }
                }
                "paste_plain_id" => {
                    if let Some(it) = self.items.iter().find(|x| x.id == id).cloned() {
                        if self.copy_item_to_clipboard(&it, true) {
                            self.finish_paste(ctx);
                        }
                    }
                }
                "copy_id" => {
                    if let Some(it) = self.items.iter().find(|x| x.id == id).cloned() {
                        if self.copy_item_to_clipboard(&it, false) {
                            self.set_status("Copied to clipboard");
                        }
                    }
                }
                "pin_id" => {
                    let _ = self.db.toggle_pin(id);
                    self.reload();
                }
                "folder_id" => {
                    let _ = self.db.set_clip_folder(id, fid);
                    self.reload();
                }
                "delete_id" => {
                    let _ = self.db.delete_clip(id);
                    self.reload();
                }
                _ => {}
            }
        }

        // Right Pane: Preview & Actions
        self.ensure_preview_cache();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .fill(pal.bg)
                    .inner_margin(egui::Margin::symmetric(14.0, 10.0)),
            )
            .show(ctx, |ui| {
            if let Some((ref msg, _)) = self.status_msg {
                ui.colored_label(pal.accent, egui::RichText::new(msg).strong());
                ui.add_space(4.0);
            }

            if let Some(id) = self.editing_clip_id {
                ui.label(tr(
                    is_tr,
                    "Editing clip (Cmd/Ctrl + S to save, Esc to cancel):",
                    "Kaydı düzenle (Cmd/Ctrl + S kaydet, Esc iptal):",
                ));
                ui.add(
                    egui::TextEdit::multiline(&mut self.edit_buffer)
                        .desired_rows(14)
                        .desired_width(ui.available_width())
                        .code_editor(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr(is_tr, "Save", "Kaydet")).clicked() {
                        let h = sha256_hex(format!("text:{}", self.edit_buffer).as_bytes());
                        let _ = self.db.update_clip_text(id, &self.edit_buffer, &h);
                        self.editing_clip_id = None;
                        self.reload();
                        self.set_status(tr(is_tr, "Clip updated", "Kayıt güncellendi"));
                    }
                    if ui.button(tr(is_tr, "Cancel", "İptal")).clicked() {
                        self.editing_clip_id = None;
                    }
                });
            } else if let Some(item) = self.items.get(self.selected_idx).cloned() {
                let preview_height = (ui.available_height() - 80.0).max(160.0);

                if item.kind == ClipKind::Image {
                    if let Some(ref path) = item.image_path {
                        if let Some(tex) = self.get_or_load_texture(ctx, path) {
                            let tex_size = tex.size_vec2();
                            let max_w = ui.available_width();
                            let scale = (max_w / tex_size.x)
                                .min(preview_height / tex_size.y)
                                .min(1.0);
                            ui.image((tex.id(), tex_size * scale));
                        } else {
                            ui.label(format!(
                                "Image ({}×{}) — {}",
                                item.image_width,
                                item.image_height,
                                tr(is_tr, "file missing", "dosya bulunamadı")
                            ));
                        }
                    }
                } else {
                    if let Some(ref c) = self.cached_preview {
                        if let Some([r, g, b]) = c.hex_color {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(64.0, 28.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    rect,
                                    6.0,
                                    egui::Color32::from_rgb(r, g, b),
                                );
                                ui.label(format!("RGB({}, {}, {})", r, g, b));
                            });
                            ui.add_space(4.0);
                        }
                    }

                    egui::Frame::none()
                        .fill(pal.input_bg)
                        .stroke(egui::Stroke::new(1.0_f32, pal.border))
                        .rounding(8.0)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .max_height(preview_height - 24.0)
                                .show(ui, |ui| {
                                    if let Some(ref c) = self.cached_preview {
                                        if let Some(ref files) = c.file_list {
                                            for f in files {
                                                ui.label(
                                                    egui::RichText::new(f)
                                                        .monospace()
                                                        .size(13.5)
                                                        .color(pal.text_primary),
                                                );
                                            }
                                            return;
                                        }
                                        if let Some(ref pretty) = c.pretty_json {
                                            ui.label(
                                                egui::RichText::new(pretty)
                                                    .monospace()
                                                    .size(13.5)
                                                    .color(pal.text_primary),
                                            );
                                            return;
                                        }
                                    }
                                    ui.label(
                                        egui::RichText::new(&item.content_text)
                                            .monospace()
                                            .size(13.5)
                                            .color(pal.text_primary),
                                    );
                                });
                        });
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(tr(is_tr, "Paste (Enter)", "Yapıştır (Enter)"))
                            .clicked()
                        {
                            self.paste_selected_or_merged(ctx, false);
                        }
                        if item.kind != ClipKind::Image
                            && ui
                                .button(tr(is_tr, "Plain (Shift+Enter)", "Düz Metin (Shift+Enter)"))
                                .clicked()
                        {
                            self.paste_selected_or_merged(ctx, true);
                        }
                        if ui.button(tr(is_tr, "Copy", "Kopyala")).clicked()
                            && self.copy_item_to_clipboard(&item, false)
                        {
                            self.set_status(tr(is_tr, "Copied to clipboard", "Panoya kopyalandı"));
                        }
                        if item.kind == ClipKind::Link
                            && ui.button(tr(is_tr, "🌐 Open", "🌐 Aç")).clicked()
                        {
                            open_url(item.content_text.trim());
                        }
                        if item.kind != ClipKind::Image
                            && item.kind != ClipKind::Files
                            && ui.button(tr(is_tr, "Edit", "Düzenle")).clicked()
                        {
                            self.editing_clip_id = Some(item.id);
                            self.edit_buffer = item.content_text.clone();
                        }
                        if ui
                            .button(if item.pinned {
                                tr(is_tr, "Unpin", "Sabitlemeyi Kaldır")
                            } else {
                                tr(is_tr, "Pin", "Sabitle")
                            })
                            .clicked()
                        {
                            let _ = self.db.toggle_pin(item.id);
                            self.reload();
                        }
                        egui::ComboBox::from_id_salt("move_folder_combo")
                            .selected_text(
                                item.folder_id
                                    .and_then(|fid| self.folders.iter().find(|f| f.id == fid))
                                    .map(|f| format!("📁 {}", f.name))
                                    .unwrap_or_else(|| tr(is_tr, "Folder", "Klasör").to_string()),
                            )
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        item.folder_id.is_none(),
                                        tr(is_tr, "(None)", "(Yok)"),
                                    )
                                    .clicked()
                                {
                                    let _ = self.db.set_clip_folder(item.id, None);
                                    self.reload();
                                }
                                for f in self.folders.clone() {
                                    if ui
                                        .selectable_label(
                                            item.folder_id == Some(f.id),
                                            format!("📁 {}", f.name),
                                        )
                                        .clicked()
                                    {
                                        let _ = self.db.set_clip_folder(item.id, Some(f.id));
                                        self.reload();
                                    }
                                }
                            });
                        if ui.button(tr(is_tr, "Delete", "Sil")).clicked() {
                            let _ = self.db.delete_clip(item.id);
                            self.reload();
                            self.set_status(tr(is_tr, "Clip deleted", "Kayıt silindi"));
                        }
                    });

                    ui.separator();
                    let unknown_app = tr(is_tr, "Unknown app", "Bilinmeyen uygulama");
                    let meta_text = if item.kind == ClipKind::Image {
                        if is_tr {
                            format!(
                                "Tür: {} | {}×{} | Kullanım: {} | {}",
                                item.kind.badge_label_lang(true),
                                item.image_width,
                                item.image_height,
                                item.use_count,
                                if item.source_app.is_empty() {
                                    unknown_app
                                } else {
                                    &item.source_app
                                }
                            )
                        } else {
                            format!(
                                "Type: {} | {}×{} | Uses: {} | {}",
                                item.kind.badge_label_lang(false),
                                item.image_width,
                                item.image_height,
                                item.use_count,
                                if item.source_app.is_empty() {
                                    unknown_app
                                } else {
                                    &item.source_app
                                }
                            )
                        }
                    } else {
                        let rich = match (item.html_data.is_some(), item.rtf_data.is_some()) {
                            (true, true) => " · HTML+RTF",
                            (true, false) => " · HTML",
                            (false, true) => " · RTF",
                            (false, false) => "",
                        };
                        if is_tr {
                            format!(
                                "Tür: {}{} | {} karakter | Kullanım: {} | {}",
                                item.kind.badge_label_lang(true),
                                rich,
                                item.content_text.chars().count(),
                                item.use_count,
                                if item.source_app.is_empty() {
                                    unknown_app
                                } else {
                                    &item.source_app
                                }
                            )
                        } else {
                            format!(
                                "Type: {}{} | {} chars | Uses: {} | {}",
                                item.kind.badge_label_lang(false),
                                rich,
                                item.content_text.chars().count(),
                                item.use_count,
                                if item.source_app.is_empty() {
                                    unknown_app
                                } else {
                                    &item.source_app
                                }
                            )
                        }
                    };
                    ui.label(
                        egui::RichText::new(meta_text)
                            .size(12.0)
                            .color(pal.text_secondary),
                    );
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(tr(
                        is_tr,
                        "Copy something to see it here.",
                        "Burada görmek için bir şey kopyalayın.",
                    ));
                });
            }
        });
    }
}

pub fn run() {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([880.0, 560.0])
        .with_min_inner_size([640.0, 420.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Memo",
        options,
        Box::new(|cc| Ok(Box::new(UnixMemoApp::new(cc)))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_clip(id: i64, text: &str) -> ClipItem {
        ClipItem {
            id,
            kind: ClipKind::Text,
            content_text: text.to_string(),
            preview_line: text.to_string(),
            html_data: None,
            rtf_data: None,
            image_path: None,
            image_width: 0,
            image_height: 0,
            file_paths: None,
            source_app: String::new(),
            content_hash: format!("h{}", id),
            pinned: false,
            folder_id: None,
            use_count: 1,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn test_parse_hex_color() {
        assert_eq!(parse_hex_color("#4F8CFF"), Some([0x4F, 0x8C, 0xFF]));
        assert_eq!(parse_hex_color(" #f0a "), Some([0xFF, 0x00, 0xAA]));
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("4F8CFF"), None);
        assert_eq!(parse_hex_color("#zzzzzz"), None);
    }

    #[test]
    fn test_try_pretty_json() {
        let pretty = try_pretty_json(r#"{"a":1,"b":[2,3]}"#).unwrap();
        assert!(pretty.contains('\n'));
        assert!(pretty.contains("\"a\": 1"));
        assert!(try_pretty_json("not json").is_none());
        assert!(try_pretty_json("{broken").is_none());
    }

    #[test]
    fn test_merge_clip_texts() {
        let a = dummy_clip(1, "first");
        let b = dummy_clip(2, "second");
        assert_eq!(merge_clip_texts(&[&a, &b]), "first\nsecond");
    }

    #[test]
    fn test_format_relative_time() {
        let now = now_unix();
        assert_eq!(format_relative_time(now - 5), "now");
        assert_eq!(format_relative_time(now - 120), "2m");
        assert_eq!(format_relative_time(now - 7200), "2h");
        assert_eq!(format_relative_time(now - 172800), "2d");

        assert_eq!(format_relative_time_lang(now - 5, true), "şimdi");
        assert_eq!(format_relative_time_lang(now - 120, true), "2 dk");
        assert_eq!(ClipKind::Code.badge_label_lang(false), "CODE");
        assert_eq!(ClipKind::Code.badge_label_lang(true), "KOD");
        assert_eq!(ClipKind::Files.badge_label_lang(false), "FILE");
        assert_eq!(ClipKind::Files.badge_label_lang(true), "DOSYA");
    }

    #[test]
    fn test_egui_key_to_vk_mapping() {
        assert_eq!(egui_key_to_vk(egui::Key::V), Some('V' as u32));
        assert_eq!(egui_key_to_vk(egui::Key::Num5), Some('5' as u32));
        assert_eq!(egui_key_to_vk(egui::Key::F12), Some(0x7B));
        assert_eq!(egui_key_to_vk(egui::Key::Space), Some(0x20));
        assert_eq!(egui_key_to_vk(egui::Key::Escape), None);
    }

    #[test]
    fn test_db_rich_text_files_and_clear_unpinned() {
        use crate::db::NewClip;
        let db = Database::open_in_memory().unwrap();
        let fid = db.create_folder("Rich", "#4F8CFF").unwrap();

        let id_rich = db
            .upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: "Hello Rich".into(),
                html_data: Some("<b>Hello Rich</b>".into()),
                rtf_data: Some("{\\rtf1 Hello Rich}".into()),
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "Safari".into(),
                content_hash: "rich1".into(),
            })
            .unwrap();
        db.set_clip_folder(id_rich, Some(fid)).unwrap();

        let id_files = db
            .upsert_clip(NewClip {
                kind: ClipKind::Files,
                content_text: "/tmp/a.txt".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: Some("[\"/tmp/a.txt\"]".into()),
                source_app: "Finder".into(),
                content_hash: "files1".into(),
            })
            .unwrap();

        let rich_items = db.query_clips("Hello", FilterTab::All, 10, 0).unwrap();
        assert_eq!(rich_items.len(), 1);
        assert_eq!(rich_items[0].html_data.as_deref(), Some("<b>Hello Rich</b>"));
        assert_eq!(rich_items[0].rtf_data.as_deref(), Some("{\\rtf1 Hello Rich}"));

        let file_items = db.query_clips("", FilterTab::Files, 10, 0).unwrap();
        assert_eq!(file_items.len(), 1);
        assert_eq!(file_items[0].id, id_files);

        // clear_unpinned deletes ungrouped unpinned (id_files), keeps folder item (id_rich)
        let removed = db.clear_unpinned().unwrap();
        assert_eq!(removed, 1);
        let remaining = db.query_clips("", FilterTab::All, 10, 0).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, id_rich);
    }
}
