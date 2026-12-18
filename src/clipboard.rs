use crate::config::{images_dir, Settings};
use crate::db::{detect_text_kind, expand_snippet_variables, ClipItem, ClipKind, NewClip};
use image::{ImageBuffer, ImageEncoder, Rgba};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::File;
use std::io::BufWriter;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_BITFIELDS, BI_RGB};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

static IGNORE_NEXT_UPDATE: AtomicBool = AtomicBool::new(false);

pub fn mark_ignore_next_update() {
    IGNORE_NEXT_UPDATE.store(true, Ordering::SeqCst);
}

pub fn take_ignore_next_update() -> bool {
    IGNORE_NEXT_UPDATE.swap(false, Ordering::SeqCst)
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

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

pub fn sha256_text(text: &str) -> String {
    sha256_hex(format!("text:{}", text).as_bytes())
}

pub fn read_current_clipboard_text(hwnd: HWND) -> Option<String> {
    if !open_clipboard_with_retry(hwnd) {
        return None;
    }
    let text = read_utf16_clipboard(CF_UNICODETEXT.0 as u32);
    unsafe {
        let _ = CloseClipboard();
    }
    text
}

pub fn write_merged_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    if !open_clipboard_with_retry(hwnd) {
        return false;
    }
    mark_ignore_next_update();
    unsafe {
        let _ = EmptyClipboard();
    }
    set_utf16_clipboard(CF_UNICODETEXT.0 as u32, text);
    unsafe {
        let _ = CloseClipboard();
    }
    true
}

pub fn active_process_name() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return String::new();
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return String::new();
        }
        let full = OsString::from_wide(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string()
    }
}

