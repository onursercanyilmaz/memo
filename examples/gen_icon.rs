use image::{ImageBuffer, ImageEncoder, Rgba};
use std::fs::{self, File};
use std::io::{BufWriter, Write};

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn blend_pixel(dst: &mut Rgba<u8>, sr: u8, sg: u8, sb: u8, sa: f32) {
    let a = sa.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    dst[0] = (sr as f32 * a + dst[0] as f32 * inv).round() as u8;
    dst[1] = (sg as f32 * a + dst[1] as f32 * inv).round() as u8;
    dst[2] = (sb as f32 * a + dst[2] as f32 * inv).round() as u8;
    dst[3] = ((a + (dst[3] as f32 / 255.0) * inv) * 255.0).round().min(255.0) as u8;
}

fn rounded_rect_sdf(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = (x1 - x0) * 0.5 - r;
    let hy = (y1 - y0) * 0.5 - r;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let out = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    let inn = dx.max(dy).min(0.0);
    out + inn - r
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let proj_x = ax + t * vx;
    let proj_y = ay + t * vy;
    ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
}

fn render_logo(size: u32) -> ImageBuffer<Rgba<u8>, Vec<u8>> {
    let s = size as f32;
    let mut img = ImageBuffer::from_pixel(size, size, Rgba([0, 0, 0, 0]));

    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 + 0.5) / s;
            let py = (y as f32 + 0.5) / s;

            let d_bg = rounded_rect_sdf(px, py, 0.06, 0.06, 0.94, 0.94, 0.22);
            let aa_bg = (0.5 - d_bg * s).clamp(0.0, 1.0);
            if aa_bg > 0.0 {
                let t = ((px + py) * 0.5).clamp(0.0, 1.0);
                let r = lerp(59.0, 99.0, t).round() as u8;
                let g = lerp(130.0, 102.0, t).round() as u8;
                let b = lerp(246.0, 241.0, t).round() as u8;
                blend_pixel(img.get_pixel_mut(x, y), r, g, b, aa_bg);
            }

            let d_back = rounded_rect_sdf(px, py, 0.26, 0.19, 0.80, 0.77, 0.08);
            let aa_back = (0.5 - d_back * s).clamp(0.0, 1.0);
            if aa_back > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), 255, 255, 255, aa_back * 0.28);
            }

            let d_card = rounded_rect_sdf(px, py, 0.20, 0.25, 0.74, 0.83, 0.08);
            let aa_card = (0.5 - d_card * s).clamp(0.0, 1.0);
            if aa_card > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), 248, 250, 255, aa_card);
            }

            let d_clip = rounded_rect_sdf(px, py, 0.36, 0.20, 0.58, 0.30, 0.045);
            let aa_clip = (0.5 - d_clip * s).clamp(0.0, 1.0);
            if aa_clip > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), 30, 58, 138, aa_clip);
            }

            let stroke = 0.042;
            let d1 = dist_to_segment(px, py, 0.32, 0.69, 0.32, 0.43);
            let d2 = dist_to_segment(px, py, 0.32, 0.43, 0.47, 0.58);
            let d3 = dist_to_segment(px, py, 0.47, 0.58, 0.62, 0.43);
            let d4 = dist_to_segment(px, py, 0.62, 0.43, 0.62, 0.69);
            let d_m = d1.min(d2).min(d3).min(d4) - stroke;
            let aa_m = (0.5 - d_m * s).clamp(0.0, 1.0);
            if aa_m > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), 59, 108, 240, aa_m);
            }
        }
    }
    img
}

fn encode_png(img: &ImageBuffer<Rgba<u8>, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
    out
}

/// Standard 32-bit BGRA DIB + 1-bit AND mask for universal Windows ICO compatibility
fn encode_ico_bmp(img: &ImageBuffer<Rgba<u8>, Vec<u8>>) -> Vec<u8> {
    let w = img.width();
    let h = img.height();
    let mask_stride = (((w + 31) / 32) * 4) as usize;
    let mut out = Vec::with_capacity(40 + (w * h * 4) as usize + mask_stride * h as usize);

    // BITMAPINFOHEADER (40 bytes) — biHeight is 2 * h (XOR + AND mask)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&((h * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bpp
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    // Bottom-up BGRA pixels
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.get_pixel(x, y);
            out.push(p[2]);
            out.push(p[1]);
            out.push(p[0]);
            out.push(p[3]);
        }
    }
    // 1-bit AND mask (bottom-up, 0 = opaque/alpha-blended)
    out.resize(out.len() + mask_stride * h as usize, 0);
    out
}

fn main() {
    fs::create_dir_all("assets").unwrap();

    let logo_256 = render_logo(256);
    fs::write("assets/memo.png", encode_png(&logo_256)).unwrap();

    let frames = [
        (16u32, encode_ico_bmp(&render_logo(16))),
        (32u32, encode_ico_bmp(&render_logo(32))),
        (48u32, encode_ico_bmp(&render_logo(48))),
        (256u32, encode_png(&logo_256)),
    ];

    let mut ico = BufWriter::new(File::create("assets/memo.ico").unwrap());
    ico.write_all(&0u16.to_le_bytes()).unwrap();
    ico.write_all(&1u16.to_le_bytes()).unwrap();
    ico.write_all(&(frames.len() as u16).to_le_bytes()).unwrap();

    let mut offset = 6u32 + (frames.len() as u32) * 16;
    for (sz, data) in &frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.write_all(&[dim, dim, 0, 0]).unwrap();
        ico.write_all(&1u16.to_le_bytes()).unwrap();
        ico.write_all(&32u16.to_le_bytes()).unwrap();
        ico.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        ico.write_all(&offset.to_le_bytes()).unwrap();
        offset += data.len() as u32;
    }
    for (_, data) in &frames {
        ico.write_all(data).unwrap();
    }
    println!("Generated standard DIB+PNG assets/memo.ico and assets/memo.png");
}
