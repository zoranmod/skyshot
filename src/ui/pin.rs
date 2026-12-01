//! A pinned screenshot as a picture: the selection, with its marks, kept on the screen above the
//! windows. It has a soft shadow and a hairline; under the pointer, three small buttons at its
//! top right (copy, save, close). The same on every system; the window itself is each system's
//! own (src/win/pin.rs). Dragged, it moves; the wheel makes it larger or smaller, and so does
//! a drag of one of its corners (the corner across stays where it is); a double click closes it.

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
    /// Pins the picture on another computer of the group too.
    Send,
}

pub struct View<'a> {
    /// The picture, as `prepare` made it.
    pub pm: &'a Pixmap,
    /// Screen pixels to a pixel of the picture.
    pub zoom: f32,
    /// The pointer is on the picture: its buttons show.
    pub over: bool,
    pub hover: Option<Item>,
    /// There is another computer the picture can be pinned on: the button for it shows.
    pub send: bool,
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

/// How near a corner of the picture a press takes hold of the corner, in units.
pub const GRIP: f32 = 18.0;

/// A corner of the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The corner of a picture of pw x ph pixels that the point (x, y) is on, in pixels from the
/// picture's top-left corner; None in the middle and on a picture too small to have a middle.
/// (The buttons at the top right come first in a hit test: they lie on that corner.)
pub fn corner_at(x: f32, y: f32, pw: i32, ph: i32, s: f32) -> Option<Corner> {
    let (w, h) = (pw as f32, ph as f32);
    let g = (GRIP * s).min(w / 3.0).min(h / 3.0);
    if x < 0.0 || y < 0.0 || x >= w || y >= h {
        return None;
    }
    match (x < g, x >= w - g, y < g, y >= h - g) {
        (true, _, true, _) => Some(Corner::TopLeft),
        (_, true, true, _) => Some(Corner::TopRight),
        (true, _, _, true) => Some(Corner::BottomLeft),
        (_, true, _, true) => Some(Corner::BottomRight),
        _ => None,
    }
}

/// The zoom at which a picture of iw x ih pixels fills a box of w x h screen pixels dragged out
/// by a corner: its shape is kept, the larger of the two wishes counts, and it stays within
/// the same limits as with the wheel.
pub fn zoom_for(w: f32, h: f32, iw: u32, ih: u32) -> f32 {
    let (iw, ih) = (iw.max(1) as f32, ih.max(1) as f32);
    let least = (48.0 / iw.min(ih)).min(1.0);
    (w / iw).max(h / ih).clamp(ZOOM_MIN.max(least).min(1.0), ZOOM_MAX)
}

/// Where the picture's top-left corner goes when it is resized by `corner` to nw x nh pixels:
/// the corner across from it stays where it is. (x, y) and pw x ph are where and how large
/// the picture is now.
pub fn anchored(corner: Corner, x: i32, y: i32, pw: i32, ph: i32, nw: i32, nh: i32) -> (i32, i32) {
    match corner {
        Corner::BottomRight => (x, y),
        Corner::BottomLeft => (x + pw - nw, y),
        Corner::TopRight => (x, y + ph - nh),
        Corner::TopLeft => (x + pw - nw, y + ph - nh),
    }
}

/// How large the picture is on the screen, in pixels.
pub fn size(w: u32, h: u32, zoom: f32) -> (i32, i32) {
    (((w as f32 * zoom).round() as i32).max(1), ((h as f32 * zoom).round() as i32).max(1))
}

/// The buttons and where they are, in pixels from the picture's top-left corner: as many as fit
/// across it, the close button first.
#[allow(dead_code)]
pub fn items(pw: i32, ph: i32, s: f32) -> Vec<(Item, [f32; 4])> {
    items_with(pw, ph, s, false)
}

