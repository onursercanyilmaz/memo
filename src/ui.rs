use crate::clipboard::{
    read_current_clipboard_text, sha256_text, write_clip_to_clipboard,
    write_merged_text_to_clipboard,
};
use crate::config::{
    app_data_dir, apply_autostart, images_dir, HotkeyBinding, QuickPasteModifier, Settings,
    ThemeMode, WindowPositionMode,
};
use crate::db::{
    has_snippet_variables, is_voice_clip, now_unix, web_search_url, ClipItem, ClipKind, Database,
    FilterTab, Folder,
};
use crate::dictate::WM_DICTATE_OPEN;
use crate::i18n::l10n;
use crate::paste::{hide_and_paste, register_global_hotkeys, test_register_hotkey};
use crate::voice::{
    has_voice_profile, set_voice_sensitivity, start_voice_enrollment, start_voice_listener,
    stop_voice_listener, VoiceProfile,
};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_IMMEDIATELY, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetClientRect, GetCursorPos, GetSystemMetrics,
    GetWindowRect, SetForegroundWindow, SetWindowPos, TrackPopupMenu, MF_POPUP, MF_SEPARATOR,
    MF_STRING, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNORMAL,
    TPM_LEFTALIGN, TPM_RIGHTBUTTON, TPM_TOPALIGN,
};

pub const WIN_WIDTH: i32 = 860;
pub const WIN_HEIGHT: i32 = 540;

pub const IDM_CTX_PASTE: usize = 2001;
pub const IDM_CTX_PLAIN: usize = 2002;
pub const IDM_CTX_COPY: usize = 2003;
pub const IDM_CTX_EDIT: usize = 2004;
pub const IDM_CTX_PIN: usize = 2005;
pub const IDM_CTX_DELETE: usize = 2006;
pub const IDM_CTX_CLEAR_FOLDER: usize = 2007;
pub const IDM_CTX_WEB_SEARCH: usize = 2008;
pub const IDM_CTX_FOLDER_BASE: usize = 2100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordTarget {
    ToggleWindow,
    PastePlain,
    CopyOnly,
    PinToggle,
    DeleteItem,
}

#[derive(Debug, Clone)]
struct HitRect {
    rect: D2D_RECT_F,
    action: UiAction,
}

#[derive(Debug, Clone)]
enum UiAction {
    SelectTab(FilterTab),
    SelectItem(usize),
    PasteSelected(bool), // plain_only
    TogglePinSelected,
    DeleteSelected,
    AssignFolder(Option<i64>),
    OpenUrl(String),
    StartEditSelected,
    SaveEdit,
    CancelEdit,
    OpenSettings,
    CloseSettings,
    ToggleTheme,
    StartCreateFolder,
    SaveFolder,
    CancelFolder,
    TogglePinWindow,
    StartRecordKey(RecordTarget),
    CycleQuickMod,
    CycleWindowPos,
    CycleMaxItems,
    CycleRetentionDays,
    ToggleAutostart,
    TogglePaused,
    ExportBackup,
    ImportBackup,
    ClearSearch,
    DeleteFolder(i64),
    ToggleCompactMode,
    ToggleVoiceWake,
    StartVoiceEnroll,
    CycleVoiceSensitivity,
    DeleteVoiceProfile,
    CycleLanguage,
    StartVoiceDictation,
    WebSearchSelected,
}

struct ThemePalette {
    bg: D2D1_COLOR_F,
    surface: D2D1_COLOR_F,
    surface_hover: D2D1_COLOR_F,
    surface_selected: D2D1_COLOR_F,
    border: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    accent_soft: D2D1_COLOR_F,
    text_primary: D2D1_COLOR_F,
    text_secondary: D2D1_COLOR_F,
    pin_color: D2D1_COLOR_F,
    danger: D2D1_COLOR_F,
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn palette(mode: ThemeMode) -> ThemePalette {
    match mode {
        ThemeMode::Dark => ThemePalette {
            bg: rgba(15, 23, 42, 1.0),
            surface: rgba(30, 41, 59, 1.0),
            surface_hover: rgba(41, 55, 78, 1.0),
            surface_selected: rgba(30, 58, 95, 1.0),
            border: rgba(51, 65, 85, 1.0),
            accent: rgba(56, 189, 248, 1.0),
            accent_soft: rgba(56, 189, 248, 0.20),
            text_primary: rgba(248, 250, 252, 1.0),
            text_secondary: rgba(203, 213, 225, 1.0),
            pin_color: rgba(251, 191, 36, 1.0),
            danger: rgba(248, 113, 113, 1.0),
        },
        ThemeMode::Light => ThemePalette {
            bg: rgba(248, 250, 252, 1.0),
            surface: rgba(255, 255, 255, 1.0),
            surface_hover: rgba(241, 245, 249, 1.0),
            surface_selected: rgba(219, 234, 254, 1.0),
            border: rgba(203, 213, 225, 1.0),
            accent: rgba(37, 99, 235, 1.0),
            accent_soft: rgba(37, 99, 235, 0.14),
            text_primary: rgba(15, 23, 42, 1.0),
            text_secondary: rgba(71, 85, 105, 1.0),
            pin_color: rgba(217, 119, 6, 1.0),
            danger: rgba(220, 38, 38, 1.0),
        },
        ThemeMode::Nord => ThemePalette {
            bg: rgba(36, 41, 51, 1.0),
            surface: rgba(46, 52, 64, 1.0),
            surface_hover: rgba(59, 66, 82, 1.0),
            surface_selected: rgba(67, 76, 94, 1.0),
            border: rgba(76, 86, 106, 1.0),
            accent: rgba(136, 192, 208, 1.0),
            accent_soft: rgba(136, 192, 208, 0.20),
            text_primary: rgba(236, 239, 244, 1.0),
            text_secondary: rgba(216, 222, 233, 1.0),
            pin_color: rgba(235, 203, 139, 1.0),
            danger: rgba(191, 97, 106, 1.0),
        },
        ThemeMode::Dracula => ThemePalette {
            bg: rgba(30, 31, 41, 1.0),
            surface: rgba(40, 42, 54, 1.0),
            surface_hover: rgba(52, 55, 70, 1.0),
            surface_selected: rgba(68, 71, 90, 1.0),
            border: rgba(86, 90, 114, 1.0),
            accent: rgba(189, 147, 249, 1.0),
            accent_soft: rgba(189, 147, 249, 0.22),
            text_primary: rgba(248, 248, 242, 1.0),
            text_secondary: rgba(203, 208, 232, 1.0),
            pin_color: rgba(241, 250, 140, 1.0),
            danger: rgba(255, 85, 85, 1.0),
        },
        ThemeMode::Emerald => ThemePalette {
            bg: rgba(15, 25, 22, 1.0),
            surface: rgba(24, 38, 34, 1.0),
            surface_hover: rgba(33, 52, 46, 1.0),
            surface_selected: rgba(28, 69, 58, 1.0),
            border: rgba(45, 74, 65, 1.0),
            accent: rgba(52, 211, 153, 1.0),
            accent_soft: rgba(52, 211, 153, 0.20),
            text_primary: rgba(240, 253, 244, 1.0),
            text_secondary: rgba(187, 222, 205, 1.0),
            pin_color: rgba(251, 191, 36, 1.0),
            danger: rgba(248, 113, 113, 1.0),
        },
        ThemeMode::Amber => ThemePalette {
            bg: rgba(24, 21, 18, 1.0),
            surface: rgba(38, 33, 29, 1.0),
            surface_hover: rgba(52, 45, 39, 1.0),
            surface_selected: rgba(69, 53, 35, 1.0),
            border: rgba(78, 67, 57, 1.0),
            accent: rgba(245, 158, 11, 1.0),
            accent_soft: rgba(245, 158, 11, 0.22),
            text_primary: rgba(250, 250, 249, 1.0),
            text_secondary: rgba(214, 211, 209, 1.0),
            pin_color: rgba(251, 191, 36, 1.0),
            danger: rgba(248, 113, 113, 1.0),
        },
    }
}

struct BrushSet {
    surface: ID2D1SolidColorBrush,
    hover: ID2D1SolidColorBrush,
    sel: ID2D1SolidColorBrush,
    border: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    accent_soft: ID2D1SolidColorBrush,
    text: ID2D1SolidColorBrush,
    muted: ID2D1SolidColorBrush,
    pin: ID2D1SolidColorBrush,
    danger: ID2D1SolidColorBrush,
}

pub struct AppState {
    pub hwnd: HWND,
    pub db: Database,
    pub settings: Settings,
    pub items: Vec<ClipItem>,
    pub folders: Vec<Folder>,
    pub cached_stats: (usize, usize),
    pub selected_idx: usize,
    pub selected_indices: Vec<usize>,
    pub scroll_offset: usize,
    pub search_query: String,
    pub search_cursor: usize,
    pub search_select_all: bool,
    pub active_tab: FilterTab,
    pub prev_foreground: Option<HWND>,
    pub visible: bool,
    pub last_shown: Option<std::time::Instant>,
    pub show_settings: bool,
    pub context_menu_open: bool,
    pub editing_clip_id: Option<i64>,
    pub edit_buffer: String,
    pub edit_cursor: usize,
    pub recording_key: Option<RecordTarget>,
    pub creating_folder: bool,
    pub new_folder_name: String,
    pub status_message: Option<String>,
    // Direct2D / DirectWrite resources
    d2d_factory: ID2D1Factory,
    render_target: Option<ID2D1HwndRenderTarget>,
    brushes: Option<BrushSet>,
    fmt_ui: IDWriteTextFormat,
    fmt_ui_wrap: IDWriteTextFormat,
    fmt_ui_bold: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_mono: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    bitmap_cache: Vec<(String, ID2D1Bitmap)>,
    hit_rects: Vec<HitRect>,
    hover_idx: Option<usize>,
    logical_w: f32,
    logical_h: f32,
    voice_enrolling: u8,
    pub dictating: bool,
    pub dictate_buf: String,
    pub dictate_last_char: Option<std::time::Instant>,
    pub dictate_edit_hwnd: isize,
    pub dictate_idle_ticks: u32,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_text_format(
    dw: &IDWriteFactory,
    font: &str,
    size: f32,
    bold: bool,
    center: bool,
    wrap: bool,
) -> IDWriteTextFormat {
    unsafe {
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let fmt: IDWriteTextFormat = dw
            .CreateTextFormat(
                PCWSTR(to_wide_null(font).as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(to_wide_null("tr-TR").as_ptr()),
            )
            .unwrap();
        let _ = fmt.SetTextAlignment(if center {
            DWRITE_TEXT_ALIGNMENT_CENTER
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        });
        let _ = fmt.SetParagraphAlignment(if center {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        });
        let _ = fmt.SetWordWrapping(if wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        });
        if !wrap {
            if let Ok(trim_sign) = dw.CreateEllipsisTrimmingSign(&fmt) {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trim, &trim_sign);
            }
        }
        fmt
    }
}

pub fn format_relative_time(ts: i64) -> String {
    let diff = (now_unix() - ts).max(0);
    if diff < 60 {
        "şimdi".to_string()
    } else if diff < 3600 {
        format!("{} dk", diff / 60)
    } else if diff < 86_400 {
        format!("{} sa", diff / 3600)
    } else {
        format!("{} gün", diff / 86_400)
    }
}

pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let t = s.trim();
    let hex = t.strip_prefix('#')?;
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some((r, g, b))
    } else if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        Some((r, g, b))
    } else {
        None
    }
}

pub fn try_pretty_json(s: &str) -> Option<String> {
    if s.len() > 32_768 {
        return None;
    }
    let t = s.trim();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(t).ok()?;
    serde_json::to_string_pretty(&val).ok()
}

