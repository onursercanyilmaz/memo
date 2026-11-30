use crate::config::{db_path, images_dir, Settings};
use crate::db::{detect_text_kind, ClipKind, Database, NewClip};
use crate::unix_platform::{
    frontmost_app_info, has_pasteboard_png, is_pasteboard_concealed, pasteboard_change_count,
    read_pasteboard_files, read_pasteboard_image_png, read_pasteboard_rich_text,
};
use arboard::Clipboard;
use eframe::egui;
use image::{ImageBuffer, ImageEncoder, Rgba};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::BufWriter;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

pub fn sha256_hex(bytes: &[u8]) -> String {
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

pub enum ClipboardCmd {
    UpdateSettings(Settings),
    IgnoreHash(String),
    Shutdown,
}

pub enum ClipboardEvent {
    NewClipCaptured,
}

pub fn start_clipboard_worker(
    initial_settings: Settings,
    ctx: egui::Context,
) -> (Sender<ClipboardCmd>, Receiver<ClipboardEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<ClipboardCmd>();
    let (evt_tx, evt_rx) = mpsc::channel::<ClipboardEvent>();

    thread::spawn(move || {
        let Ok(db) = Database::open(&db_path()) else {
            return;
        };
        let mut clipboard = Clipboard::new().ok();
        let mut settings = initial_settings;
        let mut last_seen_hash = String::new();
        let mut ignore_hash: Option<String> = None;
        let mut last_change_count: isize = if cfg!(target_os = "macos") {
            pasteboard_change_count()
        } else {
            -1
        };

        loop {
            // Drain any pending commands without blocking
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    ClipboardCmd::UpdateSettings(s) => settings = s,
                    ClipboardCmd::IgnoreHash(h) => {
                        ignore_hash = Some(h.clone());
                        last_seen_hash = h;
                    }
                    ClipboardCmd::Shutdown => return,
                }
            }

            if !settings.paused {
                let changed = if cfg!(target_os = "macos") {
                    let cc = pasteboard_change_count();
                    if cc != last_change_count {
                        last_change_count = cc;
                        true
                    } else {
                        false
                    }
                } else {
                    true
                };

                if changed && !is_pasteboard_concealed() {
                    let source_app = frontmost_app_info()
                        .map(|(name, _)| name)
                        .unwrap_or_default();

                    if source_app.is_empty() || !settings.is_app_blacklisted(&source_app) {
                        if let Some(new_clip) = capture_once(
                            &mut clipboard,
                            &settings,
                            &source_app,
                            &mut last_seen_hash,
                            &mut ignore_hash,
                        ) {
                            if db.upsert_clip(new_clip).is_ok() {
                                let _ = db.enforce_retention(
                                    settings.max_items,
                                    settings.retention_days,
                                    Some(&images_dir()),
                                );
                                let _ = evt_tx.send(ClipboardEvent::NewClipCaptured);
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }

            thread::sleep(Duration::from_millis(250));
        }
    });

    (cmd_tx, evt_rx)
}

fn capture_once(
    clipboard: &mut Option<Clipboard>,
    settings: &Settings,
    source_app: &str,
    last_seen_hash: &mut String,
    ignore_hash: &mut Option<String>,
) -> Option<NewClip> {
    // 1. Check files (Finder copies — skip if pasteboard carries an explicit PNG image like Screenshot.app)
    if !has_pasteboard_png() {
        if let Some(files) = read_pasteboard_files() {
            let joined = files.join("\n");
            let hash = sha256_hex(format!("files:{}", joined).as_bytes());
            if ignore_hash.as_deref() == Some(&hash) {
                *ignore_hash = None;
                return None;
            }
            if hash != *last_seen_hash {
                *last_seen_hash = hash.clone();
                let json_paths = serde_json::to_string(&files).ok();
                return Some(NewClip {
                    kind: ClipKind::Files,
                    content_text: joined,
                    html_data: None,
                    rtf_data: None,
                    image_path: None,
                    image_width: 0,
                    image_height: 0,
                    file_paths: json_paths,
                    source_app: source_app.to_string(),
                    content_hash: hash,
                });
            }
            return None;
        }
    }

    // 2. Check native macOS image (public.png / TIFF / NSImage) before text so screenshots
    //    that include empty/placeholder text or >15MB raw Retina RGBA are captured reliably
    if let Some((png_bytes, width, height)) = read_pasteboard_image_png() {
        if png_bytes.len() <= settings.max_image_bytes {
            let hash = sha256_hex(&png_bytes);
            if ignore_hash.as_deref() == Some(&hash) {
                *ignore_hash = None;
                return None;
            }
            if hash != *last_seen_hash {
                *last_seen_hash = hash.clone();
                let img_path = images_dir().join(format!("{}.png", hash));
                if !img_path.exists() {
                    let _ = std::fs::write(&img_path, &png_bytes);
                }
                return Some(NewClip {
                    kind: ClipKind::Image,
                    content_text: format!("Image ({}×{})", width, height),
                    html_data: None,
                    rtf_data: None,
                    image_path: Some(img_path.to_string_lossy().to_string()),
                    image_width: width as i32,
                    image_height: height as i32,
                    file_paths: None,
                    source_app: source_app.to_string(),
                    content_hash: hash,
                });
            }
        }
        return None;
    }

    let cb = clipboard.as_mut()?;

    // 3. Check text
    if let Ok(text) = cb.get_text() {
        if !text.trim().is_empty() && text.len() <= settings.max_text_bytes {
            let hash = sha256_hex(format!("text:{}", text).as_bytes());
            if ignore_hash.as_deref() == Some(&hash) {
                *ignore_hash = None;
                return None;
            }
            if hash != *last_seen_hash {
                *last_seen_hash = hash.clone();
                let kind = detect_text_kind(&text);
                let (html_data, rtf_data) = read_pasteboard_rich_text();
                return Some(NewClip {
                    kind,
                    content_text: text,
                    html_data,
                    rtf_data,
                    image_path: None,
                    image_width: 0,
                    image_height: 0,
                    file_paths: None,
                    source_app: source_app.to_string(),
                    content_hash: hash,
                });
            }
            return None;
        }
    }

    // 4. Cross-platform image fallback (Linux / non-AppKit) — enforce limit on compressed PNG size
    if let Ok(img) = cb.get_image() {
        if img.bytes.len() <= settings.max_image_bytes.saturating_mul(8) {
            if let Some(buf) = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(
                img.width as u32,
                img.height as u32,
                img.bytes.into_owned(),
            ) {
                let mut png_bytes = Vec::new();
                let enc = image::codecs::png::PngEncoder::new(BufWriter::new(&mut png_bytes));
                if enc
                    .write_image(
                        buf.as_raw(),
                        buf.width(),
                        buf.height(),
                        image::ExtendedColorType::Rgba8,
                    )
                    .is_ok()
                    && png_bytes.len() <= settings.max_image_bytes
                {
                    let hash = sha256_hex(&png_bytes);
                    if ignore_hash.as_deref() == Some(&hash) {
                        *ignore_hash = None;
                        return None;
                    }
                    if hash != *last_seen_hash {
                        *last_seen_hash = hash.clone();
                        let img_path = images_dir().join(format!("{}.png", hash));
                        if !img_path.exists() {
                            if let Ok(f) = File::create(&img_path) {
                                use std::io::Write;
                                let _ = BufWriter::new(f).write_all(&png_bytes);
                            }
                        }
                        return Some(NewClip {
                            kind: ClipKind::Image,
                            content_text: format!("Image ({}×{})", img.width, img.height),
                            html_data: None,
                            rtf_data: None,
                            image_path: Some(img_path.to_string_lossy().to_string()),
                            image_width: img.width as i32,
                            image_height: img.height as i32,
                            file_paths: None,
                            source_app: source_app.to_string(),
                            content_hash: hash,
                        });
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sha256_hex_deterministic() {
        let h1 = sha256_hex(b"hello memo");
        let h2 = sha256_hex(b"hello memo");
        let h3 = sha256_hex(b"hello memo!");
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }
}
