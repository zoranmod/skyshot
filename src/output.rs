//! Output: the cropped picture with its arrows, PNG, and where files go. The clipboard and the
//! folder picker are each system's own (win/files.rs, mac/files.rs).

use crate::draw::Mark;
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

#[derive(Clone)]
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
    // The marks are drawn where the overlay draws them: at the screen's own coordinates, kept
    // to the selection; the rectangle is cut out of that. Drawn on the cut-out piece instead, a
    // smooth edge came out a shade different in a pixel or two. They are drawn on the top left
    // part of the picture that holds the selection and every mark whole, with room to spare
    // (`marked_part`): the same coordinates, nothing cut off that the whole picture keeps, so
    // the same pixels, without a copy of the whole screen (all of a 4K screen for a small
    // area with one arrow; three screens of it with three monitors).
    let (mut marked, mut mw): (Vec<u8>, usize) = (Vec::new(), sw);
    if !arrows.is_empty() {
        let (gw, gh) = marked_part(shot.w, shot.h, r, b, arrows);
        marked = Vec::with_capacity(gw * gh * 4);
        for row in shot.px.chunks_exact(sw * 4).take(gh) {
            marked.extend_from_slice(&row[..gw * 4]);
        }
        mw = gw;
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(&mut marked, gw as u32, gh as u32) {
            // (the spotlights dim the rest of the picture, under everything else drawn on it)
            crate::draw::draw_spots(&mut pm, arrows, (l as f32, t as f32, r as f32, b as f32), 0.0, 0.0, 1.0);
            crate::draw::draw_marks_in(&mut pm, arrows, 0.0, 0.0, |_| 1.0, Some((l, t, r, b)));
        }
    }
    let from: &[u8] = if marked.is_empty() { &shot.px } else { &marked };
    for row in 0..h {
        let s = ((t as usize + row) * mw + l as usize) * 4;
        px[row * w * 4..(row + 1) * w * 4].copy_from_slice(&from[s..s + w * 4]);
    }
    Some(Image { w: w as u32, h: h as u32, px })
}

/// The width and height of the top left part of a picture of `sw` x `sh` that marks are drawn
/// on for `crop`: past the selection's right and bottom edges (`r`, `b`) and past all that
/// each mark can reach, with room to spare; the whole picture where that is further than its
/// edge, or a mark's place cannot be told.
fn marked_part(sw: i32, sh: i32, r: i32, b: i32, marks: &[Mark]) -> (usize, usize) {
    let (mut right, mut bottom) = (r as f32, b as f32);
    for m in marks {
        let (_, _, mut mr, mut mb) = m.bbox();
        // (how far a stroke, a head, a shadow or text can stand out from its box, and more)
        let size = match m {
            Mark::Arrow(a) => {
                let (cx, cy) = a.ctrl();
                (mr, mb) = (mr.max(cx), mb.max(cy));
                a.width
            }
            Mark::Rect { width, .. } | Mark::Shape { width, .. } => *width,
            Mark::Pen { width, marker, .. } => crate::draw::pen_width(*width, *marker),
            Mark::Text { px, .. } | Mark::Callout { px, .. } | Mark::Label { px, .. } => *px,
            Mark::Step { r, .. } => *r,
            Mark::Lens { l, t, r, b, sx, sy } => {
                (mr, mb) = (mr.max(*sx + (r - l).abs() + (b - t).abs()), mb.max(*sy + (r - l).abs() + (b - t).abs()));
                0.0
            }
            Mark::Blur { .. } | Mark::BlurShape { .. } | Mark::Pixel { .. } | Mark::Cover { .. } | Mark::Spot { .. } => 0.0,
        };
        let reach = 64.0 + 8.0 * size;
        let (mr, mb) = (mr + reach, mb + reach);
        if !(mr.is_finite() && mb.is_finite()) {
            return (sw as usize, sh as usize);
        }
        (right, bottom) = (right.max(mr), bottom.max(mb));
    }
    ((right.ceil() as i64).clamp(r as i64, sw as i64) as usize, (bottom.ceil() as i64).clamp(b as i64, sh as i64) as usize)
}

/// Makes everything outside the freeform outline `pts` (in the picture's own pixels)
/// see-through: alpha 0 and white there, so that whatever ignores the alpha shows white; along
/// the edge the alpha is how much of the pixel is inside, for a smooth edge. Every other pixel
/// is made fully opaque.
/// The shot with what lies outside a freeform outline (`pts`, in the shot's pixels) inside
/// the rectangle (l, t, r, b) around it made plain white: what the marks that read the picture
/// (a lens, a blur, pixels) read there, so that nothing of it comes back inside the area.
pub fn blank_outside(shot: &Shot, l: i32, t: i32, r: i32, b: i32, pts: &[(f32, f32)]) -> Shot {
    let mut px = shot.px.clone();
    let (l, t, r, b) = (l.clamp(0, shot.w), t.clamp(0, shot.h), r.clamp(0, shot.w), b.clamp(0, shot.h));
    if r > l && b > t {
        let local: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x - l as f32, y - t as f32)).collect();
        if let Some(cover) = crate::draw::outline_cover(&local, 0.0, 0.0, (r - l) as u32, (b - t) as u32) {
            for y in t..b {
                for x in l..r {
                    if cover[((y - t) * (r - l) + x - l) as usize] == 0 {
                        let i = ((y * shot.w + x) * 4) as usize;
                        px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    Shot { x: shot.x, y: shot.y, w: shot.w, h: shot.h, px }
}

pub fn cut_out(img: &mut Image, pts: &[(f32, f32)]) {
    let Some(cover) = crate::draw::outline_cover(pts, 0.0, 0.0, img.w, img.h) else { return };
    for (p, &c) in img.px.chunks_exact_mut(4).zip(&cover) {
        if c == 0 {
            p.copy_from_slice(&[255, 255, 255, 0]);
        } else {
            p[3] = c;
        }
    }
}

/// The edge a freeform area can be given (`config.cut_edge`): 0 none, 1 a white line along
/// its outline, 2 the line and a soft shadow under it, as a sticker.
pub const EDGES: [&str; 3] = ["none", "line", "line and shadow"];

/// A freeform area (made by `cut_out`, its outline `pts` in its own pixels) with an edge of
/// the kind `kind` (see `EDGES`), `s` pixels to the unit: the picture grows by the room the
/// edge needs on every side. Kind 0 gives it back as it is.
pub fn with_edge(img: &Image, pts: &[(f32, f32)], kind: u8, s: f32) -> Image {
    if kind == 0 || pts.len() < 3 {
        return img.clone();
    }
    let line = (3.0 * s).max(2.0);
    let m = if kind >= 2 { (16.0 * s).ceil() } else { line.ceil() };
    let (w, h) = (img.w + 2 * m as u32, img.h + 2 * m as u32);
    let Some(mut pm) = tiny_skia::Pixmap::new(w, h) else { return img.clone() };
    let moved: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x + m, y + m)).collect();
    if let Some(path) = crate::draw::outline_path(&moved, 0.0, 0.0) {
        let id = tiny_skia::Transform::identity();
        if kind >= 2 {
            // (a soft shadow, a little below: the shape widened step by step, fainter outward)
            let down = tiny_skia::Transform::from_translate(0.0, 3.0 * s);
            for i in (1..=7).rev() {
                let st = tiny_skia::Stroke { width: line + 2.0 * i as f32 * s, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
                let a = (10.0 * (1.0 - i as f32 / 8.0)).round().max(2.0) as u8;
                pm.stroke_path(&path, &crate::draw::paint(0x000000, a), &st, down, None);
            }
            pm.fill_path(&path, &crate::draw::paint(0x000000, 60), tiny_skia::FillRule::Winding, down, None);
        }
        if let Some(pic) = crate::ui::pin::prepare_clear(img) {
            pm.draw_pixmap(m as i32, m as i32, pic.as_ref(), &tiny_skia::PixmapPaint::default(), id, None);
        }
        let st = tiny_skia::Stroke { width: line, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        pm.stroke_path(&path, &crate::draw::paint(0xffffff, 255), &st, id, None);
    }
    // (back to plain alpha; see-through pixels white, as `cut_out` leaves them)
    let mut px = pm.take();
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a == 0 {
            p.copy_from_slice(&[255, 255, 255, 0]);
        } else if a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Image { w, h, px }
}

/// The picture laid on white: what has no see-through pixels (a bitmap on the clipboard, a
/// PDF, paper) shows a freeform area this way.
pub fn on_white(img: &Image) -> Image {
    let mut flat = img.clone();
    lay_on_white(&mut flat.px);
    flat
}

fn lay_on_white(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            }
            p[3] = 255;
        }
    }
}