fn open_clipboard_with_retry(hwnd: HWND) -> bool {
    for _ in 0..3 {
        if unsafe { OpenClipboard(hwnd) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    false
}

fn cached_format(slot: &OnceLock<u32>, name: &str) -> u32 {
    *slot.get_or_init(|| unsafe {
        RegisterClipboardFormatW(PCWSTR(to_wide_null(name).as_ptr()))
    })
}

fn fmt_exclude() -> u32 {
    static F: OnceLock<u32> = OnceLock::new();
    cached_format(&F, "ExcludeClipboardContentFromMonitorProcessing")
}
fn fmt_ignore() -> u32 {
    static F: OnceLock<u32> = OnceLock::new();
    cached_format(&F, "Clipboard Viewer Ignore")
}
fn fmt_history() -> u32 {
    static F: OnceLock<u32> = OnceLock::new();
    cached_format(&F, "CanIncludeInClipboardHistory")
}
fn fmt_html() -> u32 {
    static F: OnceLock<u32> = OnceLock::new();
    cached_format(&F, "HTML Format")
}
fn fmt_rtf() -> u32 {
    static F: OnceLock<u32> = OnceLock::new();
    cached_format(&F, "Rich Text Format")
}

fn should_exclude_clipboard() -> bool {
    unsafe {
        let f_exclude = fmt_exclude();
        if f_exclude != 0 && IsClipboardFormatAvailable(f_exclude).is_ok() {
            return true;
        }

        let f_ignore = fmt_ignore();
        if f_ignore != 0 && IsClipboardFormatAvailable(f_ignore).is_ok() {
            return true;
        }

        let f_history = fmt_history();
        if f_history != 0 && IsClipboardFormatAvailable(f_history).is_ok() {
            if let Ok(h) = GetClipboardData(f_history) {
                let ptr = GlobalLock(HGLOBAL(h.0));
                if !ptr.is_null() {
                    let size = GlobalSize(HGLOBAL(h.0));
                    let allow = if size >= 4 {
                        *(ptr as *const u32) != 0
                    } else {
                        true
                    };
                    let _ = GlobalUnlock(HGLOBAL(h.0));
                    if !allow {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn read_clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    unsafe {
        if IsClipboardFormatAvailable(format).is_err() {
            return None;
        }
        let handle = GetClipboardData(format).ok()?;
        let hglobal = HGLOBAL(handle.0);
        let size = GlobalSize(hglobal);
        if size == 0 {
            return None;
        }
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr as *const u8, size);
        let out = slice.to_vec();
        let _ = GlobalUnlock(hglobal);
        Some(out)
    }
}

fn read_utf16_clipboard(format: u32) -> Option<String> {
    let bytes = read_clipboard_bytes(format)?;
    if bytes.len() < 2 {
        return None;
    }
    let u16_slice: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&v| v != 0)
        .collect();
    let s = String::from_utf16_lossy(&u16_slice);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn read_utf8_clipboard(format: u32) -> Option<String> {
    if format == 0 {
        return None;
    }
    let bytes = read_clipboard_bytes(format)?;
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s = String::from_utf8_lossy(&bytes[..end]).to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn read_hdrop_files() -> Option<Vec<String>> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_err() {
            return None;
        }
        let handle = GetClipboardData(CF_HDROP.0 as u32).ok()?;
        let hdrop = HDROP(handle.0);
        let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
        if count == 0 {
            return None;
        }
        let mut files = Vec::with_capacity(count as usize);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            DragQueryFileW(hdrop, i, Some(&mut buf));
            let s = OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .to_string();
            files.push(s);
        }
        if files.is_empty() {
            None
        } else {
            Some(files)
        }
    }
}

fn decode_dib_to_rgba(dib: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let hdr = unsafe { &*(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let width = hdr.biWidth;
    let height_raw = hdr.biHeight;
    let height = height_raw.abs();
    let top_down = height_raw < 0;
    if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
        return None;
    }
    let bpp = hdr.biBitCount;
    let comp = hdr.biCompression;
    if comp != BI_RGB.0 && comp != BI_BITFIELDS.0 {
        return None;
    }

    let mut offset = hdr.biSize as usize;
    if comp == BI_BITFIELDS.0 && hdr.biSize == 40 {
        offset += 12;
    } else if bpp <= 8 {
        let colors = if hdr.biClrUsed > 0 {
            hdr.biClrUsed as usize
        } else {
            1usize << bpp
        };
        offset += colors * 4;
    }
    if offset >= dib.len() {
        return None;
    }
    let pixels = &dib[offset..];
    let stride = (((width as usize * bpp as usize) + 31) / 32) * 4;
    let needed = stride * height as usize;
    if pixels.len() < needed {
        return None;
    }

    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height as usize {
        let src_y = if top_down {
            y
        } else {
            (height as usize) - 1 - y
        };
        let row = &pixels[src_y * stride..(src_y + 1) * stride];
        for x in 0..width as usize {
            let dst = (y * width as usize + x) * 4;
            match bpp {
                32 => {
                    let s = x * 4;
                    rgba[dst] = row[s + 2];
                    rgba[dst + 1] = row[s + 1];
                    rgba[dst + 2] = row[s];
                    rgba[dst + 3] = if row[s + 3] == 0 { 255 } else { row[s + 3] };
                }
                24 => {
                    let s = x * 3;
                    rgba[dst] = row[s + 2];
                    rgba[dst + 1] = row[s + 1];
                    rgba[dst + 2] = row[s];
                    rgba[dst + 3] = 255;
                }
                _ => return None,
            }
        }
    }
    Some((width, height, rgba))
}

pub enum RawClipboard {
    Files {
        files: Vec<String>,
        source_app: String,
    },
    Text {
        text: String,
        html_data: Option<String>,
        rtf_data: Option<String>,
        source_app: String,
    },
    Image {
        dib: Vec<u8>,
        source_app: String,
    },
}

pub fn read_raw_clipboard(hwnd: HWND, settings: &Settings) -> Option<RawClipboard> {
    if settings.paused {
        return None;
    }
    if take_ignore_next_update() {
        return None;
    }
    let source_app = active_process_name();
    if !source_app.is_empty() && settings.is_app_blacklisted(&source_app) {
        return None;
    }
    if !open_clipboard_with_retry(hwnd) {
        return None;
    }

    let result = (|| -> Option<RawClipboard> {
        if should_exclude_clipboard() {
            return None;
        }

        if let Some(files) = read_hdrop_files() {
            return Some(RawClipboard::Files { files, source_app });
        }

        if let Some(text) = read_utf16_clipboard(CF_UNICODETEXT.0 as u32) {
            if text.len() > settings.max_text_bytes {
                return None;
            }
            let html_data = read_utf8_clipboard(fmt_html());
            let rtf_data = read_utf8_clipboard(fmt_rtf());
            return Some(RawClipboard::Text {
                text,
                html_data,
                rtf_data,
                source_app,
            });
        }

        if let Some(dib) = read_clipboard_bytes(CF_DIB.0 as u32) {
            if dib.len() > settings.max_image_bytes {
                return None;
            }
            return Some(RawClipboard::Image { dib, source_app });
        }

        None
    })();

    unsafe {
        let _ = CloseClipboard();
    }
    result
}

pub fn process_raw_clipboard(raw: RawClipboard) -> Option<NewClip> {
    match raw {
        RawClipboard::Files { files, source_app } => {
            let joined = files.join("\n");
            let hash = sha256_hex(format!("files:{}", joined).as_bytes());
            let summary = if files.len() == 1 {
                files[0].clone()
            } else {
                format!("{} dosya: {}", files.len(), files[0])
            };
            Some(NewClip {
                kind: ClipKind::Files,
                content_text: summary,
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: Some(joined),
                source_app,
                content_hash: hash,
            })
        }
        RawClipboard::Text {
            text,
            html_data,
            rtf_data,
            source_app,
        } => {
            let kind = detect_text_kind(&text);
            let hash = sha256_hex(format!("text:{}", text).as_bytes());
            Some(NewClip {
                kind,
                content_text: text,
                html_data,
                rtf_data,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app,
                content_hash: hash,
            })
        }
        RawClipboard::Image { dib, source_app } => {
            let (w, h, rgba) = decode_dib_to_rgba(&dib)?;
            let hash = sha256_hex(&rgba);
            let img_path = images_dir().join(format!("{}.png", hash));
            if !img_path.exists() {
                if let Ok(file) = File::create(&img_path) {
                    let writer = BufWriter::new(file);
                    let encoder = image::codecs::png::PngEncoder::new_with_quality(
                        writer,
                        image::codecs::png::CompressionType::Fast,
                        image::codecs::png::FilterType::NoFilter,
                    );
                    let _ = encoder.write_image(
                        &rgba,
                        w as u32,
                        h as u32,
                        image::ExtendedColorType::Rgba8,
                    );
                }
            }
            Some(NewClip {
                kind: ClipKind::Image,
                content_text: format!("Görsel ({}×{})", w, h),
                html_data: None,
                rtf_data: None,
                image_path: Some(img_path.to_string_lossy().to_string()),
                image_width: w,
                image_height: h,
                file_paths: None,
                source_app,
                content_hash: hash,
            })
        }
    }
}

fn alloc_global_bytes(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            let _ = GlobalFree(hglobal);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        let _ = GlobalUnlock(hglobal);
        Some(hglobal)
    }
}

fn set_utf16_clipboard(format: u32, text: &str) {
    let wide = to_wide_null(text);
    let bytes = unsafe {
        std::slice::from_raw_parts(
            wide.as_ptr() as *const u8,
            wide.len() * std::mem::size_of::<u16>(),
        )
    };
    if let Some(h) = alloc_global_bytes(bytes) {
        unsafe {
            let _ = SetClipboardData(format, HANDLE(h.0));
        }
    }
}

fn set_utf8_clipboard(format: u32, text: &str) {
    if format == 0 {
        return;
    }
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    if let Some(h) = alloc_global_bytes(&bytes) {
        unsafe {
            let _ = SetClipboardData(format, HANDLE(h.0));
        }
    }
}

pub fn write_clip_to_clipboard(hwnd: HWND, item: &ClipItem, plain_only: bool) -> bool {
    if !open_clipboard_with_retry(hwnd) {
        return false;
    }
    mark_ignore_next_update();
    unsafe {
        let _ = EmptyClipboard();
    }

    let ok = match item.kind {
        ClipKind::Image => {
            if let Some(ref path) = item.image_path {
                if let Ok(img) = image::open(path) {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let dib = encode_rgba_to_dib(w as i32, h as i32, &rgba);
                    if let Some(hglobal) = alloc_global_bytes(&dib) {
                        unsafe {
                            let _ = SetClipboardData(CF_DIB.0 as u32, HANDLE(hglobal.0));
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        }
        ClipKind::Files => {
            if let Some(ref paths_str) = item.file_paths {
                let mut wide_list: Vec<u16> = Vec::new();
                for line in paths_str.lines().filter(|l| !l.trim().is_empty()) {
                    wide_list.extend(line.encode_utf16());
                    wide_list.push(0);
                }
                wide_list.push(0);
                let df_size = std::mem::size_of::<DROPFILES>();
                let total = df_size + wide_list.len() * 2;
                let mut buf = vec![0u8; total];
                let df = unsafe { &mut *(buf.as_mut_ptr() as *mut DROPFILES) };
                df.pFiles = df_size as u32;
                df.fWide = true.into();
                let src = unsafe {
                    std::slice::from_raw_parts(wide_list.as_ptr() as *const u8, wide_list.len() * 2)
                };
                buf[df_size..].copy_from_slice(src);
                if let Some(hglobal) = alloc_global_bytes(&buf) {
                    unsafe {
                        let _ = SetClipboardData(CF_HDROP.0 as u32, HANDLE(hglobal.0));
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            }
        }
        _ => {
            let final_text = expand_snippet_variables(&item.content_text);
            set_utf16_clipboard(CF_UNICODETEXT.0 as u32, &final_text);
            if !plain_only && final_text == item.content_text {
                if let Some(ref html) = item.html_data {
                    let fmt_html = unsafe {
                        RegisterClipboardFormatW(PCWSTR(to_wide_null("HTML Format").as_ptr()))
                    };
                    set_utf8_clipboard(fmt_html, html);
                }
                if let Some(ref rtf) = item.rtf_data {
                    let fmt_rtf = unsafe {
                        RegisterClipboardFormatW(PCWSTR(to_wide_null("Rich Text Format").as_ptr()))
                    };
                    set_utf8_clipboard(fmt_rtf, rtf);
                }
            }
            true
        }
    };

    unsafe {
        let _ = CloseClipboard();
    }
    ok
}

fn encode_rgba_to_dib(w: i32, h: i32, rgba: &ImageBuffer<Rgba<u8>, Vec<u8>>) -> Vec<u8> {
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let row_bytes = (w as usize) * 4;
    let mut buf = vec![0u8; hdr_size + row_bytes * (h as usize)];
    let hdr = unsafe { &mut *(buf.as_mut_ptr() as *mut BITMAPINFOHEADER) };
    hdr.biSize = hdr_size as u32;
    hdr.biWidth = w;
    hdr.biHeight = h; // bottom-up
    hdr.biPlanes = 1;
    hdr.biBitCount = 32;
    hdr.biCompression = BI_RGB.0;

    let raw = rgba.as_raw();
    for y in 0..h as usize {
        let dst_y = (h as usize) - 1 - y;
        let dst_row = &mut buf[hdr_size + dst_y * row_bytes..hdr_size + (dst_y + 1) * row_bytes];
        let src_row = &raw[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..w as usize {
            let i = x * 4;
            dst_row[i] = src_row[i + 2];
            dst_row[i + 1] = src_row[i + 1];
            dst_row[i + 2] = src_row[i];
            dst_row[i + 3] = src_row[i + 3];
        }
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dib_rgba_roundtrip() {
        let img = ImageBuffer::from_fn(2, 2, |x, y| {
            Rgba([
                (x * 50 + 10) as u8,
                (y * 80 + 20) as u8,
                120,
                255,
            ])
        });
        let dib = encode_rgba_to_dib(2, 2, &img);
        let (w, h, decoded) = decode_dib_to_rgba(&dib).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, img.into_raw());
    }
}