/// The same, with the button that pins the picture on another computer when `send`.
pub fn items_with(pw: i32, ph: i32, s: f32, send: bool) -> Vec<(Item, [f32; 4])> {
    let (b, gap, pad) = ((26.0 * s).round(), (4.0 * s).round(), (6.0 * s).round());
    let mut out = Vec::new();
    if (ph as f32) < b + 2.0 * pad {
        return out;
    }
    let mut x = pw as f32 - pad - b;
    for it in [Item::Close, Item::Save, Item::Copy, Item::Send] {
        if x < pad || (it == Item::Send && !send) {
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
    // A small grip at the bottom right: the corners resize the picture.
    if w >= 60.0 * s && h >= 60.0 * s {
        for k in [1.0f32, 2.0] {
            let d = (4.0 + 4.0 * k) * s;
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(x + w - d, y + h - 3.0 * s);
            pb.line_to(x + w - 3.0 * s, y + h - d);
            if let Some(path) = pb.finish() {
                for (rgb, a, wd) in [(0x000000u32, 110u8, 2.6f32), (0xffffff, 220, 1.2)] {
                    let mut p = Paint::default();
                    p.anti_alias = true;
                    // (the buffer is BGRA: red and blue are told in the other order)
                    p.set_color_rgba8((rgb & 0xff) as u8, ((rgb >> 8) & 0xff) as u8, ((rgb >> 16) & 0xff) as u8, a);
                    let stroke = tiny_skia::Stroke { width: wd * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                    pm.stroke_path(&path, &p, &stroke, Transform::identity(), None);
                }
            }
        }
    }
    for (it, [bx, by, bw, bh]) in items_with(pw, ph, s, v.send) {
        let (bx, by) = (x + bx, y + by);
        let hot = v.hover == Some(it);
        fill_rrect(&mut pm, bx, by, bw, bh, 7.0 * s, 0x10131a, if hot { 235 } else { 190 });
        stroke_rrect(&mut pm, bx, by, bw, bh, 7.0 * s, 1.0, 0xffffff, if hot { 70 } else { 40 });
        let icon = match it {
            Item::Copy => Icon::Copy,
            Item::Save => Icon::Save,
            Item::Close => Icon::Close,
            Item::Send => Icon::Monitor,
        };
        draw_icon(&mut pm, icon, bx + bw / 2.0, by + bh / 2.0, 15.0 * s, if hot { 0xffffff } else { 0xd7dce6 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_corner_is_found_and_the_middle_is_not_one() {
        let (w, h) = (400, 300);
        assert_eq!(corner_at(2.0, 2.0, w, h, 1.0), Some(Corner::TopLeft));
        assert_eq!(corner_at(397.0, 2.0, w, h, 1.0), Some(Corner::TopRight));
        assert_eq!(corner_at(2.0, 297.0, w, h, 1.0), Some(Corner::BottomLeft));
        assert_eq!(corner_at(397.0, 297.0, w, h, 1.0), Some(Corner::BottomRight));
        for (x, y) in [(200.0, 150.0), (200.0, 2.0), (2.0, 150.0), (397.0, 150.0), (200.0, 297.0)] {
            assert_eq!(corner_at(x, y, w, h, 1.0), None, "{x} {y}");
        }
        // (beside the picture there is nothing)
        assert_eq!(corner_at(-1.0, 2.0, w, h, 1.0), None);
        assert_eq!(corner_at(400.0, 299.0, w, h, 1.0), None);
        // (a larger scaling gives a larger grip)
        assert_eq!(corner_at(30.0, 30.0, w, h, 1.0), None);
        assert_eq!(corner_at(30.0, 30.0, w, h, 2.0), Some(Corner::TopLeft));
    }

    #[test]
    fn a_small_picture_keeps_a_middle_to_move_it_by() {
        for (w, h) in [(48, 48), (60, 200), (200, 50), (20, 20)] {
            assert_eq!(corner_at(w as f32 / 2.0, h as f32 / 2.0, w, h, 2.0), None, "{w}x{h}");
        }
    }

    #[test]
    fn a_corner_drag_keeps_the_pictures_shape_and_its_limits() {
        let (iw, ih) = (800u32, 600u32);
        assert!((zoom_for(400.0, 300.0, iw, ih) - 0.5).abs() < 0.001);
        // (the larger of the two wishes counts)
        assert!((zoom_for(400.0, 600.0, iw, ih) - 1.0).abs() < 0.001);
        assert!((zoom_for(1600.0, 10.0, iw, ih) - 2.0).abs() < 0.001);
        assert_eq!(zoom_for(1.0, 1.0, iw, ih), ZOOM_MIN);
        assert_eq!(zoom_for(1e6, 1e6, iw, ih), ZOOM_MAX);
        // (a small picture is not made smaller than can be held)
        let z = zoom_for(1.0, 1.0, 60, 60);
        assert!(size(60, 60, z).0 >= 48);
        // (and the same limits as the wheel: neither goes past the other)
        let mut wheel = 1.0;
        for _ in 0..100 {
            wheel = zoomed(wheel, false, iw, ih);
        }
        assert!((wheel - zoom_for(0.0, 0.0, iw, ih)).abs() < 0.001);
    }

    #[test]
    fn the_corner_across_stays_where_it_is() {
        let (x, y, pw, ph, nw, nh) = (100, 200, 400, 300, 200, 150);
        assert_eq!(anchored(Corner::BottomRight, x, y, pw, ph, nw, nh), (100, 200));
        // (the right edge stays at 500, the bottom edge at 500)
        let (nx, ny) = anchored(Corner::TopLeft, x, y, pw, ph, nw, nh);
        assert_eq!((nx + nw, ny + nh), (x + pw, y + ph));
        let (nx, ny) = anchored(Corner::BottomLeft, x, y, pw, ph, nw, nh);
        assert_eq!((nx + nw, ny), (x + pw, y));
        let (nx, ny) = anchored(Corner::TopRight, x, y, pw, ph, nw, nh);
        assert_eq!((nx, ny + nh), (x, y + ph));
    }
}
