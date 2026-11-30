use crate::clipboard::write_clip_to_clipboard;
use crate::config::{
    apply_autostart, images_dir, HotkeyBinding, QuickPasteModifier, Settings, ThemeMode,
    WindowPositionMode,
};
use crate::db::{now_unix, ClipItem, ClipKind, Database, FilterTab, Folder};
use crate::paste::{hide_and_paste, register_global_hotkeys, test_register_hotkey};
use std::collections::HashMap;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_BITMAP_PROPERTIES, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
};

pub const WIN_WIDTH: i32 = 860;
pub const WIN_HEIGHT: i32 = 540;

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
    OpenSettings,
    CloseSettings,
    ToggleTheme,
    StartCreateFolder,
    StartRecordKey(RecordTarget),
    CycleQuickMod,
    CycleWindowPos,
    CycleMaxItems,
    CycleRetentionDays,
    ToggleAutostart,
    TogglePaused,
    ClearSearch,
    DeleteFolder(i64),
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
            bg: rgba(20, 22, 28, 1.0),
            surface: rgba(29, 32, 41, 1.0),
            surface_hover: rgba(38, 42, 54, 1.0),
            surface_selected: rgba(45, 58, 86, 1.0),
            border: rgba(54, 59, 74, 1.0),
            accent: rgba(79, 140, 255, 1.0),
            accent_soft: rgba(79, 140, 255, 0.18),
            text_primary: rgba(240, 243, 249, 1.0),
            text_secondary: rgba(148, 158, 178, 1.0),
            pin_color: rgba(245, 180, 65, 1.0),
            danger: rgba(235, 87, 87, 1.0),
        },
        ThemeMode::Light => ThemePalette {
            bg: rgba(245, 247, 251, 1.0),
            surface: rgba(255, 255, 255, 1.0),
            surface_hover: rgba(235, 240, 249, 1.0),
            surface_selected: rgba(219, 232, 255, 1.0),
            border: rgba(214, 220, 232, 1.0),
            accent: rgba(37, 99, 235, 1.0),
            accent_soft: rgba(37, 99, 235, 0.14),
            text_primary: rgba(22, 26, 36, 1.0),
            text_secondary: rgba(100, 110, 130, 1.0),
            pin_color: rgba(217, 119, 6, 1.0),
            danger: rgba(220, 38, 38, 1.0),
        },
    }
}

pub struct AppState {
    pub hwnd: HWND,
    pub db: Database,
    pub settings: Settings,
    pub items: Vec<ClipItem>,
    pub folders: Vec<Folder>,
    pub selected_idx: usize,
    pub scroll_offset: usize,
    pub search_query: String,
    pub active_tab: FilterTab,
    pub prev_foreground: Option<HWND>,
    pub visible: bool,
    pub last_shown: Option<std::time::Instant>,
    pub show_settings: bool,
    pub recording_key: Option<RecordTarget>,
    pub creating_folder: bool,
    pub new_folder_name: String,
    pub status_message: Option<String>,
    // Direct2D / DirectWrite resources
    d2d_factory: ID2D1Factory,
    render_target: Option<ID2D1HwndRenderTarget>,
    fmt_ui: IDWriteTextFormat,
    fmt_ui_bold: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_mono: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    cached_bitmap: Option<(String, ID2D1Bitmap)>,
    hit_rects: Vec<HitRect>,
    hover_idx: Option<usize>,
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

impl AppState {
    pub fn new(hwnd: HWND, db: Database, settings: Settings) -> Self {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap() };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };

        let fmt_ui = create_text_format(&dwrite_factory, "Segoe UI", 13.5, false, false, false);
        let fmt_ui_bold =
            create_text_format(&dwrite_factory, "Segoe UI", 13.5, true, false, false);
        let fmt_small = create_text_format(&dwrite_factory, "Segoe UI", 11.5, false, false, false);
        let fmt_mono = create_text_format(&dwrite_factory, "Consolas", 12.5, false, false, true);
        let fmt_center = create_text_format(&dwrite_factory, "Segoe UI", 12.0, true, true, false);
        let _ = DWRITE_FONT_WEIGHT_BOLD;

