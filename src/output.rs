//! Output: the cropped picture with its arrows, PNG, and where files go. The clipboard and the
//! folder picker are each system's own (win/files.rs, mac/files.rs).

use crate::draw::{draw_mark, Mark};
use std::path::PathBuf;

#[cfg(target_os = "macos")]
pub use crate::mac::files::*;
#[cfg(windows)]
pub use crate::win::files::*;

/// A picture of part of the screen. Pixels are BGRA, top row first; (x, y) is its place on the
/// virtual screen.
pub struct Shot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
}

/// How many pixels the pictures have to the point, in percent (200 on a Retina screen); it is
/// written into the PNG. 0 leaves it out, as on Windows.
pub static PNG_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub struct Image {
    pub w: u32,
    pub h: u32,
    /// BGRA, top row first.
    pub px: Vec<u8>,
}

/// Cuts the rectangle (l, t, r, b) out of the shot and draws the arrows over it.
pub fn crop(shot: &Shot, l: i32, t: i32, r: i32, b: i32, arrows: &[Mark]) -> Option<Image> {
    let l = l.clamp(0, shot.w);
    let r = r.clamp(0, shot.w);
    let t = t.clamp(0, shot.h);
    let b = b.clamp(0, shot.h);
    if r <= l || b <= t {
        return None;
    }
    let (w, h) = ((r - l) as usize, (b - t) as usize);
    let mut px = vec![0u8; w * h * 4];
    let sw = shot.w as usize;
    for row in 0..h {
        let s = ((t as usize + row) * sw + l as usize) * 4;
        px[row * w * 4..(row + 1) * w * 4].copy_from_slice(&shot.px[s..s + w * 4]);
    }
    if !arrows.is_empty() {
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(&mut px, w as u32, h as u32) {
            for a in arrows {
                draw_mark(&mut pm, a, l as f32, t as f32);
            }
        }
    }
    Some(Image { w: w as u32, h: h as u32, px })
}

/// Lossless PNG (RGB, 8 bits per channel).
pub fn encode_png(img: &Image) -> Option<Vec<u8>> {
    let mut rgb = Vec::with_capacity(img.w as usize * img.h as usize * 3);
    for p in img.px.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        // (lossless either way; the fast setting saves a 4K picture several times quicker for a
        // slightly larger file)
        enc.set_compression(png::Compression::Fast);
        // (a Retina picture says so, as the Mac's own screenshots do, and shows at its real size)
        let scale = PNG_SCALE.load(std::sync::atomic::Ordering::Relaxed);
        if scale > 100 {
            let ppm = (72.0 * scale as f64 / 100.0 / 0.0254).round() as u32;
            enc.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        }
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(&rgb).ok()?;
    }
    Some(out)
}

/// "Screenshot 7.png": one more than the highest number already used in the folder by files
/// named "<prefix> <number>" (whatever their extension), starting from 1.
pub fn numbered(dir: &std::path::Path, prefix: &str, ext: &str) -> String {
    let want = prefix.to_lowercase() + " ";
    let mut top = 0u32;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
            if let Some(n) = stem.strip_prefix(&want).and_then(|n| n.trim().parse::<u32>().ok()) {
                top = top.max(n);
            }
        }
    }
    format!("{} {}.{}", prefix, top + 1, ext)
}

/// Where the next file goes: the folder chosen in the panel under the next free number, or,
/// with "Ask where to save each file" on, wherever the system's save dialog is told (it opens
/// in that folder with that name filled in). None when the dialog was cancelled.
/// `owner` is the window the dialog belongs to (0 for none).
#[cfg_attr(target_os = "macos", allow(dead_code))] // (the Mac does not ask yet)
pub fn target(videos: bool, prefix: &str, ext: &str, owner: isize) -> Option<PathBuf> {
    let dir = if videos { videos_dir() } else { pictures_dir() };
    let name = numbered(&dir, prefix, ext);
    if crate::config::get().ask_save {
        save_dialog(&dir, &name, ext, owner)
    } else {
        Some(dir.join(name))
    }
}

fn chosen(dir: &str) -> Option<PathBuf> {
    // (the test runs keep their files out of the real folders: SKYSHOT_OUT_DIR)
    if let Some(d) = std::env::var_os("SKYSHOT_OUT_DIR") {
        return Some(PathBuf::from(d));
    }
    if dir.is_empty() {
        return None;
    }
    let p = PathBuf::from(dir);
    std::fs::create_dir_all(&p).ok().map(|_| p)
}

/// Where screenshots go: the folder chosen in the panel, or Pictures\Skyshot.
pub fn pictures_dir() -> PathBuf {
    chosen(&crate::config::get().shots_dir).unwrap_or_else(|| default_dir(false))
}

/// Where recordings go: the folder chosen in the panel, or Videos\Skyshot.
pub fn videos_dir() -> PathBuf {
    chosen(&crate::config::get().videos_dir).unwrap_or_else(|| default_dir(true))
}