/// A freeform area as PNG: with its see-through pixels (RGBA), at the density of the last
/// capture.
pub fn encode_png_clear(img: &Image) -> Option<Vec<u8>> {
    encode_png_clear_at(img, PNG_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// The same with the picture's own density, in percent (see `encode_png_at`).
pub fn encode_png_clear_at(img: &Image, scale: u32) -> Option<Vec<u8>> {
    encode_rows(img, scale, true)
}

/// A capture written as a file of the kind `ext`: a freeform area (`clear`) keeps its
/// see-through pixels in a PNG and is laid on white in a PDF.
pub fn encode_cut_at(img: &Image, ext: &str, clear: bool, scale: u32) -> Option<Vec<u8>> {
    match (clear, ext) {
        (false, _) => encode_as_at(img, ext, scale),
        (true, "pdf") => encode_pdf_at(&on_white(img), scale),
        (true, _) => encode_png_clear_at(img, scale),
    }
}

/// The same at the density of the last capture.
pub fn encode_cut(img: &Image, ext: &str, clear: bool) -> Option<Vec<u8>> {
    encode_cut_at(img, ext, clear, PNG_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// A JPEG of the picture at `quality` (50 to 100), with its density in percent as dots per inch
/// (100: 96 dpi). None for one the format cannot hold (more than 65,535 pixels a side).
pub fn encode_jpeg_at(img: &Image, quality: u8, scale: u32) -> Option<Vec<u8>> {
    if img.w == 0 || img.h == 0 || img.w > 65_535 || img.h > 65_535 {
        return None;
    }
    let mut out = Vec::new();
    let mut e = jpeg_encoder::Encoder::new(&mut out, quality.clamp(50, 100));
    if scale > 100 {
        let dpi = (96 * scale / 100).min(u16::MAX as u32) as u16;
        e.set_density(jpeg_encoder::Density::Inch { x: dpi, y: dpi });
    }
    e.encode(&img.px, img.w as u16, img.h as u16, jpeg_encoder::ColorType::Bgra).ok()?;
    Some(out)
}

/// What Auto takes for a photo-like picture: one whose PNG is large for its size (more than this
/// many bytes a pixel: a photo, a gradient, a video's frame; text and screens pack to well under
/// one) and whose JPEG is at least 40 % smaller.
pub const AUTO_JPEG_BYTES_PER_PIXEL: f64 = 1.2;

/// A screenshot as it is saved to a file, by Settings > Capture's format (`Config::save_format`):
/// its extension and its bytes. A freeform area keeps its see-through pixels in a PNG, whatever
/// the format; a JPEG the picture cannot be falls back to PNG.
pub fn encode_for_file_at(img: &Image, clear: bool, scale: u32) -> (&'static str, Option<Vec<u8>>) {
    let c = crate::config::get();
    encode_as_kind(img, clear, scale, c.save_format, c.jpeg_quality)
}

/// The same for a kind (0 PNG, 1 JPEG, 2 Auto) and a JPEG quality given.
pub fn encode_as_kind(img: &Image, clear: bool, scale: u32, kind: u8, quality: u8) -> (&'static str, Option<Vec<u8>>) {
    if clear {
        return ("png", encode_png_clear_at(img, scale));
    }
    let jpeg = || encode_jpeg_at(img, quality, scale);
    match kind {
        1 => match jpeg() {
            Some(j) => ("jpg", Some(j)),
            None => ("png", encode_png_at(img, scale)),
        },
        2 => {
            let png = encode_png_at(img, scale);
            let px = (img.w as f64 * img.h as f64).max(1.0);
            match &png {
                Some(p) if p.len() as f64 / px > AUTO_JPEG_BYTES_PER_PIXEL => match jpeg() {
                    Some(j) if j.len() * 10 < p.len() * 6 => ("jpg", Some(j)),
                    _ => ("png", png),
                },
                _ => ("png", png),
            }
        }
        _ => ("png", encode_png_at(img, scale)),
    }
}

/// The same at the density of the last capture.
pub fn encode_for_file(img: &Image, clear: bool) -> (&'static str, Option<Vec<u8>>) {
    encode_for_file_at(img, clear, PNG_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// Lossless PNG (RGB, 8 bits per channel), with the density of the last capture (`PNG_SCALE`).
pub fn encode_png(img: &Image) -> Option<Vec<u8>> {
    encode_png_at(img, PNG_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// The same with the picture's own density, in percent (200 for a Retina picture; 100 or less
/// leaves it out): for a picture that was taken earlier, on another screen.
pub fn encode_png_at(img: &Image, scale: u32) -> Option<Vec<u8>> {
    encode_rows(img, scale, false)
}

/// Rows of the picture packed at a time (`encode_rows`).
const PNG_BAND: usize = 32;

/// A PNG of the picture, RGB or with its see-through pixels (`alpha`): packed a band of rows at a
/// time, as it is turned from BGRA, straight into the file. (No second copy of the whole picture
/// in the file's own layout, nor of the packed data: a 4K picture needed 30 MB more for that.)
fn encode_rows(img: &Image, scale: u32, alpha: bool) -> Option<Vec<u8>> {
    let (w, n) = (img.w as usize, if alpha { 4 } else { 3 });
    if img.px.len() != w * img.h as usize * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(img.px.len() / 8);
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
        enc.set_depth(png::BitDepth::Eight);
        // (lossless either way; the fast setting saves a 4K picture several times quicker for a
        // slightly larger file)
        enc.set_compression(png::Compression::Fast);
        // (a Retina picture says so, as the Mac's own screenshots do, and shows at its real size)
        if scale > 100 {
            let ppm = (72.0 * scale as f64 / 100.0 / 0.0254).round() as u32;
            enc.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        }
        let mut wr = enc.write_header().ok()?;
        let mut st = wr.stream_writer_with_size(1 << 20).ok()?;
        let mut band = vec![0u8; w * n * PNG_BAND];
        for rows in img.px.chunks(w * 4 * PNG_BAND) {
            let len = rows.len() / 4 * n;
            if alpha {
                for (d, p) in band[..len].as_chunks_mut::<4>().0.iter_mut().zip(rows.as_chunks::<4>().0) {
                    *d = [p[2], p[1], p[0], p[3]];
                }
            } else {
                for (d, p) in band[..len].as_chunks_mut::<3>().0.iter_mut().zip(rows.as_chunks::<4>().0) {
                    *d = [p[2], p[1], p[0]];
                }
            }
            std::io::Write::write_all(&mut st, &band[..len]).ok()?;
        }
        st.finish().ok()?;
        wr.finish().ok()?;
    }
    Some(out)
}

/// The largest whole page either recorder can produce, in BGRA bytes.
pub const MAX_PAGE_BYTES: usize = 600_000_000;

pub fn canvas_fits(w: u32, h: u32) -> bool {
    w != 0 && h != 0 && u64::from(w) * u64::from(h) <= (MAX_PAGE_BYTES / 4) as u64
}

// Check the header before the decoder reserves even one row.
fn png_reader(data: &[u8]) -> Option<png::Reader<std::io::Cursor<&[u8]>>> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let info = dec.read_header_info().ok()?;
    if !canvas_fits(info.width, info.height) || info.interlaced {
        return None;
    }
    dec.read_info().ok()
}

/// The width and height a PNG says it has, without unpacking it.
pub fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    let reader = png_reader(data)?;
    Some((reader.info().width, reader.info().height))
}

// Read each row once. Keep straight alpha for a cutout, or its original colours
// under opaque pixels for a caller that requests just the colour channels.
fn png_pixels(data: &[u8], keep_alpha: bool) -> Option<(Image, bool)> {
    let mut reader = png_reader(data)?;
    let (w, h) = (reader.info().width, reader.info().height);
    let (color, _) = reader.output_color_type();
    let mut px = Vec::<[u8; 4]>::new();
    px.try_reserve_exact(w as usize * h as usize).ok()?;
    let mut clear = false;
    let mut alpha = |a| {
        let a = if keep_alpha { a } else { 255 };
        clear |= a != 255;
        a
    };
    for _ in 0..h {
        let row = reader.next_row().ok()??;
        let bytes = row.data();
        if bytes.len() != w as usize * color.samples() { return None; }
        match color {
            png::ColorType::Rgb => px.extend(bytes.as_chunks::<3>().0.iter().map(|&[r, g, b]| [b, g, r, 255])),
            png::ColorType::Rgba => px.extend(bytes.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| [b, g, r, alpha(a)])),
            png::ColorType::Grayscale => px.extend(bytes.iter().map(|&v| [v, v, v, 255])),
            png::ColorType::GrayscaleAlpha => px.extend(bytes.as_chunks::<2>().0.iter().map(|&[v, a]| [v, v, v, alpha(a)])),
            _ => return None,
        }
    }
    // The last row can precede the checksum and the end of the file.
    reader.finish().ok()?;
    Some((Image { w, h, px: px.into_flattened() }, clear))
}

pub fn decode_png(data: &[u8]) -> Option<Image> {
    png_pixels(data, false).map(|(img, _)| img)
}

pub fn decode_png_clear(data: &[u8]) -> Option<(Image, bool)> {
    png_pixels(data, true)
}

/// A PNG back to a picture with nothing see-through: laid on white where it is (`on_white`), as
/// the capture itself was when it was first copied. What a bitmap on the clipboard and a small
/// picture of it are made from (`decode_png` shows what lies under a see-through pixel, which
/// for a shadow or a freeform area is black).
pub fn decode_png_flat(data: &[u8]) -> Option<Image> {
    let (mut img, clear) = decode_png_clear(data)?;
    if clear { lay_on_white(&mut img.px); }
    Some(img)
}

/// A received picture can be saved or copied again from its card.
pub fn received(png: &[u8]) -> Option<(Image, bool)> {
    decode_png_clear(png)
}

#[test]
fn received_cutouts_still_have_their_alpha_when_saved_again() {
    let img = Image { w: 2, h: 1, px: vec![1, 2, 3, 0, 22, 33, 44, 150] };
    let png = encode_png_clear_at(&img, 100).unwrap();
    let (card, clear) = received(&png).unwrap();
    let copy = encode_cut_at(&card, "png", clear, 100).unwrap();
    let (back, alpha) = decode_png_clear(&copy).unwrap();
    assert!(alpha);
    assert_eq!(back.px, img.px);
    assert_eq!(decode_png_flat(&copy).unwrap().px, on_white(&img).px);
}

/// The picture made smaller to fit in max_w x max_h (each new pixel the average of the ones
/// it covers); a picture that already fits is copied as it is.
pub fn shrink(img: &Image, max_w: u32, max_h: u32) -> Image {
    let k = (max_w as f64 / img.w as f64).min(max_h as f64 / img.h as f64).min(1.0);
    let (w, h) = (((img.w as f64 * k).round() as u32).max(1), ((img.h as f64 * k).round() as u32).max(1));
    let mut px = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h {
        let (y0, y1) = ((y as u64 * img.h as u64 / h as u64) as u32, (((y + 1) as u64 * img.h as u64 / h as u64) as u32).max(1));
        for x in 0..w {
            let (x0, x1) = ((x as u64 * img.w as u64 / w as u64) as u32, (((x + 1) as u64 * img.w as u64 / w as u64) as u32).max(1));
            let (mut sum, mut n) = ([0u64; 3], 0u64);
            // (every second row and column is plenty for a thumbnail of a big picture)
            let step = (((y1 - y0).max(x1 - x0)) / 8).max(1);
            for sy in (y0..y1.max(y0 + 1)).step_by(step as usize) {
                for sx in (x0..x1.max(x0 + 1)).step_by(step as usize) {
                    let i = (sy as usize * img.w as usize + sx as usize) * 4;
                    if i + 2 < img.px.len() {
                        sum[0] += img.px[i] as u64;
                        sum[1] += img.px[i + 1] as u64;
                        sum[2] += img.px[i + 2] as u64;
                        n += 1;
                    }
                }
            }
            let o = (y as usize * w as usize + x as usize) * 4;
            let n = n.max(1);
            px[o..o + 4].copy_from_slice(&[(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
        }
    }
    Image { w, h, px }
}

/// The picture as a one-page PDF: the page is the picture's size (a pixel is 0.75 point on
/// Windows, as at 96 dpi; on a Mac a point is a point), and the picture is stored without loss
/// (8-bit RGB, deflated), so it looks exactly as the PNG would.
pub fn encode_pdf(img: &Image) -> Option<Vec<u8>> {
    encode_pdf_at(img, PNG_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// The same with the picture's own density, in percent (see `encode_png_at`).
pub fn encode_pdf_at(img: &Image, scale: u32) -> Option<Vec<u8>> {
    let (w, h) = (img.w as usize, img.h as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for p in img.px.chunks_exact(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6);
    drop(rgb);
    let per = if scale > 0 { 100.0 / scale as f64 } else { 0.75 };
    let (pw, ph) = (w as f64 * per, h as f64 * per);
    let content = format!("q {pw:.3} 0 0 {ph:.3} 0 0 cm /Im0 Do Q");

    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>").as_bytes());
    let mut image = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
    image.extend_from_slice(&data);
    image.extend_from_slice(b"\nendstream");
    obj(&mut out, &image);
    obj(&mut out, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).as_bytes());
    obj(&mut out, b"<< /Producer (Skyshot) /Creator (Skyshot) >>");
    // (every entry of the cross-reference table is exactly 20 bytes, line end included)
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    Some(out)
}

/// The picture packed as the file kind asked for: "pdf", or else PNG.
/// A picture packed for a file of this kind ("pdf", else PNG), with its own density in
/// percent (see `encode_png_at`).
#[cfg_attr(windows, allow(dead_code))]
pub fn encode_as_at(img: &Image, ext: &str, scale: u32) -> Option<Vec<u8>> {
    if ext == "pdf" {
        encode_pdf_at(img, scale)
    } else {
        encode_png_at(img, scale)
    }
}

pub fn encode_as(img: &Image, ext: &str) -> Option<Vec<u8>> {
    if ext == "pdf" {
        encode_pdf(img)
    } else {
        encode_png(img)
    }
}

/// "Screenshot 7.png": one more than the highest number already used in the folder by files
/// named "<prefix> <number>" (whatever their extension), starting from 1.
pub fn numbered(dir: &std::path::Path, prefix: &str, ext: &str) -> String {
    let want = prefix.to_lowercase() + " ";
    let mut top = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
            if let Some(n) = stem.strip_prefix(&want).and_then(|n| n.trim().parse::<u64>().ok()) {
                top = top.max(n);
            }
        }
    }
    format!("{} {}.{}", prefix, top.saturating_add(1), ext)
}

/// The app that was in front when the capture or the recording began, for file names
/// (`Config::file_names` 2): each system's host says it; empty when not known.
static APP: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// The host says which app was in front (its name as people know it, "Chrome", "Word").
pub fn note_app(name: &str) {
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = clean_name(name);
}

/// The app last noted, or one of this system's own, for the example Settings > Files shows.
pub fn example_app() -> String {
    let a = APP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !a.is_empty() {
        a
    } else if cfg!(target_os = "macos") {
        "Safari".into()
    } else {
        "Chrome".into()
    }
}

/// A name made safe for a file: letters, digits, spaces and a few marks; at most 40 long.
pub fn clean_name(s: &str) -> String {
    let t: String = s.chars().filter(|c| c.is_alphanumeric() || " -_.+&()".contains(*c)).take(40).collect();
    t.trim().trim_matches('.').to_string()
}

/// A file's name (without its extension) as Settings > Files names it, now: `kind` 0
/// "<prefix> 7" (the example; the number is found when it is saved), 1 "<prefix> 2026-12-17
/// 18.42.07", 2 "<app> 2026-12-17 18.42.07" (the prefix when the app is not known).
pub fn name_now(kind: u8, prefix: &str, app: &str) -> String {
    let [y, mo, d, h, mi, s] = crate::local_now();
    let date = format!("{y:04}-{mo:02}-{d:02} {h:02}.{mi:02}.{s:02}");
    match kind {
        0 => format!("{prefix} 7"),
        1 => format!("{prefix} {date}"),
        _ => format!("{} {date}", if app.is_empty() { prefix } else { app }),
    }
}

pub fn reserve(dir: &std::path::Path, prefix: &str, ext: &str) -> PathBuf {
    next_path(dir, prefix, ext, crate::config::get().file_names)
}

/// Check availability for a useful suggested name. Only the final move claims it.
/// A zero-byte file can belong to somebody else, even if we created one here earlier.
pub fn automatic(dir: &std::path::Path, prefix: &str, ext: &str, kind: u8) -> SavePath {
    SavePath { path: next_path(dir, prefix, ext, kind), chosen: false }
}

fn next_path(dir: &std::path::Path, prefix: &str, ext: &str, kind: u8) -> PathBuf {
    let try_name = |p: &std::path::Path| -> std::io::Result<()> {
        if p.try_exists()? {
            Err(std::io::ErrorKind::AlreadyExists.into())
        } else {
            Ok(())
        }
    };
    if kind != 0 {
        let app = APP.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let base = name_now(kind, prefix, &app);
        for n in 1..100u32 {
            let p = dir.join(if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") });
            match try_name(&p) {
                Ok(_) => return p,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return p,
            }
        }
    }
    for _ in 0..50 {
        let p = dir.join(numbered(dir, prefix, ext));
        match try_name(&p) {
            Ok(_) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            // (the folder cannot be written: the save that follows says so)
            Err(_) => return p,
        }
    }
    // Every numbered name it tried is taken (the numbers have run out, or others keep taking
    // them): a name of its own, never a file that is already there.
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    for n in 0..1000u32 {
        let p = dir.join(format!("{prefix} {secs}-{n}.{ext}"));
        match try_name(&p) {
            Ok(_) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return p,
        }
    }
    dir.join(format!("{prefix} {secs}-{:016x}.{ext}", u64::from_le_bytes(crate::sync::proto::random())))
}

/// What a file is called while it is written into `dir`: a dot first (Skyshot's numbered names
/// do not count it), `head` for what it is (".Skyshot trim "), which process writes it, a number
/// no other has (one left behind, or of another computer that shares the folder, is not written
/// over), and `tail`, by which what writes it may go.
pub fn part_name(dir: &std::path::Path, head: &str, tail: &str) -> PathBuf {
    dir.join(format!("{head}{}-{:016x}{tail}", std::process::id(), u64::from_le_bytes(crate::sync::proto::random())))
}

/// The process that wrote the file `name`, if that is such a name with one of these `tails`.
/// (Up to 2.6.3 the number was a short one.)
pub fn part_of(name: &str, head: &str, tails: &[&str]) -> Option<u32> {
    let (pid, rest) = name.strip_prefix(head)?.split_once('-')?;
    // Neither a sign nor a leading zero can come from a process number we wrote.
    if pid.starts_with('0') || !pid.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let n = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
    let ours = (1..=16).contains(&n) && tails.iter().any(|t| rest[n..].eq_ignore_ascii_case(t));
    pid.parse().ok().filter(|_| ours)
}

// When a scanner prevents the move, copy beside the destination. Until
// the last move the final name is never ours, even to clean up on failure.
fn copy_locked(to: &std::path::Path, write: impl FnOnce(&mut std::fs::File) -> bool) -> bool {
    let Some(dir) = to.parent() else { return false };
    let tmp = part_name(dir, ".Skyshot copy ", ".part");
    let Ok(mut new) = std::fs::File::create_new(&tmp) else { return false };
    let whole = write(&mut new);
    drop(new);
    if whole && crate::rec::move_new(&tmp, to) {
        return true;
    }
    let _ = std::fs::remove_file(tmp);
    false
}

/// The final move claims the name. Even a zero-length file there belongs to someone else.
pub fn settle(part: &std::path::Path, to: &std::path::Path) -> PathBuf {
    use crate::rec::move_new;
    if !part.exists() {
        // The writer never made its file, or lost it. The name may be taken.
        return part.to_path_buf();
    }
    crate::rec::set_hidden(part, false);
    let taken = || to.exists();
    for _ in 0..20 {
        if taken() {
            break;
        }
        if move_new(part, to) {
            return to.to_path_buf();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if !taken() {
        if let Ok(mut input) = std::fs::File::open(part) {
            if copy_locked(to, |new| copy_film(&mut input, new).is_ok()) {
                retire_source(&input, part);
                return to.to_path_buf();
            }
        }
    }
    // Neither: another program holds the name. The film goes whole under another name beside it
    // ("Recording 5 (2).mp4"), leaving even an empty file alone. Failing that
    // too, the film stays where it is, no longer hidden, and that is where it is said to be.
    let stem = to.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = to.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 2..50 {
        let other = to.with_file_name(format!("{stem} ({n}){ext}"));
        if move_new(part, &other) {
            return other;
        }
    }
    part.to_path_buf()
}

/// A name obtained from the save dialog can replace its old contents. An
/// automatic save needs a free name at the moment of the move.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct SavePath {
    path: PathBuf,
    chosen: bool,
}

impl std::ops::Deref for SavePath {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<std::path::Path> for SavePath {
    fn as_ref(&self) -> &std::path::Path {
        &self.path
    }
}

/// Whether a file of that name is one Skyshot wrote for a drag ("Screenshot", the moment in
/// milliseconds, ".png"): only those are ever taken away.
pub(crate) fn drag_owned(name: &str) -> bool {
    name.strip_prefix("Screenshot ").and_then(|n| n.strip_suffix(".png")).is_some_and(|n| (13..=20).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Takes away the PNGs of earlier drags in `dir` older than `age` seconds (what took them has
/// long read them), and nothing else that is there.
pub(crate) fn drag_sweep(dir: &std::path::Path, age: u64) -> bool {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) { return false; }
    let Ok(list) = std::fs::read_dir(dir) else { return false };
    let mut done = true;
    for entry in list {
        let Ok(e) = entry else { done = false; continue };
        if !e.file_name().to_str().is_some_and(drag_owned) { continue; }
        if !e.file_type().is_ok_and(|t| t.is_file()) { done = false; continue; }
        // Removal also covers the most recent drag, even if the clock changed.
        if age == 0 || e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > age) {
            done &= std::fs::remove_file(e.path()).is_ok();
        }
    }
    done
}

pub fn drag_png(dir: &std::path::Path, png: Vec<u8>) -> Option<(PathBuf, Vec<u8>)> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    std::fs::create_dir_all(dir).ok()?;
    if !dir.symlink_metadata().ok()?.is_dir() { return None; }
    drag_sweep(dir, 86_400);
    drag_at(dir, stamp, &png).map(|path| (path, png))
}

// Two drags can have the same clock reading. Neither can replace the first file.
fn drag_at(dir: &std::path::Path, stamp: u128, png: &[u8]) -> Option<PathBuf> {
    for offset in 0..100 {
        let path = dir.join(format!("Screenshot {}.png", stamp + offset));
        if path.try_exists().ok()? { continue; }
        if crate::config::write_whole(&path, png, false) { return Some(path); }
        if !path.try_exists().ok()? { break; }
    }
    None
}

/// A card can carry a real file or a picture that needs a temporary PNG.
pub fn drag_source(file: Option<PathBuf>, make: impl FnOnce() -> Option<(PathBuf, Vec<u8>)>) -> Option<(PathBuf, Option<Vec<u8>>)> {
    if let Some(path) = file {
        return path.is_file().then_some((path, None));
    }
    make().map(|(p, png)| (p, Some(png)))
}

pub fn write_file(to: &SavePath, data: Option<&[u8]>) -> bool {
    data.is_some_and(|d| crate::config::write_whole(to, d, to.chosen))
}

/// What the save dialog came to.
pub enum Saved {
    To(PathBuf),
    /// The user chose Cancel.
    Cancelled,
    /// The dialog could not be shown or gave no place: nothing was chosen, nothing is lost.
    Failed,
}

/// Why there is no place for the next file.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub enum Unplaced {
    /// The user cancelled the save dialog.
    Cancelled,
    /// The save dialog could not be shown, or gave no place: nothing was chosen.
    NoDialog,
    /// A portable copy's own folder (in "Skyshot data") cannot be made: nothing is saved
    /// anywhere else instead without a word.
    Unavailable(PathBuf),
}

/// Where the next file goes: the folder chosen in the panel under the next free number, or,
/// with "Ask where to save each file" on, wherever the system's save dialog is told (it opens
/// in that folder with that name filled in). None when the dialog was cancelled, or when a
/// portable copy's own folder cannot be made (that is said here).
/// `owner` is the window the dialog belongs to (0 for none).
pub fn target(videos: bool, prefix: &str, ext: &str, owner: isize) -> Option<SavePath> {
    match place(videos, prefix, ext, owner) {
        Ok(p) => Some(p),
        Err(Unplaced::Unavailable(dir)) => {
            unavailable(&dir);
            None
        }
        Err(_) => None,
    }
}

/// `target`, saying why there is no place.
pub fn place(videos: bool, prefix: &str, ext: &str, owner: isize) -> Result<SavePath, Unplaced> {
    let ask_save = crate::config::get().ask_save;
    if let Some((title, line)) = elsewhere(videos) {
        crate::notify(title, &line);
    }
    let dir = match if videos { videos_place() } else { pictures_place() } {
        Ok(dir) => dir,
        // (asked where each file goes, the user chooses: the dialog opens in "Skyshot data")
        Err(dir) if ask_save => dir.parent().map(|p| p.to_path_buf()).unwrap_or(dir),
        Err(dir) => return Err(Unplaced::Unavailable(dir)),
    };
    if ask_save {
        let name = numbered(&dir, prefix, ext);
        match save_dialog(&dir, &name, ext, owner) {
            Saved::To(path) => Ok(SavePath { path, chosen: true }),
            Saved::Cancelled => Err(Unplaced::Cancelled),
            Saved::Failed => Err(Unplaced::NoDialog),
        }
    } else {
        Ok(automatic(&dir, prefix, ext, crate::config::get().file_names))
    }
}

/// The folder chosen in Settings cannot be used (a drive that is not there, a folder that may
/// not be written) and a file goes to the usual one: that is said, not done quietly. (title,
/// line); None when it goes where it was chosen to.
fn elsewhere(videos: bool) -> Option<(&'static str, String)> {
    let cfg = crate::config::get();
    let (wanted, dir) = if videos { (cfg.videos_dir, videos_place()) } else { (cfg.shots_dir, pictures_place()) };
    let dir = dir.ok().filter(|d| !wanted.is_empty() && crate::test_env("SKYSHOT_OUT_DIR").is_none() && *d != PathBuf::from(&wanted))?;
    Some(("The chosen folder is not available", format!("Saving to {} instead", dir.display())))
}

thread_local! {
    /// `elsewhere` of the recording that runs, for its end.
    static FILM_ELSEWHERE: std::cell::Cell<Option<(&'static str, String)>> = const { std::cell::Cell::new(None) };
}

/// The name a recording that begins gets, in the recordings folder; `film_elsewhere` says at its
/// end that this is not the one chosen.
pub fn begin_film(ext: &str) -> PathBuf {
    FILM_ELSEWHERE.set(elsewhere(true));
    reserve(&videos_dir(), "Recording", ext)
}

const KEPT: &str = "The recording was kept here.";

pub fn recording_title(usual: &'static str) -> &'static str {
    let note = FILM_ELSEWHERE.take();
    let kept = note.as_ref().is_some_and(|(title, _)| *title == KEPT);
    FILM_ELSEWHERE.set(note);
    if kept && usual != crate::ui::thumb::EARLY { "Recording kept" } else { usual }
}

pub fn film_elsewhere() -> Option<(&'static str, String)> {
    FILM_ELSEWHERE.take().filter(|(title, _)| *title == KEPT || !crate::config::get().ask_save)
}

/// Says that a portable copy's own folder `dir` cannot be made, so nothing was put there.
pub fn unavailable(dir: &std::path::Path) {
    let (title, words) = unavailable_words(dir);
    crate::notify(title, &words);
}

fn unavailable_words(dir: &std::path::Path) -> (&'static str, String) {
    ("Can't write to Skyshot data", format!("{} could not be made, so nothing was saved there. Choose a folder in Settings.", dir.display()))
}

/// A quick capture has no editor to return to when the save window closes.
pub fn unsaved_capture(why: &Unplaced, show: impl FnOnce(&'static str)) {
    if let Some((title, words)) = no_place(why) {
        crate::sound::play(crate::sound::Sound::Error);
        crate::notify(title, &words);
        show(crate::ui::thumb::NOT_SAVED);
    } else {
        show("Not saved");
    }
}

#[test]
fn cancelling_save_only_returns_the_picture_without_an_error() {
    let mut label = None;
    unsaved_capture(&Unplaced::Cancelled, |text| label = Some(text));
    assert_eq!(label, Some("Not saved"));
}

/// "Full screen" has no overlay that keeps its picture: what is said (a title and a text) when
/// there was no place for its file, and the picture then stays on its card, to copy or to save
/// again. None when the user cancelled the save dialog: that is an answer, not a failure.
pub fn no_place(why: &Unplaced) -> Option<(&'static str, String)> {
    match why {
        Unplaced::Cancelled => None,
        Unplaced::NoDialog => Some(("Skyshot", "The save window could not be opened. The screenshot is still on its card: try Copy or Save again.".to_string())),
        Unplaced::Unavailable(dir) => Some(unavailable_words(dir)),
    }
}

/// The file is already complete. Cancelling changes only where to keep it.
pub fn ask_where_recording(path: PathBuf) -> Option<PathBuf> {
    if !crate::config::get().ask_save {
        return Some(path);
    }
    ask_where(path, |dir, name, ext| save_dialog(dir, name, ext, 0))
}

// A file can be moved while locked. Keep the handle so even a replacement of
// the same length under the same waiting name is not used for Save or Cancel.
fn same_film(a: &std::fs::File, b: &std::fs::File) -> bool {
    #[cfg(windows)]
    let id = |file: &std::fs::File| unsafe {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        (GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0)
            .then_some((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow))
    };
    #[cfg(target_os = "macos")]
    let id = |file: &std::fs::File| {
        use std::os::unix::fs::MetadataExt;
        file.metadata().ok().map(|m| (m.dev(), m.ino()))
    };
    id(a).is_some_and(|first| id(b) == Some(first))
}

/// `ask_where_recording`, `ask` being the dialog: the folder it opens in, the name filled in and
/// the file's kind.
fn ask_where(path: PathBuf, ask: impl FnOnce(&std::path::Path, &str, &str) -> Saved) -> Option<PathBuf> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let dir = path.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // (while the dialog is up the file waits under another name: offered its own name in its
    // own folder, the dialog would ask whether to replace it)
    // (a name of its own each time: a recording left waiting by a dialog that never came
    // back, with the same name, was written over by the next one)
    let held = dir.join(format!(".{name}.{:016x}{WAITING_TAIL}", u64::from_le_bytes(crate::sync::proto::random())));
    let asked = std::fs::File::open(&path).ok()?;
    let _ = asked.try_lock();
    let parked = crate::rec::move_new(&path, &held);
    let from = if parked { held } else { path.clone() };
    // (its own name back, when it waited under another: never over a file that took the name
    // meanwhile, such as the next recording)
    let back = || if parked { put_back(&from, &path).unwrap_or(from.clone()) } else { from.clone() };
    // (held locked while it is asked about: another Skyshot that starts now leaves it alone,
    // `put_waiting_back`)
    let said = ask(&dir, &name, &ext);
    if !same_film(&asked, &std::fs::File::open(&from).ok()?) {
        return None;
    }
    drop(asked);
    match said {
        // (the folder and name it had: as putting it back)
        Saved::To(to) if to == path && parked => Some(back()),
        Saved::To(to) if to != from && (std::fs::rename(&from, &to).is_ok() || copy_whole(&from, &to)) => Some(to),
        Saved::To(_) | Saved::Cancelled | Saved::Failed => {
            let at = back();
            if !at.is_file() { return None; }
            FILM_ELSEWHERE.set(Some((KEPT, at.to_string_lossy().into_owned())));
            Some(at)
        }
    }
}

/// What the name of a recording ends with while it waits for its save dialog
/// (".Recording 5.mp4.<16 letters>.saving").
const WAITING_TAIL: &str = ".saving";

/// The recordings that wait so in `dir`: where each is, and under the name it had.
fn waiting_in(dir: &std::path::Path) -> impl Iterator<Item = (PathBuf, PathBuf)> + use<'_> {
    let own = |file: &str| {
        let (name, n) = file.strip_prefix('.')?.strip_suffix(WAITING_TAIL)?.rsplit_once('.')?;
        if name.contains([':', '/', '\\']) || n.len() != 16 || !n.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let film = name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("gif")));
        // A prepared recording can still have its working name if the move failed.
        #[cfg(windows)]
        let film = film || crate::rec::is_part(name);
        film.then(|| dir.join(name))
    };
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(move |e| {
        let target = own(e.file_name().to_str()?)?;
        e.file_type().ok()?.is_file().then(|| (e.path(), target))
    })
}

/// Whether a recording waits in `dir` for its save dialog.
#[cfg(windows)]
pub fn any_waiting(dir: &std::path::Path) -> bool {
    waiting_in(dir).next().is_some()
}

/// The recordings in `dir` whose save dialog went with a Skyshot that ended suddenly, each put
/// back under its own name (or the next free one beside it): where each is now, and whether it
/// `plays`. One that a Skyshot still asks about is locked, and stays.
pub fn put_waiting_back(dir: &std::path::Path, plays: impl Fn(&std::path::Path) -> bool) -> Vec<(PathBuf, bool)> {
    // A large restored directory must not make startup inspect every film at once.
    // Files beyond this round stay in place for the next start.
    const BATCH: usize = 64;
    let mut films = Vec::new();
    for (from, path) in waiting_in(dir).take(BATCH).collect::<Vec<_>>() {
        let Ok(held) = std::fs::File::open(&from) else { continue };
        if held.try_lock().is_err() { continue; }
        if let Some(at) = put_back(&from, &path) {
            drop(held);
            let plays = plays(&at);
            films.push((at, plays));
        }
    }
    films
}

/// Gives a file that waited under another name its own name back. A file that has taken the
/// name meanwhile is never replaced: then it gets the next free name beside it ("Recording 1
/// (2).mp4"). None when it could not be moved at all (it is where it was).
fn put_back(from: &std::path::Path, path: &std::path::Path) -> Option<PathBuf> {
    let stem = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    // Move in one step so there is no placeholder to replace or to clean up.
    let mut to = path.to_path_buf();
    // A folder shared with another writer must not keep startup busy forever.
    const ATTEMPTS: u32 = 1000;
    for n in 2..=ATTEMPTS + 1 {
        if crate::rec::move_new(from, &to) {
            return Some(to);
        }
        if !to.exists() {
            return None;
        }
        to = path.with_file_name(format!("{stem} ({n}){ext}"));
    }
    None
}

/// Copies a file to another disk: into a temporary file beside the place it goes, then put
/// in place; only then is the original removed. A failure halfway leaves both as they were.
fn copy_whole(from: &std::path::Path, to: &std::path::Path) -> bool {
    let part = crate::config::writing_beside(to);
    let Ok(mut out) = std::fs::File::create_new(&part) else { return false };
    let input = std::fs::File::open(from).and_then(|mut input| {
        copy_film(&mut input, &mut out)?;
        Ok(input)
    });
    drop(out);
    if let Ok(source) = input {
        if std::fs::rename(&part, to).is_ok() {
            retire_source(&source, from);
            return true;
        }
    }
    let _ = std::fs::remove_file(&part);
    false
}

fn copy_film(input: &mut std::fs::File, out: &mut std::fs::File) -> std::io::Result<()> {
    let size = input.metadata()?.len();
    if std::io::copy(input, out)? != size || input.metadata()?.len() != size {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    out.sync_all()
}

// A long copy can outlive the original name. Leave an uncertain source alone.
fn retire_source(input: &std::fs::File, from: &std::path::Path) {
    if std::fs::File::open(from).is_ok_and(|f| same_film(input, &f)) {
        let _ = std::fs::remove_file(from);
    }
}

fn chosen(dir: &str) -> Option<PathBuf> {
    // (the test runs keep their files out of the real folders: SKYSHOT_OUT_DIR)
    if let Some(d) = crate::test_env("SKYSHOT_OUT_DIR") {
        return Some(PathBuf::from(d));
    }
    if dir.is_empty() {
        return None;
    }
    let p = PathBuf::from(dir);
    if !p.is_absolute() || p.components().any(|c| c == std::path::Component::ParentDir) {
        return None;
    }
    std::fs::create_dir_all(&p).ok().map(|_| p)
}

/// Where screenshots go: the folder chosen in the panel, or Pictures\Skyshot.
/// (A portable copy's: "Skyshot data\Screenshots" until a folder is chosen, and never
/// Pictures instead: should it not be made, that folder all the same, where nothing can be
/// written. `pictures_place` says so.)
pub fn pictures_dir() -> PathBuf {
    pictures_place().unwrap_or_else(|dir| dir)
}

/// Where recordings go: the folder chosen in the panel, or Videos\Skyshot.
/// (A portable copy's: "Skyshot data\Recordings" until a folder is chosen; as above.)
pub fn videos_dir() -> PathBuf {
    videos_place().unwrap_or_else(|dir| dir)
}

/// `pictures_dir`, or Err with a portable copy's own folder when it cannot be made.
pub fn pictures_place() -> Result<PathBuf, PathBuf> {
    place_of(&crate::config::get().shots_dir, false)
}

/// `videos_dir`, or Err with a portable copy's own folder when it cannot be made.
pub fn videos_place() -> Result<PathBuf, PathBuf> {
    place_of(&crate::config::get().videos_dir, true)
}

fn place_of(chosen_dir: &str, videos: bool) -> Result<PathBuf, PathBuf> {
    if let Some(d) = chosen(chosen_dir) {
        return Ok(d);
    }
    match crate::config::portable_out(videos) {
        Some(out) => out,
        None => Ok(default_dir(videos)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_work_for_whole_pictures_and_films() {
        let dir = folder("long names");
        let name = "a".repeat(238);
        let shot = dir.join(format!("字-{name}.png"));
        let film = dir.join(format!("Č-{name}.mp4"));
        let source = dir.join("source.mp4");
        std::fs::write(&shot, b"old").unwrap();
        std::fs::write(&film, b"old").unwrap();
        std::fs::write(&source, b"film").unwrap();
        let picture = crate::config::write_safely(&shot, b"picture");
        let copied = copy_whole(&source, &film);
        assert!(picture && copied, "picture {picture}, film {copied}");
        assert_eq!(std::fs::read(&shot).unwrap(), b"picture");
        assert_eq!(std::fs::read(&film).unwrap(), b"film");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }

    #[test]
    fn an_automatic_movie_save_leaves_an_empty_neighbours_file_alone() {
        let dir = folder("neighbour");
        let part = dir.join("film.part");
        let to = reserve(&dir, "Recording", "mp4");
        let _ = std::fs::remove_file(&to);
        std::fs::File::create_new(&to).unwrap();
        std::fs::write(&part, b"movie").unwrap();
        let at = settle(&part, &to);
        assert_ne!(at, to);
        assert_eq!(std::fs::read(&at).unwrap(), b"movie");
        assert_eq!(std::fs::read(&to).unwrap(), b"");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_automatic_picture_save_leaves_even_an_empty_replacement_alone() {
        let dir = folder("another empty file");
        for data in [Some(b"our picture".as_slice()), None] {
            let file = automatic(&dir, "Screenshot", "pdf", 0);
            let _ = std::fs::remove_file(&file);
            std::fs::File::create_new(&file).unwrap();
            assert!(!write_file(&file, data));
            assert_eq!(std::fs::read(&file).unwrap(), b"");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_replacement_during_a_film_copy_is_not_the_source_to_remove() {
        let dir = folder("source changed");
        let (source, to) = (dir.join("source.mp4"), dir.join("copy.mp4"));
        std::fs::write(&source, b"ours").unwrap();
        let mut input = std::fs::File::open(&source).unwrap();
        assert!(copy_locked(&to, |new| {
            std::fs::rename(&source, dir.join("moved.mp4")).unwrap();
            std::fs::write(&source, b"else").unwrap();
            copy_film(&mut input, new).is_ok()
        }));
        retire_source(&input, &source);
        assert_eq!(std::fs::read(&to).unwrap(), b"ours");
        assert_eq!(std::fs::read(&source).unwrap(), b"else");
        assert_eq!(std::fs::read(dir.join("moved.mp4")).unwrap(), b"ours");
    }

    #[test]
    fn a_renamed_recording_does_not_give_its_replacement_to_the_save_dialog() {
        for cancel in [false, true] {
            let dir = folder(if cancel { "cancel after move" } else { "save after move" });
            let original = dir.join("Recording 1.mp4");
            let moved = dir.join("moved.mp4");
            let to = dir.join("target.mp4");
            std::fs::write(&original, b"ours").unwrap();
            std::fs::write(&to, b"keep").unwrap();
            let mut replacement = PathBuf::new();
            let result = ask_where(original, |dir, _, _| {
                replacement = waiting_in(dir).next().unwrap().0;
                std::fs::rename(&replacement, &moved).unwrap();
                std::fs::write(&replacement, b"else").unwrap();
                if cancel { Saved::Cancelled } else { Saved::To(to.clone()) }
            });
            assert!(result.is_none(), "{result:?}");
            assert_eq!(std::fs::read(moved).unwrap(), b"ours");
            assert_eq!(std::fs::read(to).unwrap(), b"keep");
            assert_eq!(std::fs::read(replacement).unwrap(), b"else");
        }
    }

    #[test]
    fn the_location_of_a_kept_film_does_not_hide_a_full_disk() {
        use crate::ui::{recpill::saved_note, thumb::EARLY};
        FILM_ELSEWHERE.set(Some((KEPT, "Recording.mp4".into())));
        let card = recording_title(EARLY);
        let note = saved_note(crate::steady::Why::DiskFull, None).unwrap();
        assert_eq!(card, EARLY);
        assert!(note.0.contains("disk") || note.1.contains("disk"));
        assert!(note.1.contains("Recording.mp4"));
    }

    #[test]
    fn keeping_a_film_also_reports_a_missing_sound_track() {
        use crate::ui::recpill::{saved_note, SOUND_MIC_LOST};
        let dir = folder("sound when kept");
        let film = dir.join("Recording 2.mp4");
        std::fs::write(&film, b"finished").unwrap();
        let kept = ask_where(film.clone(), |_, _, _| Saved::Failed).unwrap();
        let (title, line) = saved_note(crate::steady::Why::Fine, Some(SOUND_MIC_LOST)).unwrap();
        assert!(title.contains(SOUND_MIC_LOST.0), "{title}");
        assert_eq!(std::path::Path::new(&line), kept);
        assert!(film_elsewhere().is_none());
    }

    #[test]
    fn cancelling_a_finished_recording_keeps_the_file_and_reports_its_folder() {
        let dir = folder("cancel-save");
        for ext in ["mp4", "gif"] {
            let film = dir.join(format!("Recording 1.{ext}"));
            std::fs::write(&film, b"finished").unwrap();
            let kept = ask_where(film.clone(), |_, _, _| Saved::Cancelled);
            assert_eq!(kept.as_ref(), Some(&film));
            assert_eq!(std::fs::read(&film).unwrap(), b"finished");
            assert_eq!(recording_title("Saved"), "Recording kept");
            assert_eq!(film_elsewhere().unwrap().1, film.to_string_lossy());
            assert_eq!(recording_title("Saved"), "Saved");
            assert!(film_elsewhere().is_none());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_drags_at_one_instant_keep_both_files_and_leave_neighbours_alone() {
        let dir = folder("drags at once");
        let mine = dir.join("Screenshot 1.png");
        std::fs::write(&mine, b"my file").unwrap();
        let stamp = 1_750_000_000_000;
        let a = drag_at(&dir, stamp, b"first").unwrap();
        let b = drag_at(&dir, stamp, b"second").unwrap();
        assert_eq!(std::fs::read(a).unwrap(), b"first");
        assert_eq!(std::fs::read(b).unwrap(), b"second");
        assert!(drag_sweep(&dir, 0));
        assert_eq!(std::fs::read(mine).unwrap(), b"my file");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn missing_attachments_are_never_replaced_by_preview_pixels() {
        let dir = folder("missing attachment");
        for ext in ["gif", "mp4", "pdf"] {
            let file = dir.join(format!("gone.{ext}"));
            assert!(drag_source(Some(file.clone()), || panic!("exported the preview")).is_none());
            std::fs::write(&file, b"saved").unwrap();
            assert_eq!(drag_source(Some(file.clone()), || None), Some((file, None)));
        }
        assert!(drag_source(Some(dir), || None).is_none());
    }

    #[test]
    #[ignore = "cargo test --release seeded_save -- --ignored --test-threads=1"]
    fn seeded_save_with_late_writers_and_a_disappearing_folder() {
        let root = folder("save collisions");
        let dir = root.join("here");
        let gone = root.join("away");
        std::fs::create_dir(&dir).unwrap();
        for n in crate::samples(0x54ae_0117).take(2048) {
            let to = SavePath { path: dir.join(format!("{}.png", n % 29)), chosen: false };
            let mine = n.to_le_bytes();
            let other = &b"other"[..if n & 8 == 0 { 0 } else { 5 }];
            let missing = n & 3 == 0;
            let failed = n & 16 != 0;
            let busy = n & 32 != 0;
            if busy { std::fs::write(&to, other).unwrap(); }
            if missing { std::fs::rename(&dir, &gone).unwrap(); }
            let saved = write_file(&to, (!failed).then_some(&mine));
            if missing { std::fs::rename(&gone, &dir).unwrap(); }
            assert_eq!(saved, !(missing || failed || busy), "case {n}");
            if busy || saved {
                assert_eq!(std::fs::read(&to).unwrap(), if busy { other } else { &mine }, "case {n}");
                std::fs::remove_file(&to).unwrap();
            }
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "case {n}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn seeded_recovery_recognises_only_written_process_numbers() {
        let head = ".Skyshot trim ";
        for v in crate::samples(0x58c2_b5a1).take(4096) {
            let name = |pid: &str| format!("{head}{pid}-{v:016x}.mp4");
            let read = |pid: &str| part_of(&name(pid), head, &[".mp4"]);
            assert_eq!(read(&v.to_string()), Some(v));
            assert_eq!(read(&format!("+{v}")), None);
            assert_eq!(read(&format!("0{v}")), None);
            assert_eq!(read("0"), None);
        }
    }

    #[test]
    fn a_save_folder_must_stand_on_its_own() {
        let d = folder("chosen folder");
        let ours = d.join("Mine");
        let other = d.join("Other");
        assert_eq!(chosen(&ours.to_string_lossy()), Some(ours.clone()));
        assert!(chosen(&ours.join("..").join("Other").to_string_lossy()).is_none());
        assert!(!other.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn recovery_can_use_the_hundredth_name() {
        let d = folder("many copies");
        let held = d.join(".shot.mp4.0123456789abcdef.saving");
        std::fs::write(&held, b"mine").unwrap();
        let original = d.join("shot.mp4");
        std::fs::write(&original, b"theirs").unwrap();
        for n in 2..100 {
            std::fs::write(d.join(format!("shot ({n}).mp4")), b"theirs").unwrap();
        }
        let restored = put_waiting_back(&d, |_| true);
        assert_eq!(restored, [(d.join("shot (100).mp4"), true)], "left a recoverable film behind");
        assert_eq!(std::fs::read(&restored[0].0).unwrap(), b"mine");
        assert_eq!(std::fs::read(original).unwrap(), b"theirs");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_automatic_save_cannot_overwrite_a_reused_name() {
        let d = folder("save collision");
        let path = automatic(&d, "Screenshot", "png", 0);
        std::fs::write(&path, b"another file").unwrap();
        let ok = write_file(&path, Some(b"our picture"));
        assert_eq!(std::fs::read(&path).unwrap(), b"another file", "an automatic save replaced another file");
        assert!(!ok);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_failed_save_cannot_delete_an_empty_file_chosen_in_the_dialog() {
        let d = folder("save chosen");
        let path = SavePath { path: d.join("chosen.png"), chosen: true };
        std::fs::write(&path, []).unwrap();
        let failed = !write_file(&path, None);
        let kept = path.exists();
        let replaced = write_file(&path, Some(b"our picture"));
        assert!(failed && kept, "a failed save removed an existing empty file");
        assert!(replaced && std::fs::read(&path).unwrap() == b"our picture");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_failed_save_leaves_no_empty_file() {
        let d = std::env::temp_dir().join(format!("skyshot-reserve-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = automatic(&d, "Screenshot", "png", 0);
        assert!(!p.exists(), "the name belongs to no one until the move");
        assert!(!write_file(&p, None));
        assert!(!p.exists(), "a failed save left the empty file behind");
        let p = automatic(&d, "Screenshot", "png", 0);
        assert!(write_file(&p, Some(b"picture")));
        assert_eq!(std::fs::read(&p).unwrap(), b"picture");
        assert!(!write_file(&p, None));
        assert_eq!(std::fs::read(&p).unwrap(), b"picture", "a file with something in it was taken away");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// "Full screen" never fails without a word: a save window that could not be opened and a
    /// folder that cannot be made are both said (and the picture stays on its card). Only a
    /// save window that was cancelled says nothing.
    #[test]
    fn a_full_screen_with_no_place_for_its_file_says_so() {
        assert_eq!(no_place(&Unplaced::Cancelled), None);
        let (title, words) = no_place(&Unplaced::NoDialog).expect("a save window that failed is not a cancel");
        assert!(title == "Skyshot" && words.contains("could not be opened") && words.contains("card"), "{words}");
        let (_, words) = no_place(&Unplaced::Unavailable(PathBuf::from("here"))).unwrap();
        assert!(words.starts_with("here could not be made"), "{words}");
    }

    /// A picture with a see-through margin (a window's shadow, a freeform area) that is copied
    /// again from the history, or came from another computer, is laid on white where it is
    /// see-through, as at its first copy: its margin used to come back black. One with nothing
    /// see-through is the same as ever.
    #[test]
    fn a_see_through_picture_read_back_is_laid_on_white() {
        // (a margin of black with little of it, as a shadow is, round an opaque middle)
        let (w, h) = (8u32, 6u32);
        let inside = |i: u32| (2..6).contains(&(i % w)) && (2..4).contains(&(i / w));
        let cut = Image { w, h, px: (0..w * h).flat_map(|i| if inside(i) { [40, 90, 160, 255] } else { [0, 0, 0, if i == 0 { 0 } else { 51 }] }).collect() };
        let back = decode_png_flat(&encode_png_clear(&cut).unwrap()).unwrap();
        assert_eq!((back.w, back.h), (w, h));
        assert_eq!(back.px, on_white(&cut).px);
        assert_eq!(back.px[..4], [255, 255, 255, 255], "a black surround");
        assert_eq!(back.px[4..8], [204, 204, 204, 255]);
        let whole = Image { w, h, px: [40, 90, 160, 255].repeat((w * h) as usize) };
        assert_eq!(decode_png_flat(&encode_png(&whole).unwrap()).unwrap().px, whole.px);
        assert!(decode_png_flat(b"not a picture").is_none());
    }

    /// File names: numbered (the example), by the date, or by the app and the date; an app's
    /// name made safe for a file, and the prefix when the app is not known.
    #[test]
    fn a_file_is_named_as_the_settings_say() {
        let date = |s: &str| {
            let d = s.rsplitn(3, ' ').collect::<Vec<_>>();
            // ("2026-12-17 18.42.07": a date and a time of their own shape)
            d.len() == 3 && d[1].len() == 10 && d[1].as_bytes()[4] == b'-' && d[0].len() == 8 && d[0].as_bytes()[2] == b'.'
        };
        assert_eq!(name_now(0, "Screenshot", "Chrome"), "Screenshot 7");
        let n1 = name_now(1, "Screenshot", "Chrome");
        assert!(n1.starts_with("Screenshot 20") && date(&n1), "{n1}");
        let n2 = name_now(2, "Recording", "Chrome");
        assert!(n2.starts_with("Chrome 20") && date(&n2), "{n2}");
        assert!(name_now(2, "Recording", "").starts_with("Recording 20"));
        assert_eq!(clean_name("Microsoft Word: \"Report\" / draft*?"), "Microsoft Word Report  draft");
        assert_eq!(clean_name("..."), "");
        assert!(clean_name(&"x".repeat(100)).len() == 40);
    }

    /// PNG, JPEG or Auto: a freeform area stays a PNG with its see-through pixels; Auto keeps
    /// text and screens a PNG and makes a photo-like picture a JPEG; a picture too tall for a
    /// JPEG falls back to PNG.
    #[test]
    fn a_screenshot_is_saved_as_its_kind_says() {
        let flat = Image { w: 400, h: 300, px: (0..400 * 300).flat_map(|i| if (i / 7) % 9 == 0 { [20, 20, 20, 255] } else { [250, 250, 250, 255] }).collect() };
        // (noise: every pixel its own colour, as a photo's grain)
        let mut seed = 12345u32;
        let photo = Image { w: 400, h: 300, px: (0..400 * 300 * 4).map(|i| if i % 4 == 3 { 255 } else { seed = seed.wrapping_mul(1103515245).wrapping_add(12345); ((seed >> 16) & 0xff) as u8 }).collect() };
        assert_eq!(encode_as_kind(&flat, false, 100, 0, 90).0, "png");
        let (ext, j) = encode_as_kind(&flat, false, 100, 1, 90);
        assert_eq!(ext, "jpg");
        assert_eq!(&j.unwrap()[..3], &[0xff, 0xd8, 0xff], "a JPEG's mark");
        assert_eq!(encode_as_kind(&flat, false, 100, 2, 90).0, "png", "text and screens stay sharp");
        assert_eq!(encode_as_kind(&photo, false, 100, 2, 90).0, "jpg", "a photo-like picture is smaller as JPEG");
        assert_eq!(encode_as_kind(&photo, true, 100, 1, 90).0, "png", "see-through pixels need a PNG");
        let tall = Image { w: 2, h: 70_000, px: vec![128; 2 * 70_000 * 4] };
        assert_eq!(encode_as_kind(&tall, false, 100, 1, 90).0, "png", "too tall for a JPEG");
        // (a lower quality, a smaller file)
        let (_, hi) = encode_as_kind(&photo, false, 100, 1, 95);
        let (_, lo) = encode_as_kind(&photo, false, 100, 1, 70);
        assert!(lo.unwrap().len() < hi.unwrap().len());
    }

    #[test]
    fn a_locked_film_copy_never_claims_or_removes_a_later_file() {
        use std::io::Write;
        let dir = folder("late film");
        let to = dir.join("Recording.mp4");
        for finish in [false, true] {
            let saved = copy_locked(&to, |file| {
                file.write_all(b"recording").unwrap();
                // A sync client takes the name while the last block is on its way.
                if to.exists() { std::fs::rename(&to, dir.join("moved.mp4")).unwrap(); }
                std::fs::write(&to, b"other").unwrap();
                finish
            });
            assert_eq!(std::fs::read(&to).unwrap_or_default(), b"other");
            assert!(!saved);
            std::fs::remove_file(&to).unwrap();
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    fn folder(name: &str) -> PathBuf {
        let d = crate::config::dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn waiting_films_are_recovered_in_bounded_rounds() {
        let dir = folder("waiting films");
        for i in 0..65u8 {
            std::fs::write(dir.join(format!(".Recording {i}.mp4.{i:016x}.saving")), [i]).unwrap();
        }
        let first = put_waiting_back(&dir, |_| true);
        assert_eq!(first.len(), 64);
        assert_eq!(waiting_in(&dir).count(), 1);
        assert_eq!(put_waiting_back(&dir, |_| true).len(), 1);
        for i in 0..65u8 {
            assert_eq!(std::fs::read(dir.join(format!("Recording {i}.mp4"))).unwrap(), [i]);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_recording_put_back_takes_its_own_name_when_it_is_free() {
        let d = folder("put back, free");
        let (from, path) = (d.join(".Recording 1.mp4.0001.saving"), d.join("Recording 1.mp4"));
        std::fs::write(&from, b"first").unwrap();
        assert_eq!(put_back(&from, &path), Some(path.clone()));
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert!(!from.exists());
    }

    #[test]
    fn a_recording_put_back_never_replaces_the_one_that_took_its_name() {
        let d = folder("put back, taken");
        let (from, path) = (d.join(".Recording 1.mp4.0001.saving"), d.join("Recording 1.mp4"));
        std::fs::write(&from, b"first").unwrap();
        // (the next recording took the name while the first one's dialog was open)
        std::fs::write(&path, b"second").unwrap();
        let to = put_back(&from, &path).expect("a place");
        assert_eq!(to, d.join("Recording 1 (2).mp4"));
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read(&to).unwrap(), b"first");
        assert!(!from.exists());
        // (and a third finds the next name)
        std::fs::write(&from, b"third").unwrap();
        assert_eq!(put_back(&from, &path), Some(d.join("Recording 1 (3).mp4")));
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
    }

    #[test]
    fn recovery_leaves_unrelated_files_and_folders_alone() {
        let d = folder("waiting, other files");
        let note = d.join(".notes.txt.0123456789abcdef.saving");
        let folder = d.join(".Recording 9.mp4.0123456789abcdef.saving");
        std::fs::write(&note, b"other program").unwrap();
        std::fs::create_dir(&folder).unwrap();
        let gif = d.join(".My work 1.GIF.fedcba9876543210.saving");
        std::fs::write(&gif, b"gif").unwrap();
        let ready = put_waiting_back(&d, |_| true);
        assert_eq!(ready, [(d.join("My work 1.GIF"), true)]);
        assert!(note.is_file() && folder.is_dir() && !d.join("notes.txt").exists());
        #[cfg(windows)]
        assert!(!any_waiting(&d));
        #[cfg(windows)]
        {
            let film = ".Skyshot film 24-1b12af89c2345678.part";
            std::fs::write(d.join(format!(".{film}.0011223344556677.saving")), b"only copy").unwrap();
            assert_eq!(put_waiting_back(&d, |_| true), [(d.join(film), true)]);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A film whose save dialog a sudden end took away (a crash, a log off, the power) has its
    /// own name again at the next start, once; not one whose dialog is still up in another
    /// Skyshot, nor a file that is none of ours.
    #[test]
    fn a_film_left_waiting_for_its_place_is_put_back_at_the_next_start() {
        let d = folder("waiting, put back");
        let film = d.join(".Recording 5.mp4.0123456789abcdef.saving");
        std::fs::write(&film, b"film").unwrap();
        let others = [".Recording 6.mp4.saving", ".notes.txt.0123.saving", "Recording 7.mp4", ".Skyshot film 1-0.part"];
        for name in others {
            std::fs::write(d.join(name), b"other").unwrap();
        }
        let asking = std::fs::File::open(&film).unwrap();
        asking.lock().unwrap();
        let found = || put_waiting_back(&d, |p| p.ends_with("Recording 5.mp4"));
        assert!(found().is_empty(), "its dialog is still up");
        drop(asking);
        let at = d.join("Recording 5.mp4");
        assert_eq!(found(), [(at.clone(), true)]);
        assert_eq!(std::fs::read(&at).unwrap(), b"film");
        assert!(found().is_empty() && !film.exists(), "said twice");
        assert!(others.iter().all(|n| d.join(n).exists()));
    }

    /// While the save dialog of a film is up, the next recording may take its name: neither is
    /// lost, whatever the dialog comes to.
    #[test]
    fn a_film_asked_about_and_the_next_one_are_both_kept() {
        let d = folder("waiting, two");
        let film = |n: u8| {
            let path = reserve(&d, "Recording", "mp4");
            std::fs::write(&path, [n]).unwrap();
            path
        };
        let (first, mine) = (film(1), d.join("Mine.mp4"));
        let kept = ask_where(first.clone(), |_, name, _| {
            assert_eq!(name, "Recording 1.mp4");
            assert_eq!(film(2), first, "the next one took the name");
            assert!(put_waiting_back(&d, |_| true).is_empty(), "another Skyshot leaves it alone");
            Saved::To(mine.clone())
        });
        assert_eq!(kept.as_ref(), Some(&mine));
        assert_eq!((std::fs::read(&mine).unwrap(), std::fs::read(&first).unwrap()), (vec![1], vec![2]));
        // (the dialog failed, the name taken: beside the other)
        let kept = ask_where(first.clone(), |_, _, _| {
            film(3);
            Saved::Failed
        });
        let second = d.join("Recording 1 (2).mp4");
        assert_eq!(kept.as_ref(), Some(&second));
        assert_eq!((std::fs::read(&second).unwrap(), std::fs::read(&first).unwrap()), (vec![2], vec![3]));
        assert_eq!(ask_where(first.clone(), |_, _, _| Saved::Cancelled), Some(first));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "nothing is left waiting");
    }

    /// Even an empty file may belong to someone else.
    #[test]
    fn a_finished_film_never_replaces_another_file() {
        let d = folder("settle");
        let part = |n: u8| {
            let p = part_name(&d, ".Skyshot film ", ".part");
            std::fs::write(&p, [n; 100]).unwrap();
            p
        };
        let to = reserve(&d, "Recording", "mp4");
        assert_eq!(settle(&part(1), &to), to);
        assert_eq!(settle(&part(2), &to), d.join("Recording 1 (2).mp4"));
        assert_eq!(settle(&part(3), &to), d.join("Recording 1 (3).mp4"));
        let all = [&to, &d.join("Recording 1 (2).mp4"), &d.join("Recording 1 (3).mp4")].map(|p| std::fs::read(p).unwrap());
        assert_eq!(all, [vec![1; 100], vec![2; 100], vec![3; 100]]);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        // (no name was held for it: it goes there all the same)
        assert_eq!(settle(&part(4), &d.join("Film.mp4")), d.join("Film.mp4"));
        // (the name of a film is let go only while there is nothing in it)
        let empty = reserve(&d, "Recording", "mp4");
        assert!(!empty.exists() && to.exists());
    }

    /// A portable copy whose own folders cannot be made ("Screenshots" and "Recordings" are
    /// files in "Skyshot data"): nothing goes to Pictures or Videos instead without a word.
    /// A folder chosen in Settings is used as ever.
    #[test]
    fn a_portable_copy_never_saves_outside_its_folder_without_a_word() {
        let _lock = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = folder("portable, blocked");
        let data = d.join(crate::config::PORTABLE_FOLDER);
        std::fs::create_dir(&data).unwrap();
        for name in ["Screenshots", "Recordings"] {
            std::fs::write(data.join(name), b"").unwrap();
        }
        crate::config::PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = Some(data.clone()));
        let (shots, films) = (data.join("Screenshots"), data.join("Recordings"));
        // ("not portable" and "portable, but its folder cannot be made" are told apart)
        assert_eq!(crate::config::portable_out(false), Some(Err(shots.clone())));
        assert_eq!(crate::config::portable_out(true), Some(Err(films.clone())));
        assert_eq!((pictures_place(), videos_place()), (Err(shots.clone()), Err(films.clone())));
        // (where a file would go is that folder, never Pictures or Videos)
        assert_eq!((pictures_dir(), videos_dir()), (shots.clone(), films.clone()));
        // and the save says so, with nothing written anywhere
        assert_eq!(place(false, "Screenshot", "png", 0), Err(Unplaced::Unavailable(shots.clone())));
        assert_eq!(place(true, "Recording", "mp4", 0), Err(Unplaced::Unavailable(films.clone())));
        assert!(std::fs::metadata(&shots).unwrap().is_file() && std::fs::read_dir(&data).unwrap().count() == 2);
        // A folder chosen in Settings is used as ever.
        let mine = folder("portable, chosen");
        crate::config::update(|c| c.shots_dir = mine.to_string_lossy().to_string());
        assert_eq!(pictures_place(), Ok(mine.clone()));
        let p = place(false, "Screenshot", "png", 0).expect("a place");
        assert_eq!(p.path, mine.join("Screenshot 1.png"));
        assert!(!p.chosen);
        crate::config::update(|c| c.shots_dir = String::new());
        // (once the folder can be made, it is)
        std::fs::remove_file(&shots).unwrap();
        assert_eq!(pictures_place(), Ok(shots.clone()));
        assert!(shots.is_dir());
        crate::config::PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&mine);
    }

    /// The recordings folder that was chosen is not there (a drive taken off; a file stands in
    /// its way here): the film goes to the usual one, and its end says so, once. It went there
    /// without a word.
    #[test]
    fn a_film_that_goes_elsewhere_says_so_in_the_end() {
        let _lock = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = folder("elsewhere");
        crate::config::PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = Some(d.clone()));
        std::fs::write(d.join("drive"), b"").unwrap();
        let away = d.join("drive").join("Films");
        crate::config::update(|c| c.videos_dir = away.to_string_lossy().into_owned());
        let usual = d.join("Recordings");
        assert_eq!(begin_film("mp4"), usual.join("Recording 1.mp4"));
        let (title, line) = film_elsewhere().expect("a word");
        assert!(title.contains("not available") && line.contains(&*usual.to_string_lossy()), "{title}: {line}");
        assert_eq!(film_elsewhere(), None, "once");
        // (asked where it goes, the person knows)
        begin_film("mp4");
        crate::config::update(|c| c.ask_save = true);
        assert_eq!(film_elsewhere(), None);
        crate::config::update(|c| c.ask_save = false);
        // the drive is back
        std::fs::remove_file(d.join("drive")).unwrap();
        assert_eq!(begin_film("gif"), away.join("Recording 1.gif"));
        assert_eq!(film_elsewhere(), None);
        crate::config::update(|c| c.videos_dir = String::new());
        crate::config::PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_picture_says_its_own_density_whatever_the_last_capture_was() {
        let img = Image { w: 4, h: 4, px: vec![128; 64] };
        let plain = encode_png_at(&img, 100).unwrap();
        let retina = encode_png_at(&img, 200).unwrap();
        let has = |d: &[u8]| d.windows(4).any(|w| w == b"pHYs");
        assert!(!has(&plain));
        assert!(has(&retina));
        // (both are the same picture)
        assert_eq!(decode_png(&plain).unwrap().px, decode_png(&retina).unwrap().px);
    }

    /// A picture like a screen: windows of colour with lines of "text" on them, a little noise.
    fn screen_like(w: u32, h: u32) -> Image {
        let mut seed = 0x2545F491u32;
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let (bx, by) = (x / 480, y / 270);
                let text = (y % 24) < 12 && (x / 7 + y / 24 * 3) % 9 < 6 && (seed & 3) != 0;
                let v = if text { [20, 20, 24] } else { [(40 + bx * 23) as u8, (60 + by * 19) as u8, (90 + (bx + by) * 11) as u8] };
                px.extend_from_slice(&[v[0], v[1], v[2], 255]);
            }
        }
        Image { w, h, px }
    }

    #[test]
    fn seeded_crops_keep_their_pixels_through_a_png_and_a_copy() {
        let img = screen_like(53, 35);
        let shot = Shot { w: 53, h: 35, x: -53, y: -35, px: img.px };
        for v in crate::samples(0x934d_56b2).take(2048) {
            let (x, y) = ((v % 53) as i32, ((v >> 8) % 35) as i32);
            let (r, b) = (x + 1 + ((v >> 16) % 40) as i32, y + 1 + (v >> 27) as i32);
            let mut crop = crop(&shot, x, y, r, b, &[]).unwrap();
            assert_eq!((crop.w, crop.h), ((r.min(53) - x) as u32, (b.min(35) - y) as u32));
            for (row, bytes) in crop.px.chunks_exact(crop.w as usize * 4).enumerate() {
                let start = ((row + y as usize) * 53 + x as usize) * 4;
                assert_eq!(bytes, &shot.px[start..start + bytes.len()]);
            }
            if v & 1 == 1 {
                for (i, p) in crop.px.chunks_exact_mut(4).enumerate() {
                    p[3] = (v as u8).wrapping_add(i as u8);
                }
            }
            let png = whole_png(&crop, v & 1 == 1);
            let (back, clear) = decode_png_clear(&png).unwrap();
            assert_eq!(back.px, crop.px, "case {v}");
            assert_eq!(clear, crop.px.chunks_exact(4).any(|p| p[3] != 255));
            assert_eq!(decode_png_flat(&png).unwrap().px, on_white(&crop).px);
            // Lose the tail at a different byte in each picture, including inside IEND.
            assert!(decode_png_clear(&png[..v as usize % png.len()]).is_none(), "accepted a cut PNG, case {v}");
        }
    }

    #[test]
    fn the_png_reader_bounds_the_canvas_before_allocating() {
        assert!(canvas_fits(10_000, 15_000));
        assert!(!canvas_fits(u32::MAX, u32::MAX));
        let mut png = Vec::new();
        let mut enc = png::Encoder::new(&mut png, 10_000, 15_001);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().finish().ok();
        let tiny = whole_png(&screen_like(1, 1), true);
        // Reuse only the small file's data and end chunks.
        png.truncate(33);
        png.extend_from_slice(&tiny[33..]);
        assert!(png_size(&png).is_none());
    }

    #[test]
    #[ignore = "cargo test --release png_read_cost -- --ignored --nocapture"]
    fn png_read_cost() {
        let mut img = screen_like(3840, 2160);
        for p in img.px.chunks_exact_mut(4).step_by(5) { p[3] = 128; }
        let png = encode_png_clear_at(&img, 100).unwrap();
        let mut times = Vec::new();
        for _ in 0..9 {
            let start = std::time::Instant::now();
            let back = decode_png_flat(&png).unwrap();
            times.push(start.elapsed().as_micros());
            assert_eq!(back.px.len(), img.px.len());
        }
        times.sort_unstable();
        eprintln!("4K RGBA on white, median {} us, best {} us", times[4], times[0]);
    }

    /// A PNG packed as it was before `encode_rows`: the whole picture turned first, then packed
    /// in one piece (`alpha`: with its see-through pixels).
    fn whole_png(img: &Image, alpha: bool) -> Vec<u8> {
        let n = if alpha { 4 } else { 3 };
        let mut raw = Vec::with_capacity(img.w as usize * img.h as usize * n);
        for p in img.px.as_chunks::<4>().0 {
            raw.extend_from_slice(&[p[2], p[1], p[0], p[3]][..n]);
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, img.w, img.h);
            enc.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            enc.write_header().unwrap().write_image_data(&raw).unwrap();
        }
        out
    }

    /// The PNG packed a band of rows at a time is the same picture as one packed whole, with and
    /// without its see-through pixels, at any height (a last band that is not whole too), and
    /// no larger.
    #[test]
    fn a_png_packed_by_bands_is_the_same_picture() {
        for (w, h) in [(1, 1), (37, 5), (300, 77), (640, 400)] {
            let mut img = screen_like(w, h);
            for (i, p) in img.px.chunks_exact_mut(4).enumerate() {
                p[3] = (i * 7 % 256) as u8;
            }
            for alpha in [false, true] {
                let ours = if alpha { encode_png_clear_at(&img, 0) } else { encode_png_at(&img, 0) }.unwrap();
                let whole = whole_png(&img, alpha);
                let (a, b) = (decode_png(&ours).unwrap(), decode_png(&whole).unwrap());
                assert_eq!((a.w, a.h), (w, h));
                assert!(a.px == b.px, "{w} x {h}, alpha {alpha}: another picture");
                assert!(ours.len() <= whole.len() + 64, "{w} x {h}: {} bytes, whole {}", ours.len(), whole.len());
            }
        }
        // (a picture whose pixels do not fill it is no PNG)
        assert!(encode_png(&Image { w: 10, h: 10, px: vec![0; 12] }).is_none());
    }

    /// (by hand) How long a 4K screen takes to pack as a PNG, a band of rows at a time and, as it
    /// was, whole; and how large it is:
    /// `cargo test --release png_time -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn png_time() {
        let img = screen_like(3840, 2160);
        for (name, f) in [("by bands", &(|i: &Image| encode_png(i).unwrap()) as &dyn Fn(&Image) -> Vec<u8>), ("whole", &|i: &Image| whole_png(i, false))] {
            let mut times = Vec::new();
            let mut size = 0;
            for _ in 0..9 {
                let t = std::time::Instant::now();
                size = f(&img).len();
                times.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(|a, b| a.total_cmp(b));
            eprintln!("4K PNG {name}: median {:.1} ms, best {:.1} ms, {:.2} MB", times[4], times[0], size as f64 / 1048576.0);
        }
    }

    /// A lens shows nothing that a blur, pixels or a cover put later over the place it looks
    /// at hides: two pictures that differ only under a later cover come out the same, and
    /// under a later blur the lens shows the place blurred (as a lens put after the blur does).
    #[test]
    fn a_lens_keeps_nothing_that_a_later_cover_or_blur_hides() {
        let (sw, sh) = (400, 300);
        let picture = |secret: bool| {
            let mut px = screen_like(sw as u32, sh as u32).px;
            if secret {
                // (the detail to hide: a few bright strokes at the place the lens looks at)
                for y in (90..110).step_by(4) {
                    for x in 80..120 {
                        px[((y * sw + x) * 4) as usize..((y * sw + x) * 4 + 3) as usize].fill(255);
                    }
                }
            }
            Shot { x: 0, y: 0, w: sw, h: sh, px }
        };
        let lens = Mark::Lens { l: 200.0, t: 40.0, r: 340.0, b: 180.0, sx: 100.0, sy: 100.0 };
        let marks = [lens.clone(), Mark::Cover { l: 70.0, t: 80.0, r: 130.0, b: 120.0 }];
        let (a, b) = (crop(&picture(false), 0, 0, sw, sh, &marks).unwrap(), crop(&picture(true), 0, 0, sw, sh, &marks).unwrap());
        let differ = a.px.chunks(4).zip(b.px.chunks(4)).filter(|(x, y)| x != y).count();
        assert_eq!(differ, 0, "{differ} pixels tell what the cover hides");
        // (under a blur: the lens's pixels are those of a lens that looks at the blurred place)
        let blur = Mark::Blur { l: 70.0, t: 80.0, r: 130.0, b: 120.0, k: 4.0 };
        let shot = picture(true);
        let after = crop(&shot, 0, 0, sw, sh, &[lens.clone(), blur.clone()]).unwrap();
        let before = crop(&shot, 0, 0, sw, sh, &[blur, lens]).unwrap();
        let (cx, cy, rad) = crate::draw::lens_circle(200.0, 40.0, 340.0, 180.0);
        let mut differ = 0;
        for y in 0..sh {
            for x in 0..sw {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if dx * dx + dy * dy < (rad - 8.0) * (rad - 8.0) {
                    let i = ((y * sw + x) * 4) as usize;
                    differ += (after.px[i..i + 3] != before.px[i..i + 3]) as usize;
                }
            }
        }
        assert_eq!(differ, 0, "{differ} pixels of the lens are not blurred");
    }

    /// The picture with its marks as `crop` made it before `marked_part`: drawn on a copy of the
    /// whole screen.
    fn crop_on_whole(shot: &Shot, l: i32, t: i32, r: i32, b: i32, marks: &[Mark]) -> Image {
        let mut marked = shot.px.clone();
        {
            let mut pm = tiny_skia::PixmapMut::from_bytes(&mut marked, shot.w as u32, shot.h as u32).unwrap();
            crate::draw::draw_spots(&mut pm, marks, (l as f32, t as f32, r as f32, b as f32), 0.0, 0.0, 1.0);
            crate::draw::draw_marks_in(&mut pm, marks, 0.0, 0.0, |_| 1.0, Some((l, t, r, b)));
        }
        let whole = Shot { x: 0, y: 0, w: shot.w, h: shot.h, px: marked };
        crop(&whole, l, t, r, b, &[]).unwrap()
    }

    /// Marks of every kind drawn for a picture are the same pixels, to the last one, as when
    /// they were drawn on a copy of the whole screen: in an area in the middle, at the
    /// screen's edges, with marks that run out of the area, past the screen's edge, bent,
    /// very wide, a lens that shows a place far from it.
    #[test]
    fn the_marks_are_drawn_as_on_the_whole_screen() {
        use crate::draw::{Arrow, ShapeKind};
        let (sw, sh) = (900, 600);
        let shot = Shot { x: 0, y: 0, w: sw, h: sh, px: screen_like(sw as u32, sh as u32).px };
        let c = crate::ui::overlay::COLORS[0];
        let marks_at = |x: f32, y: f32| -> Vec<Mark> {
            let mut bent = Arrow::new(x, y, x + 260.0, y + 40.0, c, 6.0);
            (bent.bx, bent.by) = (30.0, 120.0);
            let mut two = Arrow::new(x + 300.0, y + 200.0, x - 40.0, y + 10.0, c, 22.0);
            two.heads = 2;
            vec![
                Mark::Arrow(bent),
                Mark::Arrow(two),
                Mark::Arrow(Arrow::new(x + 10.5, y + 300.3, x + 700.0, y + 520.7, c, 40.0)),
                Mark::Rect { l: x - 20.3, t: y + 5.0, r: x + 140.7, b: y + 90.2, color: c, width: 9.0 },
                Mark::Shape { l: x + 40.0, t: y + 60.0, r: x + 200.5, b: y + 180.0, color: c, width: 7.0, kind: ShapeKind::Star },
                Mark::Shape { l: x + 100.0, t: y - 30.0, r: x + 260.0, b: y + 70.0, color: c, width: 5.0, kind: ShapeKind::Ellipse },
                Mark::Shape { l: x + 150.0, t: y + 150.0, r: x + 230.0, b: y + 240.0, color: c, width: 5.0, kind: ShapeKind::Triangle },
                Mark::Pen { pts: vec![(x, y + 100.0), (x + 50.3, y + 140.0), (x + 90.0, y + 90.6), (x + 400.0, y + 330.0)], color: c, width: 6.0, marker: false },
                Mark::Pen { pts: vec![(x + 20.0, y + 200.0), (x + 300.0, y + 210.0)], color: c, width: 10.0, marker: true },
                Mark::Text { x: x + 30.4, y: y + 250.6, text: "Marks at the edge".into(), color: c, px: 28.0 },
                Mark::Callout { x: x + 220.0, y: y + 20.0, text: "Callout".into(), color: c, px: 20.0, dx: 60.0, dy: -40.0 },
                Mark::Label { x: x + 260.0, y: y + 280.0, text: "Label".into(), color: c, px: 18.0 },
                Mark::Step { x: x + 10.0, y: y + 10.0, n: 3, color: c, r: 16.0 },
                Mark::Blur { l: x + 60.0, t: y + 20.0, r: x + 200.0, b: y + 120.0, k: 1.0 },
                Mark::BlurShape { l: x + 220.0, t: y + 100.0, r: x + 320.0, b: y + 220.0, k: 1.0, pts: vec![(0.0, 0.0), (1.0, 0.2), (0.6, 1.0)] },
                Mark::Pixel { l: x + 120.0, t: y + 200.0, r: x + 260.0, b: y + 300.0, k: 1.0 },
                Mark::Spot { l: x + 30.0, t: y + 30.0, r: x + 160.0, b: y + 130.0 },
                Mark::Lens { l: x + 150.0, t: y + 40.0, r: x + 250.0, b: y + 140.0, sx: x + 500.0, sy: y + 380.0 },
            ]
        };
        let mut checked = 0;
        for (l, t, r, b) in [(200, 150, 520, 400), (0, 0, 300, 200), (600, 380, 900, 600), (10, 300, 890, 590), (0, 0, 900, 600)] {
            for (x, y) in [(l as f32 + 20.0, t as f32 + 15.0), (r as f32 - 60.0, b as f32 - 50.0), (l as f32 - 100.0, t as f32 - 80.0)] {
                let marks = marks_at(x, y);
                // (each kind alone, and all of them together)
                for (k, one) in (0..marks.len()).map(|k| vec![marks[k].clone()]).chain(std::iter::once(marks.clone())).enumerate() {
                    let ours = crop(&shot, l, t, r, b, &one).unwrap();
                    let whole = crop_on_whole(&shot, l, t, r, b, &one);
                    assert!(ours.px == whole.px, "area {:?}, marks at {:?}: mark {k} (all of them: {})", (l, t, r, b), (x, y), marks.len());
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 5 * 3 * 19);
        // (only the part that holds them is copied: here much less than the whole screen)
        let (gw, gh) = marked_part(sw, sh, 300, 200, &[Mark::Rect { l: 20.0, t: 20.0, r: 100.0, b: 100.0, color: c, width: 4.0 }]);
        assert!(gw * gh < (sw * sh / 2) as usize, "{gw} x {gh}");
        // (and the whole picture where a mark reaches past every bound)
        assert_eq!(marked_part(sw, sh, 300, 200, &[Mark::Rect { l: 20.0, t: 20.0, r: f32::INFINITY, b: 100.0, color: c, width: 4.0 }]), (900, 600));
    }
}