        let mut state = Self {
            hwnd,
            db,
            settings,
            items: Vec::new(),
            folders: Vec::new(),
            selected_idx: 0,
            scroll_offset: 0,
            search_query: String::new(),
            active_tab: FilterTab::All,
            prev_foreground: None,
            visible: false,
            last_shown: None,
            show_settings: false,
            recording_key: None,
            creating_folder: false,
            new_folder_name: String::new(),
            status_message: None,
            d2d_factory,
            render_target: None,
            fmt_ui,
            fmt_ui_bold,
            fmt_small,
            fmt_mono,
            fmt_center,
            cached_bitmap: None,
            hit_rects: Vec::new(),
            hover_idx: None,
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
            let dark: i32 = if self.settings.theme == ThemeMode::Dark {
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
            .query_clips(&self.search_query, self.active_tab, 200, 0)
            .unwrap_or_default();
        if self.selected_idx >= self.items.len() {
            self.selected_idx = self.items.len().saturating_sub(1);
        }
        if self.scroll_offset > self.selected_idx {
            self.scroll_offset = self.selected_idx;
        }
    }

    pub fn prepare_show(&mut self, prev_fg: Option<HWND>) -> (i32, i32) {
        self.prev_foreground = prev_fg;
        self.search_query.clear();
        self.show_settings = false;
        self.recording_key = None;
        self.creating_folder = false;
        self.selected_idx = 0;
        self.scroll_offset = 0;
        self.reload_data();
        self.visible = true;
        self.last_shown = Some(std::time::Instant::now());

        unsafe {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            match self.settings.window_pos {
                WindowPositionMode::Center => ((sw - WIN_WIDTH) / 2, (sh - WIN_HEIGHT) / 2),
                WindowPositionMode::NearCursor => {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let px = (pt.x - WIN_WIDTH / 2).clamp(16, (sw - WIN_WIDTH - 16).max(16));
                    let py = (pt.y + 12).clamp(16, (sh - WIN_HEIGHT - 48).max(16));
                    (px, py)
                }
                WindowPositionMode::RememberLast => {
                    let lx = self.settings.last_x.unwrap_or((sw - WIN_WIDTH) / 2);
                    let ly = self.settings.last_y.unwrap_or((sh - WIN_HEIGHT) / 2);
                    (
                        lx.clamp(0, (sw - WIN_WIDTH).max(0)),
                        ly.clamp(0, (sh - WIN_HEIGHT).max(0)),
                    )
                }
            }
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
        self.cached_bitmap = None; // Release bitmap memory when hidden (<5 MB idle)
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if let Some(ref rt) = self.render_target {
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U {
                    width: w.max(1),
                    height: h.max(1),
                });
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
            let props = D2D1_RENDER_TARGET_PROPERTIES::default();
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: (rc.right - rc.left).max(1) as u32,
                    height: (rc.bottom - rc.top).max(1) as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            if let Ok(rt) = self.d2d_factory.CreateHwndRenderTarget(&props, &hwnd_props) {
                self.render_target = Some(rt);
            }
        }
    }

    fn load_preview_bitmap(&mut self, path: &str) {
        if let Some((ref cached_path, _)) = self.cached_bitmap {
            if cached_path == path {
                return;
            }
        }
        self.cached_bitmap = None;
        let Some(ref rt) = self.render_target else {
            return;
        };
        if let Ok(img) = image::open(path) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            // Convert RGBA -> BGRA premultiplied for Direct2D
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
                if let Ok(bmp) = rt.CreateBitmap(
                    D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(bgra.as_ptr() as *const _),
                    w * 4,
                    &props,
                ) {
                    self.cached_bitmap = Some((path.to_string(), bmp));
                }
            }
        }
    }

    pub fn paste_index(&mut self, idx: usize, plain_only: bool) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        if write_clip_to_clipboard(self.hwnd, &item, plain_only) {
            let _ = self.db.touch_clip(item.id);
            self.visible = false;
            self.cached_bitmap = None;
            hide_and_paste(self.hwnd, self.prev_foreground);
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
                    self.scroll_offset = 0;
                    self.reload_data();
                    self.invalidate();
                }
                UiAction::SelectItem(idx) => {
                    self.selected_idx = idx;
                    if double_click {
                        self.paste_index(idx, false);
                    } else {
                        self.invalidate();
                    }
                }
                UiAction::PasteSelected(plain) => self.paste_index(self.selected_idx, plain),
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
                    self.settings.theme = match self.settings.theme {
                        ThemeMode::Dark => ThemeMode::Light,
                        ThemeMode::Light => ThemeMode::Dark,
                    };
                    let _ = self.settings.save();
                    self.apply_dwm_style();
                    self.invalidate();
                }
                UiAction::StartCreateFolder => {
                    self.creating_folder = true;
                    self.new_folder_name.clear();
                    self.invalidate();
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
                        let _ = self.db.create_folder(&name, "#4F8CFF");
                        self.reload_data();
                    }
                    self.creating_folder = false;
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

        // 3. Settings modal open
        if self.show_settings {
            if vk == 0x1B {
                self.show_settings = false;
                self.invalidate();
                return true;
            }
            return false;
        }

        // 4. Quick paste 1..9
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

        // 6. Standard navigation
        match vk {
            0x1B => {
                // Esc
                if !self.search_query.is_empty() {
                    self.search_query.clear();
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
                self.paste_index(self.selected_idx, false);
                true
            }
            0x26 => {
                // Up
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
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
                    let visible_rows = 6usize;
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
                    self.search_query.pop();
                    self.selected_idx = 0;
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
        if self.creating_folder {
            if self.new_folder_name.chars().count() < 24 {
                self.new_folder_name.push(ch);
                self.invalidate();
            }
            return;
        }
        self.search_query.push(ch);
        self.selected_idx = 0;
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
        if let Some(ref p) = selected_img {
            self.load_preview_bitmap(p);
        } else {
            self.cached_bitmap = None;
        }

        let Some(hwnd_rt) = self.render_target.clone() else {
            return;
        };
        let rt: ID2D1RenderTarget = hwnd_rt.cast().unwrap();
        let pal = palette(self.settings.theme);
        self.hit_rects.clear();
        let mut hits: Vec<HitRect> = Vec::new();

        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let w = (rc.right - rc.left) as f32;
            let h = (rc.bottom - rc.top) as f32;

            rt.BeginDraw();
            rt.Clear(Some(&pal.bg));

            let b_surface = rt.CreateSolidColorBrush(&pal.surface, None).unwrap();
            let b_hover = rt.CreateSolidColorBrush(&pal.surface_hover, None).unwrap();
            let b_sel = rt.CreateSolidColorBrush(&pal.surface_selected, None).unwrap();
            let b_border = rt.CreateSolidColorBrush(&pal.border, None).unwrap();
            let b_accent = rt.CreateSolidColorBrush(&pal.accent, None).unwrap();
            let b_accent_soft = rt.CreateSolidColorBrush(&pal.accent_soft, None).unwrap();
            let b_text = rt.CreateSolidColorBrush(&pal.text_primary, None).unwrap();
            let b_muted = rt.CreateSolidColorBrush(&pal.text_secondary, None).unwrap();
            let b_pin = rt.CreateSolidColorBrush(&pal.pin_color, None).unwrap();
            let b_danger = rt.CreateSolidColorBrush(&pal.danger, None).unwrap();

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
            let search_rect = D2D_RECT_F {
                left: 16.0,
                top: 14.0,
                right: w - 104.0,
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
                &b_border,
                1.0,
                None,
            );

            let search_label = if self.creating_folder {
                format!("Yeni Klasör Adı: {}_  (Enter: Kaydet, Esc: İptal)", self.new_folder_name)
            } else if self.search_query.is_empty() {
                "Ara... (metin, kod, kaynak uygulama)".to_string()
            } else {
                format!("{}|", self.search_query)
            };
            let search_brush = if self.search_query.is_empty() && !self.creating_folder {
                &b_muted
            } else {
                &b_text
            };
            let sw_text = to_wide(&search_label);
            rt.DrawText(
                &sw_text,
                &self.fmt_ui,
                &D2D_RECT_F {
                    left: search_rect.left + 14.0,
                    top: search_rect.top + 8.0,
                    right: search_rect.right - 36.0,
                    bottom: search_rect.bottom - 4.0,
                },
                search_brush,
                Default::default(),
                Default::default(),
            );

            if !self.search_query.is_empty() && !self.creating_folder {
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
                    Default::default(),
                    Default::default(),
                );
                hits.push(HitRect {
                    rect: clr_rect,
                    action: UiAction::ClearSearch,
                });
            }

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
                if self.settings.theme == ThemeMode::Dark {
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

            // --- FILTER TABS + FOLDERS ---
            let mut tx = 16.0f32;
            let ty = 60.0f32;
            let th = 26.0f32;
            let base_tabs = [
                ("Tümü", FilterTab::All, 56.0),
                ("📌 Sabit", FilterTab::Pinned, 74.0),
                ("Metin", FilterTab::Text, 58.0),
                ("Görsel", FilterTab::Image, 62.0),
                ("Link", FilterTab::Link, 52.0),
                ("Dosya", FilterTab::Files, 58.0),
            ];
            for (label, tab, tw) in base_tabs {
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
                tx += tw + 6.0;
            }

            // Folder pills
            for folder in &self.folders {
                let fw = (folder.name.chars().count() as f32 * 7.5 + 24.0).clamp(56.0, 120.0);
                if tx + fw + 76.0 > w {
                    break;
                }
                let r = D2D_RECT_F {
                    left: tx,
                    top: ty,
                    right: tx + fw,
                    bottom: ty + th,
                };
                let active = self.active_tab == FilterTab::Folder(folder.id);
                let label = format!("📁 {}", folder.name);
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    r,
                    &label,
                    if active { &b_accent_soft } else { &b_surface },
                    if active { &b_accent } else { &b_border },
                    if active { &b_accent } else { &b_text },
                );
                hits.push(HitRect {
                    rect: r,
                    action: UiAction::SelectTab(FilterTab::Folder(folder.id)),
                });
                tx += fw + 6.0;
            }

            // + Klasör button
            if tx + 76.0 <= w - 16.0 {
                let add_r = D2D_RECT_F {
                    left: tx,
                    top: ty,
                    right: tx + 74.0,
                    bottom: ty + th,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    add_r,
                    "+ Klasör",
                    &b_surface,
                    &b_border,
                    &b_muted,
                );
                hits.push(HitRect {
                    rect: add_r,
                    action: UiAction::StartCreateFolder,
                });
            }

            // --- TWO-PANE BODY ---
            let body_top = 96.0f32;
            let body_bottom = h - 36.0f32;
            let split_x = (w * 0.47).round();

            // Left list
            let row_h = 62.0f32;
            let row_gap = 6.0f32;
            let visible_rows = ((body_bottom - body_top) / (row_h + row_gap)).floor() as usize;

            if self.items.is_empty() {
                rt.DrawText(
                    &to_wide("Henüz kayıt yok. Bir şey kopyaladığında burada görünecek."),
                    &self.fmt_center,
                    &D2D_RECT_F {
                        left: 16.0,
                        top: body_top + 40.0,
                        right: split_x - 12.0,
                        bottom: body_top + 100.0,
                    },
                    &b_muted,
                    Default::default(),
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
                        right: split_x - 10.0,
                        bottom: ry + row_h,
                    };
                    let is_sel = idx == self.selected_idx;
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
                            radiusX: 8.0,
                            radiusY: 8.0,
                        },
                        card_bg,
                    );
                    rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: card_rect,
                            radiusX: 8.0,
                            radiusY: 8.0,
                        },
                        card_border,
                        if is_sel { 1.4 } else { 1.0 },
                        None,
                    );

                    // Badge
                    let badge_r = D2D_RECT_F {
                        left: card_rect.left + 10.0,
                        top: card_rect.top + 10.0,
                        right: card_rect.left + 52.0,
                        bottom: card_rect.top + 28.0,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        badge_r,
                        item.kind.badge_label(),
                        &b_accent_soft,
                        &b_accent_soft,
                        &b_accent,
                    );

                    // Preview text line
                    let title_x = badge_r.right + 8.0;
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
                        Default::default(),
                        Default::default(),
                    );

                    // Quick slot [1..9]
                    if idx < 9 {
                        let slot_txt = format!("[{}]", idx + 1);
                        rt.DrawText(
                            &to_wide(&slot_txt),
                            &self.fmt_small,
                            &D2D_RECT_F {
                                left: card_rect.right - 30.0,
                                top: card_rect.top + 10.0,
                                right: card_rect.right - 8.0,
                                bottom: card_rect.top + 28.0,
                            },
                            &b_muted,
                            Default::default(),
                            Default::default(),
                        );
                    }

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
                        Default::default(),
                        Default::default(),
                    );

                    hits.push(HitRect {
                        rect: card_rect,
                        action: UiAction::SelectItem(idx),
                    });
                }
            }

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

            if let Some(item) = self.items.get(self.selected_idx).cloned() {
                let content_rect = D2D_RECT_F {
                    left: prev_rect.left + 14.0,
                    top: prev_rect.top + 14.0,
                    right: prev_rect.right - 14.0,
                    bottom: prev_rect.bottom - 84.0,
                };

                if item.kind == ClipKind::Image {
                    if let Some((_, ref bmp)) = self.cached_bitmap {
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
                    let display_text = if item.kind == ClipKind::Files {
                        item.file_paths
                            .clone()
                            .unwrap_or_else(|| item.content_text.clone())
                    } else {
                        item.content_text.chars().take(2500).collect()
                    };
                    let fmt = if item.kind == ClipKind::Code {
                        &self.fmt_mono
                    } else {
                        &self.fmt_ui
                    };
                    rt.DrawText(
                        &to_wide(&display_text),
                        fmt,
                        &content_rect,
                        &b_text,
                        Default::default(),
                        Default::default(),
                    );
                }

                // Meta line
                let meta = format!(
                    "Tür: {}  ·  {} karakter  ·  Kaynak: {}  ·  Kullanım: {}",
                    item.kind.badge_label(),
                    item.content_text.chars().count(),
                    if item.source_app.is_empty() {
                        "-"
                    } else {
                        &item.source_app
                    },
                    item.use_count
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
                    Default::default(),
                    Default::default(),
                );

                // Action buttons
                let by = prev_rect.bottom - 42.0;
                let bh = 28.0;
                let mut bx = prev_rect.left + 14.0;

                let btn_paste = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + 94.0,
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
                bx += 100.0;

                let btn_plain = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + 84.0,
                    bottom: by + bh,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_plain,
                    "Düz Metin",
                    &b_surface,
                    &b_border,
                    &b_text,
                );
                hits.push(HitRect {
                    rect: btn_plain,
                    action: UiAction::PasteSelected(true),
                });
                bx += 90.0;

                let btn_pin = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + 70.0,
                    bottom: by + bh,
                };
                Self::draw_pill(
                    &rt,
                    &self.fmt_center,
                    btn_pin,
                    if item.pinned { "Kaldır" } else { "📌 Sabit" },
                    &b_surface,
                    &b_border,
                    if item.pinned { &b_pin } else { &b_text },
                );
                hits.push(HitRect {
                    rect: btn_pin,
                    action: UiAction::TogglePinSelected,
                });
                bx += 76.0;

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
                        right: bx + 68.0,
                        bottom: by + bh,
                    };
                    Self::draw_pill(
                        &rt,
                        &self.fmt_center,
                        btn_fld,
                        "📁 Klasör",
                        &b_surface,
                        &b_border,
                        &b_text,
                    );
                    hits.push(HitRect {
                        rect: btn_fld,
                        action: UiAction::AssignFolder(next_fid),
                    });
                    bx += 74.0;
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
                    "Sil",
                    &b_surface,
                    &b_border,
                    &b_danger,
                );
                hits.push(HitRect {
                    rect: btn_del,
                    action: UiAction::DeleteSelected,
                });
            }

            // --- FOOTER BAR ---
            let (total, pinned) = self.db.stats();
            let qmod = match self.settings.keybindings.quick_paste_modifier {
                QuickPasteModifier::Alt => "Alt",
                QuickPasteModifier::Ctrl => "Ctrl",
            };
            let footer_text = if let Some(ref msg) = self.status_message {
                msg.clone()
            } else {
                format!(
                    "↑↓ Gezin · ↵ Yapıştır · {} Düz Metin · {}+1..9 Hızlı · {} Sabit · Toplam: {} ({} sabit)",
                    self.settings.keybindings.paste_plain.format_display(),
                    qmod,
                    self.settings.keybindings.pin_toggle.format_display(),
                    total,
                    pinned
                )
            };
            rt.DrawText(
                &to_wide(&footer_text),
                &self.fmt_small,
                &D2D_RECT_F {
                    left: 18.0,
                    top: h - 26.0,
                    right: w - 18.0,
                    bottom: h - 6.0,
                },
                &b_muted,
                Default::default(),
                Default::default(),
            );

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
                    Default::default(),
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

                let mut sy = modal.top + 52.0;
                let row_step = 30.0;
                let kb = &self.settings.keybindings;

                let key_rows = [
                    (
                        "Global Açma/Kapama Kısayolu",
                        RecordTarget::ToggleWindow,
                        kb.toggle_window.format_display(),
                    ),
                    (
                        "Düz Metin Yapıştır",
                        RecordTarget::PastePlain,
                        kb.paste_plain.format_display(),
                    ),
                    (
                        "Sadece Panoya Kopyala",
                        RecordTarget::CopyOnly,
                        kb.copy_only.format_display(),
                    ),
                    (
                        "Sabitle / Kaldır",
                        RecordTarget::PinToggle,
                        kb.pin_toggle.format_display(),
                    ),
                    (
                        "Öğeyi Sil",
                        RecordTarget::DeleteItem,
                        kb.delete_item.format_display(),
                    ),
                ];

                for (label, target, val) in key_rows {
                    let recording = self.recording_key == Some(target);
                    let btn_text = if recording {
                        "Tuşlara basın...".to_string()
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
                        Default::default(),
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
                let other_rows: [(&str, String, UiAction); 6] = [
                    (
                        "Hızlı Yapıştır (1..9) Tuşu",
                        match kb.quick_paste_modifier {
                            QuickPasteModifier::Alt => "Alt + 1..9".into(),
                            QuickPasteModifier::Ctrl => "Ctrl + 1..9".into(),
                        },
                        UiAction::CycleQuickMod,
                    ),
                    (
                        "Pencere Açılış Konumu",
                        match self.settings.window_pos {
                            WindowPositionMode::Center => "Ekran Ortası".into(),
                            WindowPositionMode::NearCursor => "İmleç Yanı".into(),
                            WindowPositionMode::RememberLast => "Son Konum".into(),
                        },
                        UiAction::CycleWindowPos,
                    ),
                    (
                        "Maksimum Öğe Limiti",
                        format!("{} öğe", self.settings.max_items),
                        UiAction::CycleMaxItems,
                    ),
                    (
                        "Saklama Süresi (Sabitsiz)",
                        if self.settings.retention_days == 0 {
                            "Süresiz".into()
                        } else {
                            format!("{} gün", self.settings.retention_days)
                        },
                        UiAction::CycleRetentionDays,
                    ),
                    (
                        "Windows Başlangıcında Başlat",
                        if self.settings.autostart {
                            "Açık".into()
                        } else {
                            "Kapalı".into()
                        },
                        UiAction::ToggleAutostart,
                    ),
                    (
                        "Pano Dinleme Durumu",
                        if self.settings.paused {
                            "Duraklatıldı".into()
                        } else {
                            "Aktif".into()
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
                        Default::default(),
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

            let _ = rt.EndDraw(None, None);
        }

        self.hit_rects = hits;
        let _ = HashMap::<i32, i32>::new();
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
            Default::default(),
            Default::default(),
        );
    }
}
