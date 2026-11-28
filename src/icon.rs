//! The Skyshot icon, drawn in code from SVG-style path data on a 64 x 64 grid, so the tray icon,
//! the logo in the panel and the .ico file all come from one drawing.

use crate::draw::col;
use tiny_skia::*;

pub enum Fill {
    /// A linear gradient from (x1, y1) to (x2, y2) with (offset, colour) stops.
    Lin(f32, f32, f32, f32, &'static [(f32, u32)]),
}

pub struct Shape(pub &'static str, pub Fill);

/// Path data with the absolute commands M, L, C, Q and Z.
fn parse(d: &str) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let mut cmd = ' ';
    let mut nums: Vec<f32> = Vec::new();
    let flush = |cmd: char, n: &mut Vec<f32>, pb: &mut PathBuilder| {
        match cmd {
            'M' if n.len() >= 2 => pb.move_to(n[0], n[1]),
            'L' if n.len() >= 2 => pb.line_to(n[0], n[1]),
            'Q' if n.len() >= 4 => pb.quad_to(n[0], n[1], n[2], n[3]),
            'C' if n.len() >= 6 => pb.cubic_to(n[0], n[1], n[2], n[3], n[4], n[5]),
            'Z' => pb.close(),
            _ => {}
        }
        n.clear();
    };
    let mut tok = String::new();
    for ch in d.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphabetic() || ch == ' ' || ch == ',' {
            if !tok.is_empty() {
                nums.push(tok.parse().ok()?);
                tok.clear();
            }
            if ch.is_ascii_alphabetic() {
                flush(cmd, &mut nums, &mut pb);
                cmd = ch;
            }
        } else {
            tok.push(ch);
        }
    }
    flush(cmd, &mut nums, &mut pb);
    pb.finish()
}

/// Draws the shapes in a square of `size` with its top-left corner at (x, y).
pub fn draw_shapes(pm: &mut PixmapMut, shapes: &[Shape], x: f32, y: f32, size: f32) {
    let k = size / 64.0;
    let t = Transform::from_scale(k, k).post_translate(x, y);
    for Shape(d, fill) in shapes {
        let Some(path) = parse(d) else { continue };
        let p = match fill {
            Fill::Lin(x1, y1, x2, y2, stops) => {
                let mut p = Paint::default();
                p.anti_alias = true;
                let stops = stops.iter().map(|(o, c)| GradientStop::new(*o, col(*c, 255))).collect();
                if let Some(sh) = LinearGradient::new(
                    Point::from_xy(*x1, *y1),
                    Point::from_xy(*x2, *y2),
                    stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    p.shader = sh;
                }
                p
            }
        };
        pm.fill_path(&path, &p, FillRule::Winding, t, None);
    }
}

/// The icon: a bare feather, blue at the quill and teal at the tip.
pub fn logo() -> Vec<Shape> {
    const GRADIENT: &[(f32, u32)] = &[(0.0, 0x2f6dff), (0.55, 0x1fa8f5), (1.0, 0x12c8c0)];
    vec![
        Shape(
            "M 11 57 L 19.91 43.59 Q 22.8 40.14 26.94 40.35 L 51.37 11.24 C 52.37 18.61 49.63 31.98 42.21 38.8 L 32.19 39.53 L 38.85 41.86 C 34.48 45.37 25.13 44.05 21.38 47.43 Z",
            Fill::Lin(11.0, 57.0, 51.0, 7.0, GRADIENT),
        ),
        Shape(
            "M 51 7.01 C 43.84 6.22 37.3 8.56 32.67 12.52 L 33.15 22.06 L 29.55 15.77 C 24.57 21.39 21.08 30.21 20.29 37.38 Q 24.32 38.8 26.57 36.12 Z",
            Fill::Lin(11.0, 57.0, 51.0, 7.0, GRADIENT),
        ),
    ]
}

/// How much the feather is enlarged for the tray and the .ico, where it should fill the square
/// (on its 64 grid it spans about 41 x 50, centred).
pub const ZOOM: f32 = 1.24;

/// Writes a Windows .ico with the icon at the usual sizes (`skyshot --make-ico file.ico`).
pub fn make_ico(path: &str) {
    let sizes = [256u32, 64, 48, 32, 24, 20, 16];
    let shapes = logo();
    let mut images: Vec<Vec<u8>> = Vec::new();
    for size in sizes {
        let Some(mut pix) = Pixmap::new(size, size) else { return };
        let off = -(ZOOM - 1.0) / 2.0 * size as f32;
        draw_shapes(&mut pix.as_mut(), &shapes, off, off, size as f32 * ZOOM);
        // The surface is premultiplied BGRA; PNG wants straight RGBA.
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        for p in pix.data().as_chunks::<4>().0 {
            let a = p[3] as u32;
            let un = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a / 2) / a).min(255) as u8 };
            rgba.extend_from_slice(&[un(p[2]), un(p[1]), un(p[0]), p[3]]);
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, size, size);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let Ok(mut wr) = enc.write_header() else { return };
            if wr.write_image_data(&rgba).is_err() {
                return;
            }
        }
        images.push(out);
    }
    let mut ico: Vec<u8> = vec![0, 0, 1, 0];
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (size, img) in sizes.iter().zip(&images) {
        let b = if *size >= 256 { 0 } else { *size as u8 };
        ico.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        ico.extend_from_slice(img);
    }
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, ico);
}

/// A sheet of the icon at several sizes on a dark and a light ground.
pub fn selftest(path: &str) {
    let n = 1;
    let (w, h) = (760u32, 30 + n as u32 * 150);
    let Some(mut pix) = Pixmap::new(w, h) else { return };
    {
        let mut pm = pix.as_mut();
        crate::draw::fill_rect(&mut pm, 0.0, 0.0, 380.0, h as f32, 0x1f2228, 255);
        crate::draw::fill_rect(&mut pm, 380.0, 0.0, 380.0, h as f32, 0xe9ecf1, 255);
        for i in 0..n {
            let shapes = logo();
            for half in 0..2 {
                let mut x = 20.0 + half as f32 * 380.0;
                let y = 20.0 + i as f32 * 150.0;
                for size in [128.0, 64.0, 48.0, 32.0, 24.0, 16.0] {
                    draw_shapes(&mut pm, &shapes, x, y, size);
                    x += size + 14.0;
                }
            }
        }
    }
    let img = crate::output::Image { w, h, px: pix.data().to_vec() };
    if let Some(d) = crate::output::encode_png(&img) {
        let _ = std::fs::write(path, d);
    }
}
