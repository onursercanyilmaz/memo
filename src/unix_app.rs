use crate::config::{apply_autostart, db_path, images_dir, Settings, ThemeMode};
use crate::db::{detect_text_kind, now_unix, ClipItem, ClipKind, Database, FilterTab, Folder, NewClip};
use arboard::Clipboard;
use eframe::egui;
use image::{ImageBuffer, ImageEncoder, Rgba};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::BufWriter;
use std::time::{Duration, Instant};

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let res = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in res {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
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

fn try_pretty_json(s: &str) -> Option<String> {
    let t = s.trim();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(t).ok()?;
    serde_json::to_string_pretty(&val).ok()
}

struct UnixMemoApp {
    db: Database,
    settings: Settings,
    clipboard: Option<Clipboard>,
    items: Vec<ClipItem>,
    folders: Vec<Folder>,
    selected_idx: usize,
    search_query: String,
    active_tab: FilterTab,
    last_poll: Instant,
    last_seen_hash: String,
    new_folder_name: String,
    creating_folder: bool,
    editing_clip_id: Option<i64>,
    edit_buffer: String,
    show_settings: bool,
    status_msg: Option<String>,
}

impl UnixMemoApp {
    fn new() -> Self {
        let settings = Settings::load();
        let db = Database::open(&db_path()).expect("Failed to open SQLite database");
        let _ = db.enforce_retention(
            settings.max_items,
            settings.retention_days,
            Some(&images_dir()),
        );
        let clipboard = Clipboard::new().ok();
        let mut app = Self {
            db,
            settings,
            clipboard,
            items: Vec::new(),
            folders: Vec::new(),
            selected_idx: 0,
            search_query: String::new(),
            active_tab: FilterTab::All,
            last_poll: Instant::now() - Duration::from_secs(1),
            last_seen_hash: String::new(),
            new_folder_name: String::new(),
            creating_folder: false,
            editing_clip_id: None,
            edit_buffer: String::new(),
            show_settings: false,
            status_msg: None,
        };
        app.reload();
        app
    }

    fn reload(&mut self) {
        self.folders = self.db.list_folders().unwrap_or_default();
        self.items = self
            .db
            .query_clips(&self.search_query, self.active_tab, 200, 0)
            .unwrap_or_default();
        if self.selected_idx >= self.items.len() {
            self.selected_idx = self.items.len().saturating_sub(1);
        }
    }

    fn poll_clipboard(&mut self) {
        if self.settings.paused || self.last_poll.elapsed() < Duration::from_millis(350) {
            return;
        }
        self.last_poll = Instant::now();
        let Some(ref mut cb) = self.clipboard else {
            return;
        };
        if let Ok(text) = cb.get_text() {
            if !text.is_empty() && text.len() <= self.settings.max_text_bytes {
                let hash = sha256_hex(format!("text:{}", text).as_bytes());
                if hash != self.last_seen_hash {
                    self.last_seen_hash = hash.clone();
                    let kind = detect_text_kind(&text);
                    let _ = self.db.upsert_clip(NewClip {
                        kind,
                        content_text: text,
                        html_data: None,
                        rtf_data: None,
                        image_path: None,
                        image_width: 0,
                        image_height: 0,
                        file_paths: None,
                        source_app: String::new(),
                        content_hash: hash,
                    });
                    let _ = self.db.enforce_retention(
                        self.settings.max_items,
                        self.settings.retention_days,
                        Some(&images_dir()),
                    );
                    self.reload();
                }
                return;
            }
        }
        if let Ok(img) = cb.get_image() {
            if img.bytes.len() <= self.settings.max_image_bytes {
                let hash = sha256_hex(&img.bytes);
                if hash != self.last_seen_hash {
                    self.last_seen_hash = hash.clone();
                    let img_path = images_dir().join(format!("{}.png", hash));
                    if !img_path.exists() {
                        if let Some(buf) = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(
                            img.width as u32,
                            img.height as u32,
                            img.bytes.into_owned(),
                        ) {
                            if let Ok(f) = File::create(&img_path) {
                                let w = BufWriter::new(f);
                                let enc = image::codecs::png::PngEncoder::new(w);
                                let _ = enc.write_image(
                                    buf.as_raw(),
                                    buf.width(),
                                    buf.height(),
                                    image::ExtendedColorType::Rgba8,
                                );
                            }
                        }
                    }
                    let _ = self.db.upsert_clip(NewClip {
                        kind: ClipKind::Image,
                        content_text: format!("Image ({}×{})", img.width, img.height),
                        html_data: None,
                        rtf_data: None,
                        image_path: Some(img_path.to_string_lossy().to_string()),
                        image_width: img.width as i32,
                        image_height: img.height as i32,
                        file_paths: None,
                        source_app: String::new(),
                        content_hash: hash,
                    });
                    self.reload();
                }
            }
        }
    }

    fn copy_to_clipboard(&mut self, item: &ClipItem) {
        let Some(ref mut cb) = self.clipboard else {
            return;
        };
        if item.kind == ClipKind::Image {
            if let Some(ref p) = item.image_path {
                if let Ok(img) = image::open(p) {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let raw = rgba.into_raw();
                    self.last_seen_hash = sha256_hex(&raw);
                    let _ = cb.set_image(arboard::ImageData {
                        width: w as usize,
                        height: h as usize,
                        bytes: std::borrow::Cow::Owned(raw),
                    });
                }
            }
        } else {
            self.last_seen_hash = sha256_hex(format!("text:{}", item.content_text).as_bytes());
            let _ = cb.set_text(item.content_text.clone());
        }
        let _ = self.db.touch_clip(item.id);
        self.status_msg = Some("Copied to clipboard".to_string());
        self.reload();
    }
}

impl eframe::App for UnixMemoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_clipboard();
        ctx.request_repaint_after(Duration::from_millis(350));

        ctx.set_visuals(match self.settings.theme {
            ThemeMode::Dark => egui::Visuals::dark(),
            ThemeMode::Light => egui::Visuals::light(),
        });

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Search clipboard history...")
                        .desired_width(ui.available_width() - 90.0),
                );
                if resp.changed() {
                    self.selected_idx = 0;
                    self.reload();
                }
                if ui.button(if self.settings.theme == ThemeMode::Dark { "☀" } else { "🌙" }).clicked() {
                    self.settings.theme = match self.settings.theme {
                        ThemeMode::Dark => ThemeMode::Light,
                        ThemeMode::Light => ThemeMode::Dark,
                    };
                    let _ = self.settings.save();
                }
                if ui.button("⚙").clicked() {
                    self.show_settings = !self.show_settings;
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (label, tab) in [
                    ("All", FilterTab::All),
                    ("📌 Pinned", FilterTab::Pinned),
                    ("Text", FilterTab::Text),
                    ("Image", FilterTab::Image),
                    ("Link", FilterTab::Link),
                ] {
                    if ui.selectable_label(self.active_tab == tab, label).clicked() {
                        self.active_tab = tab;
                        self.selected_idx = 0;
                        self.reload();
                    }
                }
                for folder in self.folders.clone() {
                    if ui
                        .selectable_label(
                            self.active_tab == FilterTab::Folder(folder.id),
                            format!("📁 {}", folder.name),
                        )
                        .clicked()
                    {
                        self.active_tab = FilterTab::Folder(folder.id);
                        self.selected_idx = 0;
                        self.reload();
                    }
                }
                if self.creating_folder {
                    ui.text_edit_singleline(&mut self.new_folder_name);
                    if ui.button("Save").clicked() && !self.new_folder_name.trim().is_empty() {
                        let _ = self.db.create_folder(self.new_folder_name.trim(), "#4F8CFF");
                        self.new_folder_name.clear();
                        self.creating_folder = false;
                        self.reload();
                    }
                } else if ui.button("+ Folder").clicked() {
                    self.creating_folder = true;
                }
            });
            ui.add_space(4.0);
        });

        if self.show_settings {
            egui::Window::new("Memo Settings")
                .collapsible(false)
                .show(ctx, |ui| {
                    if ui.checkbox(&mut self.settings.paused, "Pause clipboard monitoring").changed() {
                        let _ = self.settings.save();
                    }
                    if ui.checkbox(&mut self.settings.autostart, "Start on login").changed() {
                        apply_autostart(self.settings.autostart);
                        let _ = self.settings.save();
                    }
                    if ui.button("Close").clicked() {
                        self.show_settings = false;
                    }
                });
        }

        egui::SidePanel::left("clip_list")
            .default_width(380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, item) in self.items.iter().enumerate() {
                        let selected = idx == self.selected_idx;
                        let mut label = format!("[{}] {}", item.kind.badge_label(), item.preview_line);
                        if item.pinned {
                            label = format!("📌 {}", label);
                        }
                        if ui.selectable_label(selected, label).clicked() {
                            self.selected_idx = idx;
                            self.editing_clip_id = None;
                        }
                    }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(ref msg) = self.status_msg {
                ui.colored_label(egui::Color32::LIGHT_BLUE, msg);
            }
            if let Some(id) = self.editing_clip_id {
                ui.label("Editing clip:");
                ui.add(egui::TextEdit::multiline(&mut self.edit_buffer).desired_rows(12));
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        let h = sha256_hex(format!("text:{}", self.edit_buffer).as_bytes());
                        let _ = self.db.update_clip_text(id, &self.edit_buffer, &h);
                        self.editing_clip_id = None;
                        self.reload();
                    }
                    if ui.button("Cancel").clicked() {
                        self.editing_clip_id = None;
                    }
                });
            } else if let Some(item) = self.items.get(self.selected_idx).cloned() {
                if let Some([r, g, b]) = parse_hex_color(&item.content_text) {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 40.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 6.0, egui::Color32::from_rgb(r, g, b));
                }
                let display = try_pretty_json(&item.content_text).unwrap_or_else(|| item.content_text.clone());
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        ui.monospace(&display);
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Copy to Clipboard").clicked() {
                        self.copy_to_clipboard(&item);
                    }
                    if item.kind != ClipKind::Image && ui.button("Edit").clicked() {
                        self.editing_clip_id = Some(item.id);
                        self.edit_buffer = item.content_text.clone();
                    }
                    if ui.button(if item.pinned { "Unpin" } else { "Pin" }).clicked() {
                        let _ = self.db.toggle_pin(item.id);
                        self.reload();
                    }
                    if ui.button("Delete").clicked() {
                        let _ = self.db.delete_clip(item.id);
                        self.reload();
                    }
                });
                let _ = now_unix();
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("Copy something to see it here.");
                });
            }
        });
    }
}

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([860.0, 540.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Memo",
        options,
        Box::new(|_cc| Ok(Box::new(UnixMemoApp::new()))),
    );
}