fn open_url_in_browser(url: &str) {
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(to_wide_null("open").as_ptr()),
            PCWSTR(to_wide_null(url).as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

impl AppState {
    pub fn new(hwnd: HWND, db: Database, settings: Settings) -> Self {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap() };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };

        let fmt_ui = create_text_format(&dwrite_factory, "Segoe UI", 13.5, false, false, false);
        let fmt_ui_wrap =
            create_text_format(&dwrite_factory, "Segoe UI", 13.5, false, false, true);
        let fmt_ui_bold =
            create_text_format(&dwrite_factory, "Segoe UI", 13.5, true, false, false);
        let fmt_small = create_text_format(&dwrite_factory, "Segoe UI", 11.5, false, false, false);
        let fmt_mono = create_text_format(&dwrite_factory, "Consolas", 12.5, false, false, true);
        let fmt_center = create_text_format(&dwrite_factory, "Segoe UI", 12.0, true, true, false);
        let _ = DWRITE_FONT_WEIGHT_BOLD;

        let init_w = settings.window_width.clamp(280, 1600) as f32;
        let init_h = settings.window_height.clamp(220, 1200) as f32;
        let mut state = Self {
            hwnd,
            db,
            settings,
            items: Vec::new(),
            folders: Vec::new(),
            cached_stats: (0, 0),
            selected_idx: 0,
            selected_indices: Vec::new(),
            scroll_offset: 0,
            search_query: String::new(),
            search_cursor: 0,
            search_select_all: false,
            active_tab: FilterTab::All,
            prev_foreground: None,
            visible: false,
            last_shown: None,
            show_settings: false,
            context_menu_open: false,
            editing_clip_id: None,
            edit_buffer: String::new(),
            edit_cursor: 0,
            recording_key: None,
            creating_folder: false,
            new_folder_name: String::new(),
            status_message: None,
            d2d_factory,
            render_target: None,
            brushes: None,
            fmt_ui,
            fmt_ui_wrap,
            fmt_ui_bold,
            fmt_small,
            fmt_mono,
            fmt_center,
            bitmap_cache: Vec::new(),
            hit_rects: Vec::new(),
            hover_idx: None,
            logical_w: init_w,
            logical_h: init_h,
            voice_enrolling: 0,
            dictating: false,
            dictate_buf: String::new(),
            dictate_last_char: None,
            dictate_edit_hwnd: 0,
            dictate_idle_ticks: 0,
        };
        state.apply_dwm_style();
        state.reload_data();
        state
    }

    pub fn apply_dwm_style(&self) {
        unsafe {
            let corner = DWMWCP_ROUND.0;
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let dark: i32 = if self.settings.theme.is_dark() {
                1
            } else {
                0
            };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    pub fn reload_data(&mut self) {
        self.folders = self.db.list_folders().unwrap_or_default();
        self.items = self
            .db
            .query_clips(&self.search_query, self.active_tab, 60, 0)
            .unwrap_or_default();
        self.cached_stats = self.db.stats();
        if self.selected_idx >= self.items.len() {
            self.selected_idx = self.items.len().saturating_sub(1);
        }
        if self.scroll_offset > self.selected_idx {
            self.scroll_offset = self.selected_idx;
        }
    }

    pub fn prepare_show(&mut self, prev_fg: Option<HWND>) -> (i32, i32, i32, i32) {
        self.prev_foreground = prev_fg;
        self.search_query.clear();
        self.search_cursor = 0;
        self.search_select_all = false;
        self.show_settings = false;
        self.editing_clip_id = None;
        self.edit_buffer.clear();
        self.recording_key = None;
        self.creating_folder = false;
        self.selected_idx = 0;
        self.selected_indices.clear();
        self.scroll_offset = 0;
        self.reload_data();
        self.visible = true;
        self.last_shown = Some(std::time::Instant::now());

        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let target_pt = match self.settings.window_pos {
                WindowPositionMode::RememberLast => {
                    if let (Some(lx), Some(ly)) = (self.settings.last_x, self.settings.last_y) {
                        POINT { x: lx + 40, y: ly + 40 }
                    } else {
                        pt
                    }
                }
                _ => pt,
            };
            let hmon = MonitorFromPoint(target_pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (wx, wy, ww, wh) = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let r = mi.rcWork;
                (r.left, r.top, r.right - r.left, r.bottom - r.top)
            } else {
                (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
            };

            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            let lw = self.settings.window_width.clamp(280, 1600);
            let lh = self.settings.window_height.clamp(220, 1200);
            self.logical_w = lw as f32;
            self.logical_h = lh as f32;
            let phys_w = (lw as f32 * scale).round() as i32;
            let phys_h = (lh as f32 * scale).round() as i32;

            let (x, y) = match self.settings.window_pos {
                WindowPositionMode::Center => (
                    wx + (ww - phys_w) / 2,
                    wy + (wh - phys_h) / 2,
                ),
                WindowPositionMode::NearCursor => {
                    let margin = (16.0 * scale).round() as i32;
                    let pad_y = (12.0 * scale).round() as i32;
                    let px = (pt.x - phys_w / 2).clamp(wx + margin, (wx + ww - phys_w - margin).max(wx + margin));
                    let py = (pt.y + pad_y).clamp(wy + margin, (wy + wh - phys_h - margin).max(wy + margin));
                    (px, py)
                }
                WindowPositionMode::RememberLast => {
                    let lx = self.settings.last_x.unwrap_or(wx + (ww - phys_w) / 2);
                    let ly = self.settings.last_y.unwrap_or(wy + (wh - phys_h) / 2);
                    (
                        lx.clamp(wx, (wx + ww - phys_w).max(wx)),
                        ly.clamp(wy, (wy + wh - phys_h).max(wy)),
                    )
                }
            };
            (x, y, phys_w, phys_h)
        }
    }

    pub fn prepare_hide(&mut self) {
        if self.settings.window_pos == WindowPositionMode::RememberLast {
            unsafe {
                let mut rc = RECT::default();
                if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut rc).is_ok()
                {
                    self.settings.last_x = Some(rc.left);
                    self.settings.last_y = Some(rc.top);
                    let _ = self.settings.save();
                }
            }
        }
        self.visible = false;
        self.editing_clip_id = None;
        self.bitmap_cache.clear();
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn toggle_dictation(&mut self) {
        if self.dictating {
            self.finish_dictation();
        } else {
            self.dictating = true;
            self.dictate_buf.clear();
            self.dictate_last_char = None;
            self.dictate_idle_ticks = 0;
            self.creating_folder = false;
            self.editing_clip_id = None;
            self.status_message = Some(match self.settings.language {
                crate::config::UiLanguage::Turkish => {
                    "🎤 Dinleniyor... Konuşun (duraklayınca otomatik kaydedilir, Esc: İptal)".into()
                }
                _ => "🎤 Listening... Speak now (auto-saves after pause, Esc: Cancel)".into(),
            });
            unsafe {
                use windows::Win32::Graphics::Gdi::{CreateFontW, GetStockObject, DEFAULT_GUI_FONT};
                use windows::Win32::System::LibraryLoader::GetModuleHandleW;
                use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
                use windows::Win32::UI::WindowsAndMessaging::{
                    CreateWindowExW, SendMessageW, ES_AUTOHSCROLL, HMENU, WINDOW_STYLE,
                    WM_SETFONT, WS_CHILD, WS_VISIBLE,
                };
                let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
                let scale = dpi / 96.0;
                let show_all = self.logical_w >= 430.0;
                let right_margin = if show_all { 226.0 } else { 142.0 };
                let ex = (44.0 * scale).round() as i32;
                let ey = (22.0 * scale).round() as i32;
                let ew = ((self.logical_w - right_margin - 40.0).max(90.0) * scale).round() as i32;
                let eh = (22.0 * scale).round() as i32;

                let hinst = GetModuleHandleW(None).unwrap();
                let cls = to_wide_null("EDIT");
                let empty = to_wide_null("");
                if let Ok(edit) = CreateWindowExW(
                    Default::default(),
                    PCWSTR(cls.as_ptr()),
                    PCWSTR(empty.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                    ex,
                    ey,
                    ew,
                    eh,
                    self.hwnd,
                    HMENU(3099isize as *mut _),
                    hinst,
                    None,
                ) {
                    let fh = -((14.0 * scale).round() as i32);
                    let font = CreateFontW(
                        fh, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0,
                        PCWSTR(to_wide_null("Segoe UI").as_ptr()),
                    );
                    let f_ptr = if !font.0.is_null() {
                        font.0 as usize
                    } else {
                        GetStockObject(DEFAULT_GUI_FONT).0 as usize
                    };
                    let _ = SendMessageW(edit, WM_SETFONT, windows::Win32::Foundation::WPARAM(f_ptr), windows::Win32::Foundation::LPARAM(1));
                    let _ = SetFocus(edit);
                    self.dictate_edit_hwnd = edit.0 as isize;
                }
                let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(self.hwnd, 42, 350, None);
                let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(self.hwnd, 43, 180, None);
            }
            self.invalidate();
        }
    }

    pub fn finish_dictation(&mut self) {
        let mut text = self.dictate_buf.trim().to_string();
        if self.dictate_edit_hwnd != 0 {
            unsafe {
                use windows::Win32::UI::WindowsAndMessaging::{
                    DestroyWindow, GetWindowTextLengthW, GetWindowTextW,
                };
                let edit = HWND(self.dictate_edit_hwnd as *mut _);
                let len = GetWindowTextLengthW(edit);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let read = GetWindowTextW(edit, &mut buf);
                    let edit_txt = String::from_utf16_lossy(&buf[..read.max(0) as usize])
                        .trim()
                        .to_string();
                    if !edit_txt.is_empty() {
                        text = edit_txt;
                    }
                }
                let _ = DestroyWindow(edit);
            }
            self.dictate_edit_hwnd = 0;
        }
        self.dictating = false;
        self.dictate_buf.clear();
        self.dictate_last_char = None;
        self.dictate_idle_ticks = 0;
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd, 42);
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd, 43);
        }
        if !text.is_empty() {
            self.save_voice_clip(text, false);
        } else {
            self.invalidate();
        }
    }

    pub fn check_dictation_autosave(&mut self) {
        if !self.dictating {
            return;
        }
        if self.dictate_edit_hwnd != 0 {
            unsafe {
                use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};
                let edit = HWND(self.dictate_edit_hwnd as *mut _);
                let len = GetWindowTextLengthW(edit);
                let cur = if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let read = GetWindowTextW(edit, &mut buf);
                    String::from_utf16_lossy(&buf[..read.max(0) as usize])
                        .trim()
                        .to_string()
                } else {
                    String::new()
                };
                if cur.is_empty() {
                    self.dictate_buf.clear();
                    self.dictate_idle_ticks = 0;
                } else if cur != self.dictate_buf {
                    self.dictate_buf = cur;
                    self.dictate_idle_ticks = 0;
                } else {
                    self.dictate_idle_ticks += 1;
                    if self.dictate_idle_ticks >= 5 {
                        self.finish_dictation();
                    }
                }
            }
            return;
        }
        if let Some(last) = self.dictate_last_char {
            if !self.dictate_buf.trim().is_empty()
                && last.elapsed() >= std::time::Duration::from_millis(1800)
            {
                self.finish_dictation();
            }
        }
    }

    pub fn web_search_selected(&self) {
        if let Some(item) = self.items.get(self.selected_idx) {
            let q = item.content_text.trim();
            if !q.is_empty() && item.kind != ClipKind::Image {
                open_url_in_browser(&web_search_url(q));
            }
        }
    }

    pub fn save_voice_clip(&mut self, text: String, open_web: bool) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let hash = sha256_text(&format!("voice:{}", trimmed));
        let clip = crate::db::NewClip {
            kind: ClipKind::Text,
            content_text: trimmed.clone(),
            html_data: None,
            rtf_data: None,
            image_path: None,
            image_width: 0,
            image_height: 0,
            file_paths: None,
            source_app: "🎤 Voice".to_string(),
            content_hash: hash,
        };
        if let Ok(id) = self.db.upsert_clip(clip) {
            if let FilterTab::Folder(fid) = self.active_tab {
                let _ = self.db.set_clip_folder(id, Some(fid));
            }
            self.selected_idx = 0;
            self.scroll_offset = 0;
            self.reload_data();
            self.status_message = Some(l10n(self.settings.language).msg_voice_saved.into());
            self.invalidate();
            if open_web {
                open_url_in_browser(&web_search_url(&trimmed));
            }
        }
    }

    pub fn is_compact(&self) -> bool {
        self.logical_w < 580.0
    }

    pub fn hit_item_at(&self, x: f32, y: f32) -> Option<usize> {
        for h in &self.hit_rects {
            if x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom {
                if let UiAction::SelectItem(idx) = h.action {
                    return Some(idx);
                }
            }
        }
        None
    }

    pub fn add_dropped_files(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        let joined = paths.join("\n");
        let hash = sha256_text(&format!("files:{}", joined));
        let clip = crate::db::NewClip {
            kind: ClipKind::Files,
            content_text: joined.clone(),
            html_data: None,
            rtf_data: None,
            image_path: None,
            image_width: 0,
            image_height: 0,
            file_paths: Some(joined),
            source_app: "Drag&Drop".to_string(),
            content_hash: hash,
        };
        if let Ok(id) = self.db.upsert_clip(clip) {
            if let FilterTab::Folder(fid) = self.active_tab {
                let _ = self.db.set_clip_folder(id, Some(fid));
            }
            self.reload_data();
            self.status_message = Some(format!("{} dosya panoya eklendi.", count));
            self.invalidate();
        }
    }

    pub fn on_voice_enroll_progress(&mut self, step: usize) {
        match step {
            1..=3 => {
                self.voice_enrolling = step as u8;
                self.status_message = Some(format!(
                    "Ses kaydı {}/3: Şimdi mikrofona 'Memo' deyin...",
                    step
                ));
            }
            4 => {
                self.voice_enrolling = 0;
                self.settings.voice_wake_enabled = true;
                let _ = self.settings.save();
                start_voice_listener(self.hwnd, self.settings.voice_sensitivity);
                self.status_message = Some("Kişisel ses profili kaydedildi ve aktif edildi!".into());
            }
            _ => {
                self.voice_enrolling = 0;
                self.status_message = Some("Ses kaydı tamamlanamadı (mikrofonu kontrol edin).".into());
            }
        }
        self.invalidate();
    }

    pub fn current_visible_rows(&self) -> usize {
        let body_top = 96.0f32;
        let body_bottom = (self.logical_h - 36.0f32).max(body_top + 40.0);
        let step = if self.is_compact() {
            36.0f32
        } else if self.logical_h < 400.0 {
            51.0f32
        } else {
            68.0f32
        };
        ((body_bottom - body_top) / step).floor().max(1.0) as usize
    }

    pub fn save_window_bounds(&mut self) {
        unsafe {
            let mut rc = RECT::default();
            if GetWindowRect(self.hwnd, &mut rc).is_ok() {
                let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
                let scale = dpi / 96.0;
                let lw = ((rc.right - rc.left) as f32 / scale).round() as i32;
                let lh = ((rc.bottom - rc.top) as f32 / scale).round() as i32;
                self.logical_w = lw.clamp(280, 1600) as f32;
                self.logical_h = lh.clamp(220, 1200) as f32;
                self.settings.window_width = lw.clamp(280, 1600);
                self.settings.window_height = lh.clamp(220, 1200);
                self.settings.last_x = Some(rc.left);
                self.settings.last_y = Some(rc.top);
                let _ = self.settings.save();
            }
        }
    }

    pub fn toggle_compact_mode(&mut self) {
        let (target_w, target_h) = if self.is_compact() || self.logical_h < 380.0 {
            (WIN_WIDTH, WIN_HEIGHT)
        } else {
            (380, 420)
        };
        self.settings.window_width = target_w;
        self.settings.window_height = target_h;
        self.logical_w = target_w as f32;
        self.logical_h = target_h as f32;
        let _ = self.settings.save();

        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut rc);
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            let phys_w = (target_w as f32 * scale).round() as i32;
            let phys_h = (target_h as f32 * scale).round() as i32;

            let pt = POINT {
                x: rc.left + 20,
                y: rc.top + 20,
            };
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (wx, wy, ww, wh) = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let r = mi.rcWork;
                (r.left, r.top, r.right - r.left, r.bottom - r.top)
            } else {
                (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
            };
            let nx = rc.left.clamp(wx, (wx + ww - phys_w).max(wx));
            let ny = rc.top.clamp(wy, (wy + wh - phys_h).max(wy));
            let _ = SetWindowPos(
                self.hwnd,
                None,
                nx,
                ny,
                phys_w,
                phys_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.invalidate();
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if let Some(ref rt) = self.render_target {
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U {
                    width: w.max(1),
                    height: h.max(1),
                });
                let sz = rt.GetSize();
                self.logical_w = sz.width;
                self.logical_h = sz.height;
            }
        }
        self.invalidate();
    }

    pub fn on_dpi_changed(&mut self, new_dpi: f32) {
        if let Some(ref rt) = self.render_target {
            unsafe {
                rt.SetDpi(new_dpi, new_dpi);
            }
        }
    }

    fn ensure_render_target(&mut self) {
        if self.render_target.is_some() {
            return;
        }
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            let mut props = D2D1_RENDER_TARGET_PROPERTIES::default();
            props.dpiX = dpi;
            props.dpiY = dpi;
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: (rc.right - rc.left).max(1) as u32,
                    height: (rc.bottom - rc.top).max(1) as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            };
            if let Ok(rt) = self.d2d_factory.CreateHwndRenderTarget(&props, &hwnd_props) {
                self.render_target = Some(rt);
                self.brushes = None;
            }
        }
    }

    fn ensure_brushes(&mut self, rt: &ID2D1RenderTarget) -> bool {
        if self.brushes.is_some() {
            return true;
        }
        let pal = palette(self.settings.theme);
        let tr = l10n(self.settings.language);
        unsafe {
            let (
                Ok(surface),
                Ok(hover),
                Ok(sel),
                Ok(border),
                Ok(accent),
                Ok(accent_soft),
                Ok(text),
                Ok(muted),
                Ok(pin),
                Ok(danger),
            ) = (
                rt.CreateSolidColorBrush(&pal.surface, None),
                rt.CreateSolidColorBrush(&pal.surface_hover, None),
                rt.CreateSolidColorBrush(&pal.surface_selected, None),
                rt.CreateSolidColorBrush(&pal.border, None),
                rt.CreateSolidColorBrush(&pal.accent, None),
                rt.CreateSolidColorBrush(&pal.accent_soft, None),
                rt.CreateSolidColorBrush(&pal.text_primary, None),
                rt.CreateSolidColorBrush(&pal.text_secondary, None),
                rt.CreateSolidColorBrush(&pal.pin_color, None),
                rt.CreateSolidColorBrush(&pal.danger, None),
            )
            else {
                return false;
            };
            self.brushes = Some(BrushSet {
                surface,
                hover,
                sel,
                border,
                accent,
                accent_soft,
                text,
                muted,
                pin,
                danger,
            });
            true
        }
    }

    fn get_or_load_bitmap(&mut self, path: &str) -> Option<ID2D1Bitmap> {
        if let Some((_, bmp)) = self.bitmap_cache.iter().find(|(p, _)| p == path) {
            return Some(bmp.clone());
        }
        let rt = self.render_target.as_ref()?;
        let img = image::open(path).ok()?;
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut bgra = rgba.into_raw();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe {
            let bmp = rt
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(bgra.as_ptr() as *const _),
                    w * 4,
                    &props,
                )
                .ok()?;
            if self.bitmap_cache.len() >= 8 {
                self.bitmap_cache.remove(0);
            }
            self.bitmap_cache.push((path.to_string(), bmp.clone()));
            Some(bmp)
        }
    }

    pub fn paste_index(&mut self, idx: usize, plain_only: bool) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        if write_clip_to_clipboard(self.hwnd, &item, plain_only) {
            let _ = self.db.touch_clip(item.id);
            let keep_open = self.settings.pin_window;
            if !keep_open {
                self.prepare_hide();
            } else {
                self.reload_data();
                self.invalidate();
            }
            hide_and_paste(self.hwnd, self.prev_foreground, keep_open);
        }
    }

    pub fn paste_selected_or_merged(&mut self, plain_only: bool) {
        if self.selected_indices.len() > 1 {
            let mut indices = self.selected_indices.clone();
            indices.sort_unstable();
            indices.dedup();
            let mut parts = Vec::new();
            for i in indices {
                if let Some(it) = self.items.get(i) {
                    if !it.content_text.is_empty() {
                        parts.push(it.content_text.clone());
                    }
                }
            }
            let merged = parts.join("\n");
            if write_merged_text_to_clipboard(self.hwnd, &merged) {
                let keep_open = self.settings.pin_window;
                if !keep_open {
                    self.prepare_hide();
                }
                hide_and_paste(self.hwnd, self.prev_foreground, keep_open);
            }
        } else {
            self.paste_index(self.selected_idx, plain_only);
        }
    }

    pub fn start_edit_selected(&mut self) {
        if let Some(item) = self.items.get(self.selected_idx) {
            if item.kind != ClipKind::Image && item.kind != ClipKind::Files {
                self.editing_clip_id = Some(item.id);
                self.edit_buffer = item.content_text.clone();
                self.edit_cursor = self.edit_buffer.chars().count();
                self.invalidate();
            }
        }
    }

    pub fn save_edit(&mut self) {
        if let Some(id) = self.editing_clip_id.take() {
            let hash = sha256_text(&self.edit_buffer);
            let _ = self.db.update_clip_text(id, &self.edit_buffer, &hash);
            self.edit_buffer.clear();
            self.reload_data();
            self.status_message = Some("Öğe güncellendi.".into());
            self.invalidate();
        }
    }

    pub fn cancel_edit(&mut self) {
        self.editing_clip_id = None;
        self.edit_buffer.clear();
        self.invalidate();
    }

    pub fn prepare_right_click(&mut self, x: f32, y: f32) -> bool {
        if self.show_settings {
            return false;
        }
        for h in &self.hit_rects {
            if x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom {
                if let UiAction::SelectItem(idx) = h.action {
                    self.selected_idx = idx;
                    if !self.selected_indices.contains(&idx) {
                        self.selected_indices = vec![idx];
                    }
                    self.context_menu_open = true;
                    self.invalidate();
                    return true;
                }
            }
        }
        false
    }

    pub fn show_item_context_menu(&self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let tr = l10n(self.settings.language);
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_PASTE, PCWSTR(to_wide_null(tr.ctx_paste).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_PLAIN, PCWSTR(to_wide_null(tr.ctx_plain).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_COPY, PCWSTR(to_wide_null(tr.ctx_copy).as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_EDIT, PCWSTR(to_wide_null(tr.ctx_edit).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_WEB_SEARCH, PCWSTR(to_wide_null(tr.ctx_web_search).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_PIN, PCWSTR(to_wide_null(tr.ctx_pin).as_ptr()));

            if !self.folders.is_empty() {
                if let Ok(sub) = CreatePopupMenu() {
                    for (i, f) in self.folders.iter().enumerate() {
                        let _ = AppendMenuW(
                            sub,
                            MF_STRING,
                            IDM_CTX_FOLDER_BASE + i,
                            PCWSTR(to_wide_null(&format!("📁 {}", f.name)).as_ptr()),
                        );
                    }
                    let _ = AppendMenuW(sub, MF_SEPARATOR, 0, PCWSTR::null());
                    let _ = AppendMenuW(
                        sub,
                        MF_STRING,
                        IDM_CTX_CLEAR_FOLDER,
                        PCWSTR(to_wide_null(tr.ctx_clear_folder).as_ptr()),
                    );
                    let _ = AppendMenuW(
                        menu,
                        MF_POPUP,
                        sub.0 as usize,
                        PCWSTR(to_wide_null(tr.ctx_move_folder).as_ptr()),
                    );
                }
            }

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, IDM_CTX_DELETE, PCWSTR(to_wide_null(tr.ctx_delete).as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }

    pub fn handle_context_command(&mut self, cmd: usize) {
        match cmd {
            IDM_CTX_PASTE => self.paste_selected_or_merged(false),
            IDM_CTX_PLAIN => self.paste_selected_or_merged(true),
            IDM_CTX_COPY => self.copy_selected_only(),
            IDM_CTX_EDIT => self.start_edit_selected(),
            IDM_CTX_WEB_SEARCH => self.web_search_selected(),
            IDM_CTX_PIN => self.toggle_pin_selected(),
            IDM_CTX_DELETE => self.delete_selected(),
            IDM_CTX_CLEAR_FOLDER => {
                if let Some(item) = self.items.get(self.selected_idx) {
                    let _ = self.db.set_clip_folder(item.id, None);
                    self.reload_data();
                    self.invalidate();
                }
            }
            c if c >= IDM_CTX_FOLDER_BASE => {
                let idx = c - IDM_CTX_FOLDER_BASE;
                if let (Some(item), Some(folder)) = (self.items.get(self.selected_idx), self.folders.get(idx)) {
                    let _ = self.db.set_clip_folder(item.id, Some(folder.id));
                    self.reload_data();
                    self.invalidate();
                }
            }
            _ => {}
        }
    }

    pub fn copy_selected_only(&mut self) {
        let Some(item) = self.items.get(self.selected_idx).cloned() else {
            return;
        };
        if write_clip_to_clipboard(self.hwnd, &item, false) {
            self.status_message = Some("Panoya kopyalandı".to_string());
            self.invalidate();
        }
    }

    pub fn toggle_pin_selected(&mut self) {
        if let Some(item) = self.items.get(self.selected_idx) {
            let id = item.id;
            let _ = self.db.toggle_pin(id);
            self.reload_data();
            self.invalidate();
        }
    }

    pub fn delete_selected(&mut self) {
        if let Some(item) = self.items.get(self.selected_idx) {
            let id = item.id;
            let _ = self.db.delete_clip(id);
            self.reload_data();
            self.invalidate();
        }
    }

    pub fn on_mouse_wheel(&mut self, delta: i16) {
        if self.show_settings || self.items.is_empty() {
            return;
        }
        let step = if delta > 0 { -2isize } else { 2isize };
        let max_off = self.items.len().saturating_sub(6);
        self.scroll_offset = (self.scroll_offset as isize + step).clamp(0, max_off as isize) as usize;
        self.invalidate();
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        let mut new_hover = None;
        for h in &self.hit_rects {
            if x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom {
                if let UiAction::SelectItem(idx) = h.action {
                    new_hover = Some(idx);
                    break;
                }
            }
        }
        if new_hover != self.hover_idx {
            self.hover_idx = new_hover;
            self.invalidate();
        }
    }

    pub fn on_click(&mut self, x: f32, y: f32, double_click: bool) -> bool {
        let mut clicked: Option<UiAction> = None;
        for h in &self.hit_rects {
            if x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom {
                clicked = Some(h.action.clone());
                break;
            }
        }
        if let Some(action) = clicked {
            match action {
                UiAction::SelectTab(tab) => {
                    self.active_tab = tab;
                    self.selected_idx = 0;
                    self.selected_indices.clear();
                    self.scroll_offset = 0;
                    self.editing_clip_id = None;
                    self.reload_data();
                    self.invalidate();
                }
                UiAction::SelectItem(idx) => {
                    let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                    let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
                    self.editing_clip_id = None;
                    if ctrl {
                        if let Some(pos) = self.selected_indices.iter().position(|&x| x == idx) {
                            if self.selected_indices.len() > 1 {
                                self.selected_indices.remove(pos);
                            }
                        } else {
                            self.selected_indices.push(idx);
                        }
                        self.selected_idx = idx;
                    } else if shift {
                        let start = self.selected_idx.min(idx);
                        let end = self.selected_idx.max(idx);
                        self.selected_indices = (start..=end).collect();
                    } else {
                        self.selected_idx = idx;
                        self.selected_indices = vec![idx];
                    }
                    if (double_click || self.is_compact()) && !ctrl && !shift {
                        self.paste_index(idx, false);
                    } else {
                        self.invalidate();
                    }
                }
                UiAction::PasteSelected(plain) => self.paste_selected_or_merged(plain),
                UiAction::OpenUrl(url) => open_url_in_browser(&url),
                UiAction::StartEditSelected => self.start_edit_selected(),
                UiAction::SaveEdit => self.save_edit(),
                UiAction::CancelEdit => self.cancel_edit(),
                UiAction::TogglePinSelected => self.toggle_pin_selected(),
                UiAction::DeleteSelected => self.delete_selected(),
                UiAction::AssignFolder(fid) => {
                    if let Some(item) = self.items.get(self.selected_idx) {
                        let _ = self.db.set_clip_folder(item.id, fid);
                        self.reload_data();
                        self.invalidate();
                    }
                }
                UiAction::OpenSettings => {
                    self.show_settings = true;
                    self.recording_key = None;
                    self.invalidate();
                }
                UiAction::CloseSettings => {
                    self.show_settings = false;
                    self.recording_key = None;
                    self.invalidate();
                }
                UiAction::ToggleTheme => {
                    self.settings.theme = self.settings.theme.next();
                    self.brushes = None;
                    let _ = self.settings.save();
                    self.apply_dwm_style();
                    self.invalidate();
                }
                UiAction::StartCreateFolder => {
                    self.creating_folder = true;
                    self.new_folder_name.clear();
                    self.invalidate();
                }
                UiAction::SaveFolder => {
                    let name = self.new_folder_name.trim().to_string();
                    if !name.is_empty() {
                        if let Ok(fid) = self.db.create_folder(&name, "#4F8CFF") {
                            self.active_tab = FilterTab::Folder(fid);
                        }
                        self.reload_data();
                    }
                    self.creating_folder = false;
                    self.new_folder_name.clear();
                    self.invalidate();
                }
                UiAction::CancelFolder => {
                    self.creating_folder = false;
                    self.new_folder_name.clear();
                    self.invalidate();
                }
                UiAction::TogglePinWindow => {
                    self.settings.pin_window = !self.settings.pin_window;
                    let _ = self.settings.save();
                    self.status_message = Some(if self.settings.pin_window {
                        "Pencere sabitlendi (üzerinde kalır).".into()
                    } else {
                        "Pencere sabitlemesi kapatıldı.".into()
                    });
                    self.invalidate();
                }
                UiAction::ToggleCompactMode => {
                    self.toggle_compact_mode();
                }
                UiAction::ToggleVoiceWake => {
                    if !self.settings.voice_wake_enabled {
                        if has_voice_profile() {
                            self.settings.voice_wake_enabled = true;
                            let _ = self.settings.save();
                            start_voice_listener(self.hwnd, self.settings.voice_sensitivity);
                            self.status_message = Some("Sesle açma ('Memo') aktif edildi.".into());
                        } else {
                            self.voice_enrolling = 1;
                            self.status_message =
                                Some("Ses kaydı 1/3: Şimdi mikrofona 'Memo' deyin...".into());
                            start_voice_enrollment(self.hwnd, self.settings.voice_sensitivity);
                        }
                    } else {
                        self.settings.voice_wake_enabled = false;
                        let _ = self.settings.save();
                        stop_voice_listener();
                        self.status_message = Some("Sesle açma kapatıldı.".into());
                    }
                    self.invalidate();
                }
                UiAction::StartVoiceEnroll => {
                    self.voice_enrolling = 1;
                    self.status_message =
                        Some("Ses kaydı 1/3: Şimdi mikrofona 'Memo' deyin...".into());
                    start_voice_enrollment(self.hwnd, self.settings.voice_sensitivity);
                    self.invalidate();
                }
                UiAction::CycleVoiceSensitivity => {
                    self.settings.voice_sensitivity = (self.settings.voice_sensitivity + 1) % 3;
                    let _ = self.settings.save();
                    set_voice_sensitivity(self.settings.voice_sensitivity);
                    self.invalidate();
                }
                UiAction::DeleteVoiceProfile => {
                    self.settings.voice_wake_enabled = false;
                    let _ = self.settings.save();
                    stop_voice_listener();
                    VoiceProfile::delete();
                    self.status_message = Some(l10n(self.settings.language).msg_voice_deleted.into());
                    self.invalidate();
                }
                UiAction::CycleLanguage => {
                    self.settings.language = self.settings.language.next();
                    let _ = self.settings.save();
                    self.invalidate();
                }
                UiAction::StartVoiceDictation => {
                    self.toggle_dictation();
                }
                UiAction::WebSearchSelected => {
                    self.web_search_selected();
                }
                UiAction::StartRecordKey(target) => {
                    self.recording_key = Some(target);
                    self.invalidate();
                }
                UiAction::CycleQuickMod => {
                    self.settings.keybindings.quick_paste_modifier =
                        match self.settings.keybindings.quick_paste_modifier {
                            QuickPasteModifier::Alt => QuickPasteModifier::Ctrl,
                            QuickPasteModifier::Ctrl => QuickPasteModifier::Alt,
                        };
                    let _ = self.settings.save();
                    self.invalidate();
                }
                UiAction::CycleWindowPos => {
                    self.settings.window_pos = match self.settings.window_pos {
                        WindowPositionMode::Center => WindowPositionMode::NearCursor,
                        WindowPositionMode::NearCursor => WindowPositionMode::RememberLast,
                        WindowPositionMode::RememberLast => WindowPositionMode::Center,
                    };
                    let _ = self.settings.save();
                    self.invalidate();
                }
                UiAction::CycleMaxItems => {
                    self.settings.max_items = match self.settings.max_items {
                        500 => 2000,
                        2000 => 5000,
                        5000 => 10000,
                        _ => 500,
                    };
                    let _ = self.settings.save();
                    let _ = self.db.enforce_retention(
                        self.settings.max_items,
                        self.settings.retention_days,
                        Some(&images_dir()),
                    );
                    self.invalidate();
                }
                UiAction::CycleRetentionDays => {
                    self.settings.retention_days = match self.settings.retention_days {
                        7 => 30,
                        30 => 90,
                        90 => 0,
                        _ => 7,
                    };
                    let _ = self.settings.save();
                    let _ = self.db.enforce_retention(
                        self.settings.max_items,
                        self.settings.retention_days,
                        Some(&images_dir()),
                    );
                    self.invalidate();
                }
                UiAction::ToggleAutostart => {
                    self.settings.autostart = !self.settings.autostart;
                    apply_autostart(self.settings.autostart);
                    let _ = self.settings.save();
                    self.invalidate();
                }
                UiAction::TogglePaused => {
                    self.settings.paused = !self.settings.paused;
                    let _ = self.settings.save();
                    self.invalidate();
                }
                UiAction::ExportBackup => {
                    let path = app_data_dir().join("memo_backup.json");
                    match self.db.export_backup() {
                        Ok(json) => {
                            if std::fs::write(&path, json).is_ok() {
                                self.status_message = Some("Yedek kaydedildi: memo_backup.json".into());
                            } else {
                                self.status_message = Some("Yedek dosyası yazılamadı.".into());
                            }
                        }
                        Err(_) => {
                            self.status_message = Some("Yedek oluşturulamadı.".into());
                        }
                    }
                    self.invalidate();
                }
                UiAction::ImportBackup => {
                    let path = app_data_dir().join("memo_backup.json");
                    match std::fs::read_to_string(&path) {
                        Ok(json) => match self.db.import_backup(&json) {
                            Ok(n) => {
                                self.reload_data();
                                self.status_message = Some(format!("{} öğe yedekten yüklendi.", n));
                            }
                            Err(_) => {
                                self.status_message = Some("Yedek dosyası okunamadı.".into());
                            }
                        },
                        Err(_) => {
                            self.status_message = Some("memo_backup.json bulunamadı.".into());
                        }
                    }
                    self.invalidate();
                }
                UiAction::ClearSearch => {
                    self.search_query.clear();
                    self.reload_data();
                    self.invalidate();
                }
                UiAction::DeleteFolder(fid) => {
                    let _ = self.db.delete_folder(fid);
                    if self.active_tab == FilterTab::Folder(fid) {
                        self.active_tab = FilterTab::All;
                    }
                    self.reload_data();
                    self.invalidate();
                }
            }
        } else if y < 56.0 && !double_click {
            // Caller will initiate drag after dropping AppState borrow
            return true;
        }
        false
    }

    pub fn on_key_down(&mut self, vk: u32) -> bool {
        let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
        let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
        let alt = unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
        let win = unsafe {
            ((GetKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0)
                || ((GetKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0)
        };

        // 1. Keybinding recorder mode in Settings
        if let Some(target) = self.recording_key {
            // Ignore standalone modifier key presses
            if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
                return true;
            }
            if vk == 0x1B && !ctrl && !shift && !alt && !win {
                self.recording_key = None;
                self.invalidate();
                return true;
            }
            let binding = HotkeyBinding::new(ctrl, shift, alt, win, vk);
            match target {
                RecordTarget::ToggleWindow => {
                    let is_fn_or_special = (0x70..=0x7B).contains(&vk) || matches!(vk, 0x13 | 0x2D);
                    if !ctrl && !shift && !alt && !win && !is_fn_or_special {
                        self.status_message = Some(
                            "Global kısayol için Ctrl/Shift/Alt/Win kombinasyonu veya F1..F12 seçin."
                                .into(),
                        );
                        self.invalidate();
                        return true;
                    }
                    if test_register_hotkey(self.hwnd, &binding) {
                        self.settings.keybindings.toggle_window = binding;
                        let _ = register_global_hotkeys(self.hwnd, &self.settings.keybindings);
                        let _ = self.settings.save();
                        self.status_message = Some("Global kısayol güncellendi.".into());
                    } else {
                        self.status_message =
                            Some("Bu kısayol başka bir uygulama tarafından kullanılıyor!".into());
                    }
                }
                RecordTarget::PastePlain => {
                    self.settings.keybindings.paste_plain = binding;
                    let _ = self.settings.save();
                }
                RecordTarget::CopyOnly => {
                    self.settings.keybindings.copy_only = binding;
                    let _ = self.settings.save();
                }
                RecordTarget::PinToggle => {
                    self.settings.keybindings.pin_toggle = binding;
                    let _ = self.settings.save();
                }
                RecordTarget::DeleteItem => {
                    self.settings.keybindings.delete_item = binding;
                    let _ = self.settings.save();
                }
            }
            self.recording_key = None;
            self.invalidate();
            return true;
        }

        // 2. Creating folder inline input
        if self.creating_folder {
            match vk {
                0x1B => {
                    self.creating_folder = false;
                    self.invalidate();
                    return true;
                }
                0x0D => {
                    let name = self.new_folder_name.trim().to_string();
                    if !name.is_empty() {
                        if let Ok(fid) = self.db.create_folder(&name, "#4F8CFF") {
                            self.active_tab = FilterTab::Folder(fid);
                        }
                        self.reload_data();
                    }
                    self.creating_folder = false;
                    self.new_folder_name.clear();
                    self.invalidate();
                    return true;
                }
                0x08 => {
                    self.new_folder_name.pop();
                    self.invalidate();
                    return true;
                }
                _ => return false,
            }
        }

        // 3. Inline clip editing mode
        if self.editing_clip_id.is_some() {
            if ctrl && vk == 'S' as u32 {
                self.save_edit();
                return true;
            }
            if ctrl && vk == 'V' as u32 {
                if let Some(txt) = read_current_clipboard_text(self.hwnd) {
                    let byte_idx = self
                        .edit_buffer
                        .char_indices()
                        .nth(self.edit_cursor)
                        .map(|(i, _)| i)
                        .unwrap_or(self.edit_buffer.len());
                    self.edit_buffer.insert_str(byte_idx, &txt);
                    self.edit_cursor += txt.chars().count();
                    self.invalidate();
                }
                return true;
            }
            match vk {
                0x1B => {
                    self.cancel_edit();
                    return true;
                }
                0x25 => {
                    if self.edit_cursor > 0 {
                        self.edit_cursor -= 1;
                        self.invalidate();
                    }
                    return true;
                }
                0x27 => {
                    if self.edit_cursor < self.edit_buffer.chars().count() {
                        self.edit_cursor += 1;
                        self.invalidate();
                    }
                    return true;
                }
                0x24 => {
                    // Home
                    self.edit_cursor = 0;
                    self.invalidate();
                    return true;
                }
                0x23 => {
                    // End
                    self.edit_cursor = self.edit_buffer.chars().count();
                    self.invalidate();
                    return true;
                }
                0x0D => {
                    let byte_idx = self
                        .edit_buffer
                        .char_indices()
                        .nth(self.edit_cursor)
                        .map(|(i, _)| i)
                        .unwrap_or(self.edit_buffer.len());
                    self.edit_buffer.insert(byte_idx, '\n');
                    self.edit_cursor += 1;
                    self.invalidate();
                    return true;
                }
                0x08 => {
                    if self.edit_cursor > 0 {
                        let mut chars: Vec<char> = self.edit_buffer.chars().collect();
                        chars.remove(self.edit_cursor - 1);
                        self.edit_buffer = chars.into_iter().collect();
                        self.edit_cursor -= 1;
                        self.invalidate();
                    }
                    return true;
                }
                0x2E => {
                    // Delete
                    let mut chars: Vec<char> = self.edit_buffer.chars().collect();
                    if self.edit_cursor < chars.len() {
                        chars.remove(self.edit_cursor);
                        self.edit_buffer = chars.into_iter().collect();
                        self.invalidate();
                    }
                    return true;
                }
                _ => return false,
            }
        }

        // 4. Settings modal open
        if self.show_settings {
            if vk == 0x1B {
                self.show_settings = false;
                self.invalidate();
                return true;
            }
            return false;
        }

        // 4b. Direct in-Memo Voice Dictation mode
        if self.dictating {
            match vk {
                0x1B => {
                    if self.dictate_edit_hwnd != 0 {
                        unsafe {
                            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(
                                self.dictate_edit_hwnd as *mut _,
                            ));
                        }
                        self.dictate_edit_hwnd = 0;
                    }
                    self.dictating = false;
                    self.dictate_buf.clear();
                    self.dictate_last_char = None;
                    self.dictate_idle_ticks = 0;
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd, 42);
                        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd, 43);
                    }
                    self.status_message = None;
                    self.invalidate();
                    return true;
                }
                0x0D => {
                    self.finish_dictation();
                    return true;
                }
                0x08 => {
                    self.dictate_buf.pop();
                    self.dictate_last_char = Some(std::time::Instant::now());
                    self.invalidate();
                    return true;
                }
                _ => return false,
            }
        }

        // 5. Search box Ctrl+A / Ctrl+V / Ctrl+E / Ctrl+G (Web) / Ctrl+M (Voice)
        if ctrl && !shift && !alt {
            if vk == 'G' as u32 {
                self.web_search_selected();
                return true;
            }
            if vk == 'M' as u32 {
                self.toggle_dictation();
                return true;
            }
            if vk == 'A' as u32 && !self.search_query.is_empty() {
                self.search_select_all = true;
                self.invalidate();
                return true;
            }
            if vk == 'V' as u32 {
                if let Some(txt) = read_current_clipboard_text(self.hwnd) {
                    let clean: String = txt.chars().filter(|c| !c.is_control()).take(100).collect();
                    if self.search_select_all {
                        self.search_query = clean;
                        self.search_cursor = self.search_query.chars().count();
                        self.search_select_all = false;
                    } else {
                        let byte_idx = self
                            .search_query
                            .char_indices()
                            .nth(self.search_cursor)
                            .map(|(i, _)| i)
                            .unwrap_or(self.search_query.len());
                        self.search_query.insert_str(byte_idx, &clean);
                        self.search_cursor += clean.chars().count();
                    }
                    self.selected_idx = 0;
                    self.selected_indices.clear();
                    self.scroll_offset = 0;
                    self.reload_data();
                    self.invalidate();
                }
                return true;
            }
            if vk == 'E' as u32 {
                self.start_edit_selected();
                return true;
            }
        }

        // 6. Quick paste 1..9
        let quick_mod_ok = match self.settings.keybindings.quick_paste_modifier {
            QuickPasteModifier::Alt => alt && !ctrl,
            QuickPasteModifier::Ctrl => ctrl && !alt,
        };
        if quick_mod_ok && (0x31..=0x39).contains(&vk) {
            let slot = (vk - 0x31) as usize;
            if slot < self.items.len() {
                self.paste_index(slot, shift);
                return true;
            }
        }

        // 5. Custom in-window keybindings
        let kb = &self.settings.keybindings;
        if kb.paste_plain.matches(ctrl, shift, alt, vk) {
            self.paste_index(self.selected_idx, true);
            return true;
        }
        if kb.copy_only.matches(ctrl, shift, alt, vk) {
            self.copy_selected_only();
            return true;
        }
        if kb.pin_toggle.matches(ctrl, shift, alt, vk) {
            self.toggle_pin_selected();
            return true;
        }
        if kb.delete_item.matches(ctrl, shift, alt, vk) {
            self.delete_selected();
            return true;
        }

        // 6. Standard navigation & search cursor
        match vk {
            0x1B => {
                // Esc
                if !self.search_query.is_empty() {
                    self.search_query.clear();
                    self.search_cursor = 0;
                    self.search_select_all = false;
                    self.reload_data();
                    self.invalidate();
                } else {
                    self.prepare_hide();
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            self.hwnd,
                            windows::Win32::UI::WindowsAndMessaging::WM_APP + 2,
                            windows::Win32::Foundation::WPARAM(0),
                            windows::Win32::Foundation::LPARAM(0),
                        );
                    }
                }
                true
            }
            0x0D => {
                // Enter
                self.paste_selected_or_merged(false);
                true
            }
            0x25 => {
                // Left
                self.search_select_all = false;
                if self.search_cursor > 0 {
                    self.search_cursor -= 1;
                    self.invalidate();
                }
                true
            }
            0x27 => {
                // Right
                self.search_select_all = false;
                let len = self.search_query.chars().count();
                if self.search_cursor < len {
                    self.search_cursor += 1;
                    self.invalidate();
                }
                true
            }
            0x24 => {
                // Home
                self.search_select_all = false;
                self.search_cursor = 0;
                self.invalidate();
                true
            }
            0x23 => {
                // End
                self.search_select_all = false;
                self.search_cursor = self.search_query.chars().count();
                self.invalidate();
                true
            }
            0x26 => {
                // Up
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                    self.selected_indices = vec![self.selected_idx];
                    if self.selected_idx < self.scroll_offset {
                        self.scroll_offset = self.selected_idx;
                    }
                    self.invalidate();
                }
                true
            }
            0x28 => {
                // Down
                if self.selected_idx + 1 < self.items.len() {
                    self.selected_idx += 1;
                    self.selected_indices = vec![self.selected_idx];
                    let visible_rows = self.current_visible_rows();
                    if self.selected_idx >= self.scroll_offset + visible_rows {
                        self.scroll_offset = self.selected_idx + 1 - visible_rows;
                    }
                    self.invalidate();
                }
                true
            }
            0x08 => {
                // Backspace
                if !self.search_query.is_empty() {
                    if self.search_select_all || ctrl {
                        self.search_query.clear();
                        self.search_cursor = 0;
                        self.search_select_all = false;
                    } else if self.search_cursor > 0 {
                        let mut chars: Vec<char> = self.search_query.chars().collect();
                        chars.remove(self.search_cursor - 1);
                        self.search_query = chars.into_iter().collect();
                        self.search_cursor -= 1;
                    }
                    self.selected_idx = 0;
                    self.selected_indices.clear();
                    self.scroll_offset = 0;
                    self.reload_data();
                    self.invalidate();
                }
                true
            }
            _ => false,
        }
    }

    pub fn on_char(&mut self, ch: char) {
        if self.recording_key.is_some() || self.show_settings {
            return;
        }
        if ch.is_control() {
            return;
        }
        if self.dictating {
            self.dictate_buf.push(ch);
            self.dictate_last_char = Some(std::time::Instant::now());
            self.invalidate();
            return;
        }
        if self.editing_clip_id.is_some() {
            let byte_idx = self
                .edit_buffer
                .char_indices()
                .nth(self.edit_cursor)
                .map(|(i, _)| i)
                .unwrap_or(self.edit_buffer.len());
            self.edit_buffer.insert(byte_idx, ch);
            self.edit_cursor += 1;
            self.invalidate();
            return;
        }
        if self.creating_folder {
            if self.new_folder_name.chars().count() < 24 {
                self.new_folder_name.push(ch);
                self.invalidate();
            }
            return;
        }
        if self.search_select_all {
            self.search_query.clear();
            self.search_cursor = 0;
            self.search_select_all = false;
        }
        let byte_idx = self
            .search_query
            .char_indices()
            .nth(self.search_cursor)
            .map(|(i, _)| i)
            .unwrap_or(self.search_query.len());
        self.search_query.insert(byte_idx, ch);
        self.search_cursor += 1;
        self.selected_idx = 0;
        self.selected_indices.clear();
        self.scroll_offset = 0;
        self.reload_data();
        self.invalidate();
    }

    pub fn render(&mut self) {
        self.ensure_render_target();
        let selected_img = self
            .items
            .get(self.selected_idx)
            .and_then(|it| it.image_path.clone());
        let preview_bmp = selected_img.as_deref().and_then(|p| self.get_or_load_bitmap(p));

        let Some(hwnd_rt) = self.render_target.clone() else {
            return;
        };
        let Ok(rt) = hwnd_rt.cast::<ID2D1RenderTarget>() else {
            self.render_target = None;
            self.brushes = None;
            return;
        };
        if !self.ensure_brushes(&rt) {
            self.render_target = None;
            return;
        }
        let Some(brushes) = self.brushes.as_ref() else {
            return;
        };
        let b_surface = brushes.surface.clone();
        let b_hover = brushes.hover.clone();
        let b_sel = brushes.sel.clone();
        let b_border = brushes.border.clone();
        let b_accent = brushes.accent.clone();
        let b_accent_soft = brushes.accent_soft.clone();
        let b_text = brushes.text.clone();
        let b_muted = brushes.muted.clone();
        let b_pin = brushes.pin.clone();
        let b_danger = brushes.danger.clone();

        let pal = palette(self.settings.theme);
        let tr = l10n(self.settings.language);
        self.hit_rects.clear();
        let mut hits: Vec<HitRect> = Vec::new();

        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let cw = (rc.right - rc.left).max(1) as u32;
            let ch = (rc.bottom - rc.top).max(1) as u32;
            let px = rt.GetPixelSize();
            if px.width != cw || px.height != ch {
                let _ = hwnd_rt.Resize(&D2D_SIZE_U {
                    width: cw,
                    height: ch,
                });
            }
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            rt.SetDpi(dpi, dpi);

            let rt_size = rt.GetSize();
            let w = rt_size.width;
            let h = rt_size.height;
            self.logical_w = w;
            self.logical_h = h;
            let compact = w < 580.0;
            let show_all_top_btns = w >= 430.0;

            rt.BeginDraw();
            rt.Clear(Some(&pal.bg));

            // Outer border
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 0.5,
                        top: 0.5,
                        right: w - 0.5,
                        bottom: h - 0.5,
                    },
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &b_border,
                1.0,
                None,
            );

            // --- TOP SEARCH BAR ---
            let search_right_margin = if show_all_top_btns { 226.0 } else { 142.0 };
            let search_rect = D2D_RECT_F {
                left: 16.0,
                top: 14.0,
                right: (w - search_right_margin).max(120.0),
                bottom: 50.0,
            };
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: search_rect,
                    radiusX: 8.0,
                    radiusY: 8.0,
                },
                &b_surface,
            );
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: search_rect,
                    radiusX: 8.0,
                    radiusY: 8.0,
                },
                if self.creating_folder || self.dictating { &b_accent } else { &b_border },
                if self.creating_folder || self.dictating { 1.8 } else { 1.0 },
                None,
            );

            let search_label = if self.dictating {
                "🎤".to_string()
            } else if self.creating_folder {
                format!("{} {}|", tr.new_folder_prompt, self.new_folder_name)
            } else if self.search_query.is_empty() {
                if w < 520.0 {
                    tr.search_placeholder_compact.to_string()
                } else {
                    tr.search_placeholder.to_string()
                }
            } else if self.search_select_all {
                format!("[{}]", self.search_query)
            } else {
                let mut out = String::new();
                for (i, ch) in self.search_query.chars().enumerate() {
                    if i == self.search_cursor {
                        out.push('|');
                    }
                    out.push(ch);
                }
                if self.search_cursor >= self.search_query.chars().count() {
                    out.push('|');
                }
                out
            };
            if self.search_select_all && !self.search_query.is_empty() && !self.creating_folder {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: search_rect.left + 10.0,
                            top: search_rect.top + 6.0,
                            right: search_rect.right - 34.0,
                            bottom: search_rect.bottom - 6.0,
                        },
                        radiusX: 4.0,
                        radiusY: 4.0,
                    },
                    &b_accent_soft,
                );
            }
            let search_brush = if self.search_query.is_empty() && !self.creating_folder {
                &b_muted
            } else {
                &b_text
            };
            let text_right = if self.creating_folder {
                search_rect.right - 142.0
            } else {
                search_rect.right - 36.0
            };
            let sw_text = to_wide(&search_label);
            rt.DrawText(
                &sw_text,
                &self.fmt_ui,
                &D2D_RECT_F {
                    left: search_rect.left + 14.0,
                    top: search_rect.top + 8.0,
                    right: text_right,
                    bottom: search_rect.bottom - 4.0,
                },
                search_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                Default::default(),
            );

            if self.creating_folder {
                let save_r = D2D_RECT_F {
                    left: search_rect.right - 136.0,
                    top: search_rect.top + 5.0,
                    right: search_rect.right - 68.0,
                    bottom: search_rect.bottom - 5.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    save_r,
                    tr.save_enter,
                    &b_accent,
                    &b_accent,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: save_r,
                    action: UiAction::SaveFolder,
                });

                let cancel_r = D2D_RECT_F {
                    left: search_rect.right - 62.0,
                    top: search_rect.top + 5.0,
                    right: search_rect.right - 6.0,
                    bottom: search_rect.bottom - 5.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    cancel_r,
                    tr.cancel,
                    &b_hover,
                    &b_border,
                    &b_muted,
                );
                hits.push(HitRect {
                    rect: cancel_r,
                    action: UiAction::CancelFolder,
                });
            } else if !self.search_query.is_empty() {
                let clr_rect = D2D_RECT_F {
                    left: search_rect.right - 30.0,
                    top: search_rect.top + 6.0,
                    right: search_rect.right - 6.0,
                    bottom: search_rect.bottom - 6.0,
                };
                rt.DrawText(
                    &to_wide("×"),
                    &self.fmt_center,
                    &clr_rect,
                    &b_muted,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
                hits.push(HitRect {
                    rect: clr_rect,
                    action: UiAction::ClearSearch,
                });
            }

            // Voice Dictation (Speech-to-Text) button
            let mic_btn_left = if show_all_top_btns { w - 220.0 } else { w - 136.0 };
            let mic_rect = D2D_RECT_F {
                left: mic_btn_left,
                top: 14.0,
                right: mic_btn_left + 36.0,
                bottom: 50.0,
            };
            Self::draw_pill(
                &rt,
                &self.fmt_center,
                mic_rect,
                "🎤",
                if self.dictating { &b_accent_soft } else { &b_surface },
                if self.dictating { &b_accent } else { &b_border },
                if self.dictating { &b_accent } else { &b_pin },
            );
            hits.push(HitRect {
                rect: mic_rect,
                action: UiAction::StartVoiceDictation,
            });

            // Compact / Expand toggle button
            let compact_btn_left = if show_all_top_btns { w - 178.0 } else { w - 94.0 };
            let compact_rect = D2D_RECT_F {
                left: compact_btn_left,
                top: 14.0,
                right: compact_btn_left + 36.0,
                bottom: 50.0,
            };
            Self::draw_pill(
                &rt,
                &self.fmt_center,
                compact_rect,
                if compact || h < 380.0 { "⊞" } else { "⊟" },
                if compact { &b_accent_soft } else { &b_surface },
                if compact { &b_accent } else { &b_border },
                if compact { &b_accent } else { &b_text },
            );
            hits.push(HitRect {
                rect: compact_rect,
                action: UiAction::ToggleCompactMode,
            });

            // Pin Window (Always on Top) button
            let pin_btn_left = if show_all_top_btns { w - 136.0 } else { w - 52.0 };
            let pin_win_rect = D2D_RECT_F {
                left: pin_btn_left,
                top: 14.0,
                right: pin_btn_left + 36.0,
                bottom: 50.0,
            };
            Self::draw_pill(
                &rt,
                &self.fmt_center,
                pin_win_rect,
                "📌",
                if self.settings.pin_window {
                    &b_accent_soft
                } else {
                    &b_surface
                },
                if self.settings.pin_window {
                    &b_accent
                } else {
                    &b_border
                },
                if self.settings.pin_window {
                    &b_accent
                } else {
                    &b_muted
                },
            );
            hits.push(HitRect {
                rect: pin_win_rect,
                action: UiAction::TogglePinWindow,
            });

            if show_all_top_btns {
                // Theme button
                let theme_rect = D2D_RECT_F {
                    left: w - 94.0,
                    top: 14.0,
                    right: w - 58.0,
                    bottom: 50.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    theme_rect,
                    if self.settings.theme.is_dark() {
                        "☀"
                    } else {
                        "🌙"
                    },
                    &b_surface,
                    &b_border,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: theme_rect,
                    action: UiAction::ToggleTheme,
                });

                // Settings button
                let gear_rect = D2D_RECT_F {
                    left: w - 52.0,
                    top: 14.0,
                    right: w - 16.0,
                    bottom: 50.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    gear_rect,
                    "⚙",
                    &b_surface,
                    &b_border,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: gear_rect,
                    action: UiAction::OpenSettings,
                });
            }

            // --- FILTER TABS + FOLDERS ---
            let mut tx = 16.0f32;
            let ty = 60.0f32;
            let th = 26.0f32;
            let add_btn_w = if w < 420.0 { 30.0 } else { 74.0 };
            let tabs_max_x = w - 16.0 - add_btn_w - 6.0;
            let base_tabs: [(&str, FilterTab, f32); 6] = if compact {
                [
                    (tr.tab_all, FilterTab::All, 46.0),
                    ("📌", FilterTab::Pinned, 32.0),
                    (tr.tab_text, FilterTab::Text, 46.0),
                    (tr.tab_image, FilterTab::Image, 50.0),
                    (tr.tab_link, FilterTab::Link, 42.0),
                    (tr.tab_files, FilterTab::Files, 48.0),
                ]
            } else {
                [
                    (tr.tab_all, FilterTab::All, 56.0),
                    (tr.tab_pinned, FilterTab::Pinned, 74.0),
                    (tr.tab_text, FilterTab::Text, 58.0),
                    (tr.tab_image, FilterTab::Image, 62.0),
                    (tr.tab_link, FilterTab::Link, 52.0),
                    (tr.tab_files, FilterTab::Files, 58.0),
                ]
            };
            for (label, tab, tw) in base_tabs {
                if tx + tw > tabs_max_x {
                    break;
                }
                let r = D2D_RECT_F {
                    left: tx,
                    top: ty,
                    right: tx + tw,
                    bottom: ty + th,
                };
                let active = self.active_tab == tab;
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    r,
                    label,
                    if active { &b_accent_soft } else { &b_surface },
                    if active { &b_accent } else { &b_border },
                    if active { &b_accent } else { &b_muted },
                );
                hits.push(HitRect {
                    rect: r,
                    action: UiAction::SelectTab(tab),
                });
                tx += tw + (if compact { 4.0 } else { 6.0 });
            }

            // Folder pills (reserve space on right for + Klasör)
            for folder in &self.folders {
                let active = self.active_tab == FilterTab::Folder(folder.id);
                let extra = if active { 38.0 } else { 24.0 };
                let fw = (folder.name.chars().count() as f32 * 7.5 + extra).clamp(52.0, 134.0);
                if tx + fw > tabs_max_x {
                    break;
                }
                let r = D2D_RECT_F {
                    left: tx,
                    top: ty,
                    right: tx + fw,
                    bottom: ty + th,
                };
                if active {
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        r,
                        "",
                        &b_accent_soft,
                        &b_accent,
                        &b_accent,
                    );
                    rt.DrawText(
                        &to_wide(&format!("📁 {}", folder.name)),
                        &self.fmt_center,
                        &D2D_RECT_F {
                            left: r.left + 6.0,
                            top: r.top,
                            right: r.right - 20.0,
                            bottom: r.bottom,
                        },
                        &b_accent,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        Default::default(),
                    );
                    rt.DrawText(
                        &to_wide("×"),
                        &self.fmt_center,
                        &D2D_RECT_F {
                            left: r.right - 22.0,
                            top: r.top,
                            right: r.right - 2.0,
                            bottom: r.bottom,
                        },
                        &b_accent,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        Default::default(),
                    );
                    hits.push(HitRect {
                        rect: D2D_RECT_F {
                            left: r.right - 22.0,
                            top: r.top,
                            right: r.right,
                            bottom: r.bottom,
                        },
                        action: UiAction::DeleteFolder(folder.id),
                    });
                } else {
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        r,
                        &format!("📁 {}", folder.name),
                        &b_surface,
                        &b_border,
                        &b_text,
                    );
                }
                hits.push(HitRect {
                    rect: r,
                    action: UiAction::SelectTab(FilterTab::Folder(folder.id)),
                });
                tx += fw + (if compact { 4.0 } else { 6.0 });
            }

            // + Klasör button (always visible)
            let add_x = tx.min(w - 16.0 - add_btn_w);
            let add_r = D2D_RECT_F {
                left: add_x,
                top: ty,
                right: add_x + add_btn_w,
                bottom: ty + th,
            };
            Self::draw_pill(
                &rt,
                &self.fmt_center,
                add_r,
                if add_btn_w < 50.0 { "+" } else { tr.add_folder },
                if self.creating_folder {
                    &b_accent_soft
                } else {
                    &b_surface
                },
                if self.creating_folder {
                    &b_accent
                } else {
                    &b_border
                },
                if self.creating_folder {
                    &b_accent
                } else {
                    &b_muted
                },
            );
            hits.push(HitRect {
                rect: add_r,
                action: UiAction::StartCreateFolder,
            });

            // --- BODY (COMPACT SINGLE-LINE OR TWO-PANE) ---
            let body_top = 96.0f32;
            let body_bottom = (h - 36.0f32).max(body_top + 40.0);
            let split_x = if compact {
                w - 2.0
            } else {
                (w * 0.47).clamp(240.0, 440.0)
            };

            let (row_h, row_gap) = if compact {
                (32.0f32, 4.0f32)
            } else if h < 400.0 {
                (46.0f32, 5.0f32)
            } else {
                (62.0f32, 6.0f32)
            };
            let visible_rows = ((body_bottom - body_top) / (row_h + row_gap)).floor().max(1.0) as usize;
            let list_right = if compact { w - 18.0 } else { split_x - 14.0 };

            if self.items.is_empty() {
                rt.DrawText(
                    &to_wide(tr.empty_list),
                    &self.fmt_center,
                    &D2D_RECT_F {
                        left: 16.0,
                        top: body_top + 40.0,
                        right: list_right,
                        bottom: body_top + 100.0,
                    },
                    &b_muted,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
            } else {
                for row_i in 0..visible_rows {
                    let idx = self.scroll_offset + row_i;
                    let Some(item) = self.items.get(idx) else {
                        break;
                    };
                    let ry = body_top + (row_i as f32) * (row_h + row_gap);
                    let card_rect = D2D_RECT_F {
                        left: 16.0,
                        top: ry,
                        right: list_right,
                        bottom: ry + row_h,
                    };
                    let is_sel =
                        idx == self.selected_idx || self.selected_indices.contains(&idx);
                    let is_hov = self.hover_idx == Some(idx);
                    let card_bg = if is_sel {
                        &b_sel
                    } else if is_hov {
                        &b_hover
                    } else {
                        &b_surface
                    };
                    let card_border = if is_sel { &b_accent } else { &b_border };

                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: card_rect,
                            radiusX: if compact { 6.0 } else { 8.0 },
                            radiusY: if compact { 6.0 } else { 8.0 },
                        },
                        card_bg,
                    );
                    rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: card_rect,
                            radiusX: if compact { 6.0 } else { 8.0 },
                            radiusY: if compact { 6.0 } else { 8.0 },
                        },
                        card_border,
                        if is_sel { 1.4 } else { 1.0 },
                        None,
                    );

                    // Badge (or color swatch if hex color)
                    let badge_w = if is_voice_clip(item) {
                        if compact { 58.0 } else { 66.0 }
                    } else if compact {
                        36.0
                    } else {
                        42.0
                    };
                    let badge_r = if compact {
                        D2D_RECT_F {
                            left: card_rect.left + 8.0,
                            top: card_rect.top + 7.0,
                            right: card_rect.left + 8.0 + badge_w,
                            bottom: card_rect.bottom - 7.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: card_rect.left + 10.0,
                            top: card_rect.top + 10.0,
                            right: card_rect.left + 10.0 + badge_w,
                            bottom: card_rect.top + 28.0,
                        }
                    };
                    if let Some((cr, cg, cb)) = parse_hex_color(&item.content_text) {
                        let b_swatch = rt.CreateSolidColorBrush(&rgba(cr, cg, cb, 1.0), None).unwrap();
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: badge_r,
                                radiusX: 5.0,
                                radiusY: 5.0,
                            },
                            &b_swatch,
                        );
                        rt.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: badge_r,
                                radiusX: 5.0,
                                radiusY: 5.0,
                            },
                            &b_border,
                            1.0,
                            None,
                        );
                    } else if is_voice_clip(item) {
                        Self::draw_pill(
                            &rt,
                            &self.fmt_center,
                            badge_r,
                            tr.badge_voice,
                            &b_surface,
                            &b_pin,
                            &b_pin,
                        );
                    } else {
                        Self::draw_pill(
                            &rt,
                            &self.fmt_center,
                            badge_r,
                            item.kind.badge_label(),
                            &b_accent_soft,
                            &b_accent_soft,
                            &b_accent,
                        );
                    }

                    // Preview text line
                    let title_x = badge_r.right + 8.0;
                    if compact {
                        let right_pad = if idx < 9 { 34.0 } else { 10.0 };
                        let line_txt = if item.pinned {
                            format!("📌 {}", item.preview_line)
                        } else {
                            item.preview_line.clone()
                        };
                        rt.DrawText(
                            &to_wide(&line_txt),
                            &self.fmt_ui,
                            &D2D_RECT_F {
                                left: title_x,
                                top: card_rect.top + 6.0,
                                right: card_rect.right - right_pad,
                                bottom: card_rect.bottom - 4.0,
                            },
                            &b_text,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );
                    } else {
                        rt.DrawText(
                            &to_wide(&item.preview_line),
                            &self.fmt_ui_bold,
                            &D2D_RECT_F {
                                left: title_x,
                                top: card_rect.top + 9.0,
                                right: card_rect.right - 34.0,
                                bottom: card_rect.top + 30.0,
                            },
                            &b_text,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );
                    }

                    // Quick slot [1..9]
                    if idx < 9 {
                        let slot_txt = format!("[{}]", idx + 1);
                        rt.DrawText(
                            &to_wide(&slot_txt),
                            &self.fmt_small,
                            &D2D_RECT_F {
                                left: card_rect.right - 30.0,
                                top: if compact { card_rect.top + 8.0 } else { card_rect.top + 10.0 },
                                right: card_rect.right - 8.0,
                                bottom: if compact { card_rect.bottom - 6.0 } else { card_rect.top + 28.0 },
                            },
                            &b_muted,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );
                    }

                    if !compact && row_h >= 50.0 {
                        // Subtitle: Pin + Source App + Relative Time
                        let mut sub = String::new();
                        if item.pinned {
                            sub.push_str("📌 ");
                        }
                        if !item.source_app.is_empty() {
                            sub.push_str(&item.source_app);
                            sub.push_str(" · ");
                        }
                        sub.push_str(&format_relative_time(item.updated_at));
                        if let Some(fid) = item.folder_id {
                            if let Some(f) = self.folders.iter().find(|fl| fl.id == fid) {
                                sub.push_str(" · 📁 ");
                                sub.push_str(&f.name);
                            }
                        }

                        rt.DrawText(
                            &to_wide(&sub),
                            &self.fmt_small,
                            &D2D_RECT_F {
                                left: card_rect.left + 10.0,
                                top: card_rect.top + 35.0,
                                right: card_rect.right - 10.0,
                                bottom: card_rect.bottom - 6.0,
                            },
                            if item.pinned { &b_pin } else { &b_muted },
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );
                    }

                    hits.push(HitRect {
                        rect: card_rect,
                        action: UiAction::SelectItem(idx),
                    });
                }

                // Visible vertical scrollbar
                if self.items.len() > visible_rows {
                    let track_top = body_top;
                    let track_bot = body_bottom - 4.0;
                    let track_h = track_bot - track_top;
                    let thumb_h = ((visible_rows as f32 / self.items.len() as f32) * track_h)
                        .clamp(24.0, track_h);
                    let max_scroll = (self.items.len() - visible_rows) as f32;
                    let ratio = (self.scroll_offset as f32 / max_scroll).clamp(0.0, 1.0);
                    let thumb_y = track_top + ratio * (track_h - thumb_h);
                    let sb_right = if compact { w - 7.0 } else { split_x - 3.0 };
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: sb_right - 5.0,
                                top: thumb_y,
                                right: sb_right,
                                bottom: thumb_y + thumb_h,
                            },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &b_border,
                    );
                }
            }

            if !compact {
            // Right preview panel
            let prev_rect = D2D_RECT_F {
                left: split_x + 4.0,
                top: body_top,
                right: w - 16.0,
                bottom: body_bottom,
            };
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: prev_rect,
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &b_surface,
            );
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: prev_rect,
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &b_border,
                1.0,
                None,
            );

            if self.editing_clip_id.is_some() {
                // Inline Edit Mode
                rt.DrawText(
                    &to_wide("✏️ Düzenleme Modu (Ctrl+S: Kaydet · Esc: İptal)"),
                    &self.fmt_ui_bold,
                    &D2D_RECT_F {
                        left: prev_rect.left + 14.0,
                        top: prev_rect.top + 12.0,
                        right: prev_rect.right - 14.0,
                        bottom: prev_rect.top + 34.0,
                    },
                    &b_accent,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
                let edit_box = D2D_RECT_F {
                    left: prev_rect.left + 14.0,
                    top: prev_rect.top + 40.0,
                    right: prev_rect.right - 14.0,
                    bottom: prev_rect.bottom - 52.0,
                };
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: edit_box,
                        radiusX: 6.0,
                        radiusY: 6.0,
                    },
                    &b_hover,
                );
                rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: edit_box,
                        radiusX: 6.0,
                        radiusY: 6.0,
                    },
                    &b_accent,
                    1.2,
                    None,
                );
                let mut edit_disp = String::new();
                for (i, ch) in self.edit_buffer.chars().enumerate() {
                    if i == self.edit_cursor {
                        edit_disp.push('|');
                    }
                    edit_disp.push(ch);
                }
                if self.edit_cursor >= self.edit_buffer.chars().count() {
                    edit_disp.push('|');
                }
                rt.DrawText(
                    &to_wide(&edit_disp),
                    &self.fmt_mono,
                    &D2D_RECT_F {
                        left: edit_box.left + 8.0,
                        top: edit_box.top + 8.0,
                        right: edit_box.right - 8.0,
                        bottom: edit_box.bottom - 8.0,
                    },
                    &b_text,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );

                let by = prev_rect.bottom - 42.0;
                let save_r = D2D_RECT_F {
                    left: prev_rect.left + 14.0,
                    top: by,
                    right: prev_rect.left + 134.0,
                    bottom: by + 28.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    save_r,
                    "Kaydet (Ctrl+S)",
                    &b_accent,
                    &b_accent,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: save_r,
                    action: UiAction::SaveEdit,
                });

                let cancel_r = D2D_RECT_F {
                    left: prev_rect.left + 142.0,
                    top: by,
                    right: prev_rect.left + 226.0,
                    bottom: by + 28.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    cancel_r,
                    "İptal (Esc)",
                    &b_surface,
                    &b_border,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: cancel_r,
                    action: UiAction::CancelEdit,
                });
            } else if self.selected_indices.len() > 1 {
                // Multi-select Merge Preview
                let mut indices = self.selected_indices.clone();
                indices.sort_unstable();
                indices.dedup();
                let merged: String = indices
                    .iter()
                    .filter_map(|&i| self.items.get(i))
                    .map(|it| it.preview_line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                rt.DrawText(
                    &to_wide(&format!(
                        "🔗 {} öğe seçili (Ctrl+Tık / Shift+Tık)",
                        indices.len()
                    )),
                    &self.fmt_ui_bold,
                    &D2D_RECT_F {
                        left: prev_rect.left + 14.0,
                        top: prev_rect.top + 14.0,
                        right: prev_rect.right - 14.0,
                        bottom: prev_rect.top + 36.0,
                    },
                    &b_accent,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
                rt.DrawText(
                    &to_wide(&merged),
                    &self.fmt_mono,
                    &D2D_RECT_F {
                        left: prev_rect.left + 14.0,
                        top: prev_rect.top + 44.0,
                        right: prev_rect.right - 14.0,
                        bottom: prev_rect.bottom - 52.0,
                    },
                    &b_text,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
                let by = prev_rect.bottom - 42.0;
                let btn_merge = D2D_RECT_F {
                    left: prev_rect.left + 14.0,
                    top: by,
                    right: prev_rect.left + 178.0,
                    bottom: by + 28.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_merge,
                    "Birleştir & Yapıştır ↵",
                    &b_accent,
                    &b_accent,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: btn_merge,
                    action: UiAction::PasteSelected(true),
                });
            } else if let Some(item) = self.items.get(self.selected_idx).cloned() {
                let mut content_rect = D2D_RECT_F {
                    left: prev_rect.left + 14.0,
                    top: prev_rect.top + 14.0,
                    right: prev_rect.right - 14.0,
                    bottom: prev_rect.bottom - 84.0,
                };

                if item.kind == ClipKind::Image {
                    if let Some(ref bmp) = preview_bmp {
                        let size = bmp.GetSize();
                        let max_w = content_rect.right - content_rect.left;
                        let max_h = content_rect.bottom - content_rect.top;
                        let scale = (max_w / size.width).min(max_h / size.height).min(1.0);
                        let dw = size.width * scale;
                        let dh = size.height * scale;
                        let dx = content_rect.left + (max_w - dw) / 2.0;
                        let dy = content_rect.top + (max_h - dh) / 2.0;
                        rt.DrawBitmap(
                            bmp,
                            Some(&D2D_RECT_F {
                                left: dx,
                                top: dy,
                                right: dx + dw,
                                bottom: dy + dh,
                            }),
                            1.0,
                            Default::default(),
                            None,
                        );
                    }
                } else {
                    if let Some((cr, cg, cb)) = parse_hex_color(&item.content_text) {
                        let b_swatch = rt.CreateSolidColorBrush(&rgba(cr, cg, cb, 1.0), None).unwrap();
                        let swatch_r = D2D_RECT_F {
                            left: content_rect.left,
                            top: content_rect.top,
                            right: content_rect.right,
                            bottom: content_rect.top + 54.0,
                        };
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: swatch_r,
                                radiusX: 8.0,
                                radiusY: 8.0,
                            },
                            &b_swatch,
                        );
                        rt.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: swatch_r,
                                radiusX: 8.0,
                                radiusY: 8.0,
                            },
                            &b_border,
                            1.0,
                            None,
                        );
                        content_rect.top += 66.0;
                    }

                    let pretty_json = try_pretty_json(&item.content_text);
                    let display_text = if item.kind == ClipKind::Files {
                        item.file_paths
                            .clone()
                            .unwrap_or_else(|| item.content_text.clone())
                    } else if let Some(ref pj) = pretty_json {
                        pj.chars().take(2500).collect()
                    } else {
                        item.content_text.chars().take(2500).collect()
                    };
                    let fmt = if item.kind == ClipKind::Code || pretty_json.is_some() {
                        &self.fmt_mono
                    } else {
                        &self.fmt_ui_wrap
                    };
                    rt.DrawText(
                        &to_wide(&display_text),
                        fmt,
                        &content_rect,
                        &b_text,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        Default::default(),
                    );
                }

                // Meta line
                let snippet_tag = if has_snippet_variables(&item.content_text) {
                    "  ·  ✨ Şablon ({tarih}/{saat}/{uuid})"
                } else {
                    ""
                };
                let meta = format!(
                    "Tür: {}  ·  {} karakter  ·  Kaynak: {}  ·  Kullanım: {}{}",
                    item.kind.badge_label(),
                    item.content_text.chars().count(),
                    if item.source_app.is_empty() {
                        "-"
                    } else {
                        &item.source_app
                    },
                    item.use_count,
                    snippet_tag
                );
                rt.DrawText(
                    &to_wide(&meta),
                    &self.fmt_small,
                    &D2D_RECT_F {
                        left: prev_rect.left + 14.0,
                        top: prev_rect.bottom - 72.0,
                        right: prev_rect.right - 14.0,
                        bottom: prev_rect.bottom - 50.0,
                    },
                    &b_muted,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );

                // Action buttons
                let by = prev_rect.bottom - 42.0;
                let bh = 28.0;
                let mut bx = prev_rect.left + 14.0;

                let btn_paste = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + 84.0,
                    bottom: by + bh,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_paste,
                    "Yapıştır ↵",
                    &b_accent,
                    &b_accent,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: btn_paste,
                    action: UiAction::PasteSelected(false),
                });
                bx += 90.0;

                let btn_plain = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + 72.0,
                    bottom: by + bh,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_plain,
                    tr.plain_text,
                    &b_surface,
                    &b_border,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: btn_plain,
                    action: UiAction::PasteSelected(true),
                });
                bx += 78.0;

                if item.kind == ClipKind::Link {
                    let btn_open = D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + 54.0,
                        bottom: by + bh,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_open,
                        tr.open_url,
                        &b_surface,
                        &b_border,
                        &b_accent,
                    );
                    hits.push(HitRect {
                        rect: btn_open,
                        action: UiAction::OpenUrl(item.content_text.trim().to_string()),
                    });
                    bx += 60.0;
                } else if item.kind != ClipKind::Image && item.kind != ClipKind::Files {
                    let btn_edit = D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + 76.0,
                        bottom: by + bh,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_edit,
                        tr.edit,
                        &b_surface,
                        &b_border,
                        &b_text,
                    );
                    hits.push(HitRect {
                        rect: btn_edit,
                        action: UiAction::StartEditSelected,
                    });
                    bx += 81.0;
                }

                let btn_pin = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + 62.0,
                    bottom: by + bh,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_pin,
                    if item.pinned { tr.unpin } else { tr.pin },
                    &b_surface,
                    &b_border,
                    if item.pinned { &b_pin } else { &b_text },
                );
                hits.push(HitRect {
                    rect: btn_pin,
                    action: UiAction::TogglePinSelected,
                });
                bx += 67.0;

                // Cycle folder assignment button if folders exist
                if !self.folders.is_empty() {
                    let next_fid = match item.folder_id {
                        None => Some(self.folders[0].id),
                        Some(cur) => {
                            let pos = self.folders.iter().position(|f| f.id == cur);
                            match pos {
                                Some(i) if i + 1 < self.folders.len() => {
                                    Some(self.folders[i + 1].id)
                                }
                                _ => None,
                            }
                        }
                    };
                    let btn_fld = D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + 66.0,
                        bottom: by + bh,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_fld,
                        tr.folder,
                        &b_surface,
                        &b_border,
                        &b_text,
                    );
                    hits.push(HitRect {
                        rect: btn_fld,
                        action: UiAction::AssignFolder(next_fid),
                    });
                    bx += 71.0;
                }

                let btn_del = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: (bx + 54.0).min(prev_rect.right - 10.0),
                    bottom: by + bh,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_del,
                    tr.delete,
                    &b_surface,
                    &b_border,
                    &b_danger,
                );
                hits.push(HitRect {
                    rect: btn_del,
                    action: UiAction::DeleteSelected,
                });

                // Web Search button (Ctrl+G) anchored cleanly above Delete button
                if item.kind != ClipKind::Image && !item.content_text.trim().is_empty() {
                    let btn_web = D2D_RECT_F {
                        left: prev_rect.right - 90.0,
                        top: by - 30.0,
                        right: prev_rect.right - 12.0,
                        bottom: by - 6.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_web,
                        tr.web_search,
                        &b_accent_soft,
                        &b_accent,
                        &b_accent,
                    );
                    hits.push(HitRect {
                        rect: btn_web,
                        action: UiAction::WebSearchSelected,
                    });
                }
            }
            } // end if !compact

            // --- FOOTER BAR ---
            let (total, pinned) = self.cached_stats;
            let qmod = match self.settings.keybindings.quick_paste_modifier {
                QuickPasteModifier::Alt => "Alt",
                QuickPasteModifier::Ctrl => "Ctrl",
            };
            let footer_text = if let Some(ref msg) = self.status_message {
                msg.clone()
            } else if compact {
                format!(
                    "{} · {} ({})",
                    tr.footer_compact, total, pinned
                )
            } else {
                format!(
                    "{} · {}+1..9 · {}: {} ({})",
                    tr.footer_full_fmt, qmod, total, pinned, self.settings.language.label()
                )
            };
            rt.DrawText(
                &to_wide(&footer_text),
                &self.fmt_small,
                &D2D_RECT_F {
                    left: 18.0,
                    top: h - 26.0,
                    right: w - 24.0,
                    bottom: h - 6.0,
                },
                &b_muted,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                Default::default(),
            );

            // Bottom-right resize grip indicator
            for i in 0..3 {
                let d = (i as f32) * 3.5;
                rt.DrawLine(
                    windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                        x: w - 13.0 + d,
                        y: h - 5.0,
                    },
                    windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                        x: w - 5.0,
                        y: h - 13.0 + d,
                    },
                    &b_border,
                    1.2,
                    None,
                );
            }

            // --- SETTINGS & KEYBINDINGS OVERLAY ---
            if self.show_settings {
                hits.clear();
                let dim = rt
                    .CreateSolidColorBrush(&rgba(0, 0, 0, 0.55), None)
                    .unwrap();
                rt.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: h,
                    },
                    &dim,
                );

                let modal = D2D_RECT_F {
                    left: 70.0,
                    top: 36.0,
                    right: w - 70.0,
                    bottom: h - 36.0,
                };
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: modal,
                        radiusX: 12.0,
                        radiusY: 12.0,
                    },
                    &b_surface,
                );
                rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: modal,
                        radiusX: 12.0,
                        radiusY: 12.0,
                    },
                    &b_border,
                    1.2,
                    None,
                );

                rt.DrawText(
                    &to_wide("Ayarlar ve Tuş Atamaları"),
                    &self.fmt_ui_bold,
                    &D2D_RECT_F {
                        left: modal.left + 20.0,
                        top: modal.top + 16.0,
                        right: modal.right - 80.0,
                        bottom: modal.top + 42.0,
                    },
                    &b_text,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );

                let close_r = D2D_RECT_F {
                    left: modal.right - 84.0,
                    top: modal.top + 14.0,
                    right: modal.right - 18.0,
                    bottom: modal.top + 40.0,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    close_r,
                    "Kapat",
                    &b_hover,
                    &b_border,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: close_r,
                    action: UiAction::CloseSettings,
                });

                let mut sy = modal.top + 48.0;
                let row_step = 27.0;
                let kb = &self.settings.keybindings;

                let key_rows = [
                    (
                        tr.key_toggle,
                        RecordTarget::ToggleWindow,
                        kb.toggle_window.format_display(),
                    ),
                    (
                        tr.key_plain,
                        RecordTarget::PastePlain,
                        kb.paste_plain.format_display(),
                    ),
                    (
                        tr.key_copy,
                        RecordTarget::CopyOnly,
                        kb.copy_only.format_display(),
                    ),
                    (
                        tr.key_pin,
                        RecordTarget::PinToggle,
                        kb.pin_toggle.format_display(),
                    ),
                    (
                        tr.key_delete,
                        RecordTarget::DeleteItem,
                        kb.delete_item.format_display(),
                    ),
                ];

                for (label, target, val) in key_rows {
                    let recording = self.recording_key == Some(target);
                    let btn_text = if recording {
                        tr.press_key.to_string()
                    } else {
                        val
                    };
                    let btn_r = D2D_RECT_F {
                        left: modal.right - 220.0,
                        top: sy,
                        right: modal.right - 20.0,
                        bottom: sy + 26.0,
                    };
                    rt.DrawText(
                        &to_wide(label),
                        &self.fmt_ui,
                        &D2D_RECT_F {
                            left: modal.left + 20.0,
                            top: sy + 4.0,
                            right: btn_r.left - 12.0,
                            bottom: sy + 26.0,
                        },
                        &b_text,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        Default::default(),
                    );
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_r,
                        &btn_text,
                        if recording { &b_accent_soft } else { &b_hover },
                        if recording { &b_accent } else { &b_border },
                        if recording { &b_accent } else { &b_text },
                    );
                    hits.push(HitRect {
                        rect: btn_r,
                        action: UiAction::StartRecordKey(target),
                    });
                    sy += row_step;
                }

                // Other settings toggles
                let other_rows: [(&str, String, UiAction); 7] = [
                    (
                        tr.set_language,
                        self.settings.language.label().into(),
                        UiAction::CycleLanguage,
                    ),
                    (
                        tr.set_quick_mod,
                        match kb.quick_paste_modifier {
                            QuickPasteModifier::Alt => "Alt + 1..9".into(),
                            QuickPasteModifier::Ctrl => "Ctrl + 1..9".into(),
                        },
                        UiAction::CycleQuickMod,
                    ),
                    (
                        tr.set_win_pos,
                        match self.settings.window_pos {
                            WindowPositionMode::Center => tr.pos_center.into(),
                            WindowPositionMode::NearCursor => tr.pos_cursor.into(),
                            WindowPositionMode::RememberLast => tr.pos_last.into(),
                        },
                        UiAction::CycleWindowPos,
                    ),
                    (
                        tr.set_max_items,
                        format!("{} {}", self.settings.max_items, tr.items_suffix),
                        UiAction::CycleMaxItems,
                    ),
                    (
                        tr.set_retention,
                        if self.settings.retention_days == 0 {
                            tr.forever.into()
                        } else {
                            format!("{} {}", self.settings.retention_days, tr.days_suffix)
                        },
                        UiAction::CycleRetentionDays,
                    ),
                    (
                        tr.set_autostart,
                        if self.settings.autostart {
                            tr.on.into()
                        } else {
                            tr.off.into()
                        },
                        UiAction::ToggleAutostart,
                    ),
                    (
                        tr.set_listener,
                        if self.settings.paused {
                            tr.paused.into()
                        } else {
                            tr.active.into()
                        },
                        UiAction::TogglePaused,
                    ),
                ];

                for (label, val, act) in other_rows {
                    let btn_r = D2D_RECT_F {
                        left: modal.right - 220.0,
                        top: sy,
                        right: modal.right - 20.0,
                        bottom: sy + 26.0,
                    };
                    rt.DrawText(
                        &to_wide(label),
                        &self.fmt_ui,
                        &D2D_RECT_F {
                            left: modal.left + 20.0,
                            top: sy + 4.0,
                            right: btn_r.left - 12.0,
                            bottom: sy + 26.0,
                        },
                        &b_text,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        Default::default(),
                    );
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_r,
                        &val,
                        &b_hover,
                        &b_border,
                        &b_text,
                    );
                    hits.push(HitRect {
                        rect: btn_r,
                        action: act,
                    });
                    sy += row_step;
                }

                // Voice Wake-Word row (Optional, personal voice profile)
                if sy + 30.0 < modal.bottom {
                    let has_prof = has_voice_profile();
                    let voice_lbl = if self.voice_enrolling > 0 {
                        format!("🎙️ {}/3 'Memo'...", self.voice_enrolling)
                    } else if self.settings.voice_wake_enabled {
                        tr.voice_on.into()
                    } else {
                        tr.voice_off.into()
                    };
                    let v_toggle_r = D2D_RECT_F {
                        left: modal.left + 20.0,
                        top: sy + 2.0,
                        right: modal.left + 190.0,
                        bottom: sy + 26.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        v_toggle_r,
                        &voice_lbl,
                        if self.settings.voice_wake_enabled || self.voice_enrolling > 0 {
                            &b_accent_soft
                        } else {
                            &b_hover
                        },
                        if self.settings.voice_wake_enabled || self.voice_enrolling > 0 {
                            &b_accent
                        } else {
                            &b_border
                        },
                        if self.settings.voice_wake_enabled || self.voice_enrolling > 0 {
                            &b_accent
                        } else {
                            &b_text
                        },
                    );
                    hits.push(HitRect {
                        rect: v_toggle_r,
                        action: UiAction::ToggleVoiceWake,
                    });

                    let v_enroll_r = D2D_RECT_F {
                        left: modal.left + 198.0,
                        top: sy + 2.0,
                        right: modal.left + 338.0,
                        bottom: sy + 26.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        v_enroll_r,
                        if has_prof { tr.voice_rerecord } else { tr.voice_record },
                        &b_hover,
                        &b_border,
                        &b_text,
                    );
                    hits.push(HitRect {
                        rect: v_enroll_r,
                        action: UiAction::StartVoiceEnroll,
                    });

                    let sens_lbl = match self.settings.voice_sensitivity {
                        0 => tr.range_close,
                        2 => tr.range_wide,
                        _ => tr.range_medium,
                    };
                    let v_sens_r = D2D_RECT_F {
                        left: modal.left + 346.0,
                        top: sy + 2.0,
                        right: modal.left + 456.0,
                        bottom: sy + 26.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        v_sens_r,
                        sens_lbl,
                        &b_hover,
                        &b_border,
                        &b_muted,
                    );
                    hits.push(HitRect {
                        rect: v_sens_r,
                        action: UiAction::CycleVoiceSensitivity,
                    });

                    if has_prof {
                        let v_del_r = D2D_RECT_F {
                            left: modal.left + 464.0,
                            top: sy + 2.0,
                            right: modal.left + 516.0,
                            bottom: sy + 26.0,
                        };
                        Self::draw_pill(
                            &rt,
                            &self.fmt_center,
                            v_del_r,
                            "Sil",
                            &b_hover,
                            &b_border,
                            &b_danger,
                        );
                        hits.push(HitRect {
                            rect: v_del_r,
                            action: UiAction::DeleteVoiceProfile,
                        });
                    }
                    sy += row_step;
                }

                // Backup Export / Import row
                if sy + 30.0 < modal.bottom {
                    let exp_r = D2D_RECT_F {
                        left: modal.left + 20.0,
                        top: sy + 2.0,
                        right: modal.left + 170.0,
                        bottom: sy + 28.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        exp_r,
                        "Yedek Dışa Aktar",
                        &b_hover,
                        &b_border,
                        &b_accent,
                    );
                    hits.push(HitRect {
                        rect: exp_r,
                        action: UiAction::ExportBackup,
                    });

                    let imp_r = D2D_RECT_F {
                        left: modal.left + 180.0,
                        top: sy + 2.0,
                        right: modal.left + 340.0,
                        bottom: sy + 28.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        imp_r,
                        "Yedekten İçe Aktar",
                        &b_hover,
                        &b_border,
                        &b_text,
                    );
                    hits.push(HitRect {
                        rect: imp_r,
                        action: UiAction::ImportBackup,
                    });
                    sy += 34.0;
                }

                // Folder delete chips if any
                if !self.folders.is_empty() && sy + 30.0 < modal.bottom {
                    let mut fx = modal.left + 20.0;
                    for f in &self.folders {
                        let txt = format!("📁 {} ×", f.name);
                        let fw = (txt.chars().count() as f32 * 7.5 + 18.0).min(120.0);
                        if fx + fw > modal.right - 20.0 {
                            break;
                        }
                        let fr = D2D_RECT_F {
                            left: fx,
                            top: sy + 4.0,
                            right: fx + fw,
                            bottom: sy + 28.0,
                        };
                        Self::draw_pill(&rt, &self.fmt_center, fr, &txt, &b_hover, &b_border, &b_danger);
                        hits.push(HitRect {
                            rect: fr,
                            action: UiAction::DeleteFolder(f.id),
                        });
                        fx += fw + 6.0;
                    }
                }
            }

            if rt.EndDraw(None, None).is_err() {
                self.render_target = None;
                self.brushes = None;
                self.bitmap_cache.clear();
            }
        }

        self.hit_rects = hits;
    }

    unsafe fn draw_pill(
        rt: &ID2D1RenderTarget,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        label: &str,
        bg: &ID2D1SolidColorBrush,
        border: &ID2D1SolidColorBrush,
        fg: &ID2D1SolidColorBrush,
    ) {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: 6.0,
                radiusY: 6.0,
            },
            bg,
        );
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: 6.0,
                radiusY: 6.0,
            },
            border,
            1.0,
            None,
        );
        rt.DrawText(
            &to_wide(label),
            fmt,
            &rect,
            fg,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            Default::default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hex_color_and_pretty_json() {
        assert_eq!(parse_hex_color("#4F8CFF"), Some((79, 140, 255)));
        assert_eq!(parse_hex_color("#f0a"), Some((255, 0, 170)));
        assert_eq!(parse_hex_color("not a color"), None);

        let pretty = try_pretty_json("{\"a\":1,\"b\":[2,3]}").unwrap();
        assert!(pretty.contains("\n"));
        assert!(pretty.contains("\"a\": 1"));
        assert!(try_pretty_json("hello world").is_none());
    }
}
