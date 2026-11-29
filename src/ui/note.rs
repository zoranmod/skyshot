//! Skyshot's own small notes ("Screenshot saved"), in the same glass as the rest, instead of
//! system notifications. Here is how one is measured and drawn; its window is the platform's.

use crate::draw::*;
use crate::glass;
use crate::text::{self, Font};
use tiny_skia::{Pixmap, PixmapMut};

pub const M: f32 = 34.0; // room around the note for its shadow
pub const H: f32 = 52.0;
pub const FADE_IN: u128 = 140;
pub const FADE_OUT: u128 = 240;

/// The end of the text that fits in `max` pixels, with an ellipsis in front (for paths).
pub fn fit(t: &str, max: i32, s: f32) -> String {
    if text::measure(t, Font::Small, s).0 <= max {
        return t.to_string();
    }
    let chars: Vec<char> = t.chars().collect();
    for start in 1..chars.len() {
        let cut: String = std::iter::once('…').chain(chars[start..].iter().copied()).collect();
        if text::measure(&cut, Font::Small, s).0 <= max {
            return cut;
        }
    }
    String::new()
}

/// The detail line cut to fit, and the note's width in design units: as wide as its text,
/// within reason.
pub fn measure(title: &str, detail: &str, s: f32) -> (String, f32) {
    let detail = fit(detail, (380.0 * s) as i32, s);
    let tw = text::measure(title, Font::Strong, s).0.max(text::measure(&detail, Font::Small, s).0) as f32 / s;
    (detail, 56.0 + tw + 18.0)
}

/// How long the note stays, in milliseconds: longer text stays longer.
pub fn hold_ms(detail: &str) -> u128 {
    2400 + (detail.chars().count() as u128).min(120) * 35
}

/// How see-through the note is `e` milliseconds after it appeared (0 to 255); None once it
/// is over.
pub fn alpha_at(e: u128, hold: u128) -> Option<u8> {
    if e < FADE_IN {
        Some((e * 255 / FADE_IN) as u8)
    } else if e < FADE_IN + hold {
        Some(255)
    } else if e < FADE_IN + hold + FADE_OUT {
        Some((255 - (e - FADE_IN - hold) * 255 / FADE_OUT) as u8)
    } else {
        None
    }
}

/// Draws the note into a premultiplied BGRA buffer of lw x lh pixels; the note itself is
/// pw x ph pixels with room for its shadow around it. `good` gives it the green tick (a file
/// was saved, something was copied); otherwise it is a blue "i".
pub fn render(buf: &mut [u8], lw: i32, lh: i32, s: f32, title: &str, detail: &str, bd: Option<&Pixmap>, pw: i32, ph: i32, good: bool) {
    buf.fill(0);
    let o = (M * s).round();
    if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
        glass::panel(&mut pm, bd, o, o, pw as f32, ph as f32, 14.0 * s, s * 0.8, 150);
        // A tinted tile with a tick, as the icon tiles in the panel.
        let (tx, ty, ts) = (o + 12.0 * s, o + (H - 30.0) / 2.0 * s, 30.0 * s);
        let tint = if good { 0x7fd9a4 } else { 0x7dacff };
        fill_rrect(&mut pm, tx, ty, ts, ts, 8.0 * s, tint, 46);
        stroke_rrect(&mut pm, tx, ty, ts, ts, 8.0 * s, 1.0, tint, 60);
        let icon = if good { Icon::Check } else { Icon::Info };
        draw_icon(&mut pm, icon, tx + ts / 2.0, ty + ts / 2.0, 18.0 * s, tint);
    }
    let th = text::measure("Ag", Font::Strong, s).1;
    let sh = text::measure("Ag", Font::Small, s).1;
    let tx = (o + 54.0 * s).round() as i32;
    if detail.is_empty() {
        text::draw(buf, lw, lh, tx, (o + H * s / 2.0) as i32 - th / 2, title, Font::Strong, ink(), 255, s);
    } else {
        let top = (o + (H * s - (th + sh) as f32) / 2.0).round() as i32;
        text::draw(buf, lw, lh, tx, top, title, Font::Strong, ink(), 255, s);
        text::draw(buf, lw, lh, tx, top + th, detail, Font::Small, muted(), 255, s);
    }
}
