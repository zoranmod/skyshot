//! A pinned screenshot as a picture: the selection, with its marks, kept on the screen above the
//! windows. It has a soft shadow and a hairline; under the pointer, three small buttons at its
//! top right (copy, save, close). The same on every system; the window itself is each system's
//! own (src/win/pin.rs). Dragged, it moves; the wheel makes it larger or smaller; a double
//! click closes it.

use crate::draw::*;
use crate::output::Image;
use tiny_skia::{FillRule, FilterQuality, Paint, Pattern, Pixmap, PixmapMut, SpreadMode, Transform};

/// Room around the picture for its shadow, in units.
pub const M: f32 = 34.0;
/// The smallest and the largest a pinned picture is shown, against its own size.
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 4.0;
/// How many pictures can be pinned at once.
pub const MAX: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Copy,
    Save,
    Close,
}

pub struct View<'a> {
    /// The picture, as `prepare` made it.
    pub pm: &'a Pixmap,
    /// Screen pixels to a pixel of the picture.
    pub zoom: f32,
    /// The pointer is on the picture: its buttons show.
    pub over: bool,
    pub hover: Option<Item>,
}

/// The picture ready to be drawn (opaque, whatever the capture left in its fourth byte).
pub fn prepare(img: &Image) -> Option<Pixmap> {
    let mut pm = Pixmap::new(img.w, img.h)?;
    let d = pm.data_mut();
    if d.len() != img.px.len() {
        return None;
    }
    d.copy_from_slice(&img.px);
    for p in d.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Some(pm)
}

/// The next zoom for a turn of the wheel, kept so that the picture stays at least 48 pixels on
/// its shorter side (and within the limits).
pub fn zoomed(zoom: f32, up: bool, w: u32, h: u32) -> f32 {
    let least = (48.0 / w.min(h).max(1) as f32).min(1.0);
    (zoom * if up { 1.1 } else { 1.0 / 1.1 }).clamp(ZOOM_MIN.max(least).min(1.0), ZOOM_MAX)
}

/// How large the picture is on the screen, in pixels.
pub fn size(w: u32, h: u32, zoom: f32) -> (i32, i32) {
    (((w as f32 * zoom).round() as i32).max(1), ((h as f32 * zoom).round() as i32).max(1))
}

/// The buttons and where they are, in pixels from the picture's top-left corner: as many as fit
/// across it, the close button first.
pub fn items(pw: i32, ph: i32, s: f32) -> Vec<(Item, [f32; 4])> {
    let (b, gap, pad) = ((26.0 * s).round(), (4.0 * s).round(), (6.0 * s).round());
    let mut out = Vec::new();
    if (ph as f32) < b + 2.0 * pad {
        return out;
    }
    let mut x = pw as f32 - pad - b;
    for it in [Item::Close, Item::Save, Item::Copy] {
        if x < pad {
            break;
        }
        out.push((it, [x, pad, b, b]));
        x -= b + gap;
    }
    out
}

/// Draws the pinned picture into a premultiplied BGRA buffer of lw x lh pixels: the picture is
/// pw x ph pixels, with `M` units of room around it.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, pw: i32, ph: i32, v: &View) {
    buf.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
    let o = (M * s).round();
    let (x, y, w, h) = (o, o, pw as f32, ph as f32);
    let r = (5.0 * s).min(w.min(h) / 4.0);
    // A soft shadow that fades out with no visible edge, and a thin contact line.
    for i in (1..=14).rev() {
        let g = i as f32 * 2.0 * s;
        let f = 1.0 - i as f32 / 15.0;
        let a = (16.0 * f * f).round().max(1.0) as u8;
        fill_rrect(&mut pm, x - g, y - g + 8.0 * s, w + 2.0 * g, h + 2.0 * g, r + g, 0x000000, a);
    }
    stroke_rrect(&mut pm, x - 1.0, y - 1.0, w + 2.0, h + 2.0, r + 1.0, 1.0, 0x000000, 90);
    if let Some(path) = rrect(x, y, w, h, r) {
        let mut p = Paint::default();
        p.anti_alias = true;
        let (kx, ky) = (w / v.pm.width() as f32, h / v.pm.height() as f32);
        // (at its own size the picture is put down pixel for pixel)
        let q = if (v.zoom - 1.0).abs() < 0.001 { FilterQuality::Nearest } else { FilterQuality::Bilinear };
        p.shader = Pattern::new(v.pm.as_ref(), SpreadMode::Pad, q, 1.0, Transform::from_scale(kx, ky).post_translate(x, y));
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }
    // A light hairline, so that a dark picture has an edge on a dark desktop.
    stroke_rrect(&mut pm, x, y, w, h, r, 1.0, 0xffffff, if v.over { 70 } else { 36 });
    if !v.over {
        return;
    }
    for (it, [bx, by, bw, bh]) in items(pw, ph, s) {
        let (bx, by) = (x + bx, y + by);
        let hot = v.hover == Some(it);
        fill_rrect(&mut pm, bx, by, bw, bh, 7.0 * s, 0x10131a, if hot { 235 } else { 190 });
        stroke_rrect(&mut pm, bx, by, bw, bh, 7.0 * s, 1.0, 0xffffff, if hot { 70 } else { 40 });
        let icon = match it {
            Item::Copy => Icon::Copy,
            Item::Save => Icon::Save,
            Item::Close => Icon::Close,
        };
        draw_icon(&mut pm, icon, bx + bw / 2.0, by + bh / 2.0, 15.0 * s, if hot { 0xffffff } else { 0xd7dce6 });
    }
}
