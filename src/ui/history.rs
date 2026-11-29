//! The clipboard history window as a picture: the last things copied, newest first, with where
//! each came from and how long ago; a click puts one back on the clipboard. The same on every
//! system, in the look of the Devices window; the window itself is each system's own
//! (src/mac/history.rs, src/win/history.rs). What it shows comes from src/history.rs.

use crate::draw::*;
use crate::glass;
use crate::history::{age, Entry};
use crate::text::{self, Font};
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

thread_local! {
    /// Thumbnails already read from disk, by picture.
    static THUMBS: std::cell::RefCell<std::collections::HashMap<String, Option<Pixmap>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A picture entry's thumbnail, ready to draw (read once, then kept).
fn thumb(e: &Entry) -> Option<Pixmap> {
    THUMBS.with(|t| {
        let mut t = t.borrow_mut();
        if t.len() > 64 {
            t.clear();
        }
        t.entry(e.image.clone())
            .or_insert_with(|| crate::history::thumb(e).and_then(|(w, h, px)| Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(w, h)?)))
            .clone()
    })
}

// Design units (multiplied by the display scaling).
pub const W: f32 = 420.0;
pub const H: f32 = 486.0;
/// Room around the window for its shadow.
pub const M: f32 = 24.0;
const P: f32 = 20.0;
const CARD_Y: f32 = 92.0;
/// The part at the top by which the window is moved (the × excepted).
pub const HEAD: f32 = CARD_Y - 8.0;
pub const ROW_H: f32 = 40.0;
/// How many entries show at once; the wheel and the arrow keys move through the rest.
pub const ROWS: usize = 8;
const CARD_H: f32 = ROWS as f32 * ROW_H + 8.0;
const FOOT_H: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    /// An entry, by its place in the whole list.
    Row(usize),
    /// "Clear all".
    Clear,
    /// The × at the top right.
    Close,
}

/// What the window shows at this moment.
#[derive(Clone)]
pub struct View {
    pub entries: Vec<Entry>,
    /// The first entry that shows.
    pub scroll: usize,
    /// The entry the arrow keys are on.
    pub selected: usize,
    pub hover: Option<Item>,
    /// What this computer is called in the list ("This Mac", "This PC").
    pub this: &'static str,
}

/// Every clickable part as (item, [x, y, w, h]) in design units.
pub fn items(v: &View) -> Vec<(Item, [f32; 4])> {
    let mut out = vec![(Item::Close, [W - P - 26.0, P - 4.0, 28.0, 28.0])];
    if !v.entries.is_empty() {
        out.push((Item::Clear, [W - P - 104.0, H - FOOT_H + 12.0, 104.0, 32.0]));
    }
    for (k, i) in (v.scroll..v.entries.len().min(v.scroll + ROWS)).enumerate() {
        out.push((Item::Row(i), [P + 4.0, CARD_Y + 4.0 + k as f32 * ROW_H, W - 2.0 * P - 8.0, ROW_H]));
    }
    out
}

/// The first line of the text, with its runs of spaces made one, and a mark when there is more.
fn first_line(t: &str) -> String {
    let mut lines = t.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or_default();
    if lines.next().is_some() {
        first + " …"
    } else {
        first
    }
}

/// Draws the window into a premultiplied BGRA buffer of lw x lh pixels (the window and the
/// room for its shadow). `bd` is the blurred screen behind it.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>) {
    buf.fill(0);
    let mut labels: Vec<(String, f32, f32, Font, u32)> = Vec::new();
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        let o = M * s;
        let u = |x: f32| o + x * s;
        let bottom = u(H).round();
        glass::panel(&mut pm, bd, o, o, W * s, bottom - o, 14.0 * s, s, 132);

        // The footer: a darker strip that follows the window's bottom corners.
        let y_foot = H - FOOT_H;
        {
            let (x0, y0, x1, y1, r) = (u(0.0) + 1.0, u(y_foot).round(), u(W) - 1.0, bottom - 1.0, 13.0 * s);
            let k = r * 0.5523;
            let mut pb = PathBuilder::new();
            pb.move_to(x0, y0);
            pb.line_to(x1, y0);
            pb.line_to(x1, y1 - r);
            pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
            pb.line_to(x0 + r, y1);
            pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(0x000000, la(34)), FillRule::Winding, Transform::identity(), None);
            }
            fill_rect(&mut pm, u(0.0) + 1.0, u(y_foot).round(), W * s - 2.0, 1.0, layer(), la(20));
        }

        // Header: the feather, the title, what it is.
        draw_logo(&mut pm, u(P + 2.0), u(P + 2.0), 44.0 * s);
        labels.push(("What you copied lately; a click copies it again".into(), P + 62.0, P + 32.0, Font::Small, muted()));
        if v.hover == Some(Item::Close) {
            fill_rrect(&mut pm, u(W - P - 26.0), u(P - 4.0), 28.0 * s, 28.0 * s, 7.0 * s, layer(), la(20));
        }
        draw_icon(&mut pm, Icon::Close, u(W - P - 12.0), u(P + 10.0), 14.0 * s, muted());

        // The card with the entries.
        let top = u(CARD_Y).round();
        let height = u(CARD_Y + CARD_H).round() - top;
        fill_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, layer(), la(13));
        stroke_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
        if v.entries.is_empty() {
            let mid = W / 2.0;
            draw_icon(&mut pm, Icon::Copy, u(mid), u(CARD_Y + CARD_H / 2.0 - 22.0), 22.0 * s, faint());
            let t = "Nothing copied yet";
            labels.push((t.into(), mid - tw(t, Font::Body) / 2.0, CARD_Y + CARD_H / 2.0, Font::Body, soft()));
            let t = "Text and screenshots you copy show here";
            labels.push((t.into(), mid - tw(t, Font::Small) / 2.0, CARD_Y + CARD_H / 2.0 + 20.0, Font::Small, muted()));
        }
        for (item, [x, y, w, h]) in items(v) {
            let Item::Row(i) = item else { continue };
            let e = &v.entries[i];
            let k = i - v.scroll;
            if k > 0 {
                fill_rect(&mut pm, u(P + 12.0), u(y).round(), (W - 2.0 * P - 24.0) * s, 1.0, layer(), la(14));
            }
            if v.hover == Some(item) || (v.hover.is_none() && v.selected == i) {
                fill_rrect(&mut pm, u(x), u(y + 2.0), w * s, (h - 4.0) * s, 7.0 * s, layer(), la(20));
            }
            // Right: where it came from and how long ago; left: the text, up to them.
            let meta = format!("{} · {}", if e.from.is_empty() { v.this } else { e.from.as_str() }, age(e.at));
            let meta = crate::ui::panel::fit_end(&meta, 150.0, Font::Small, s);
            let mw = tw(&meta, Font::Small);
            labels.push((meta, x + w - 10.0 - mw, y + (h - th(Font::Small)) / 2.0, Font::Small, muted()));
            let mut left = x + 10.0;
            if e.is_image() {
                // A picture: its thumbnail in a box at the left, then its size.
                let (bw, bh) = (46.0, h - 10.0);
                let (bx, by) = (left, y + 5.0);
                fill_rrect(&mut pm, u(bx), u(by), bw * s, bh * s, 4.0 * s, layer(), la(24));
                if let Some(t) = thumb(e) {
                    let k = (bw * s / t.width() as f32).min(bh * s / t.height() as f32);
                    let (tw_, th_) = (t.width() as f32 * k, t.height() as f32 * k);
                    let (tx, ty) = (u(bx) + (bw * s - tw_) / 2.0, u(by) + (bh * s - th_) / 2.0);
                    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..PixmapPaint::default() };
                    pm.draw_pixmap(0, 0, t.as_ref(), &paint, Transform::from_scale(k, k).post_translate(tx, ty), None);
                }
                stroke_rrect(&mut pm, u(bx), u(by), bw * s, bh * s, 4.0 * s, 1.0, layer(), la(30));
                left += bw + 10.0;
            }
            let room = x + w - 10.0 - mw - 14.0 - left;
            let what = if e.is_image() { format!("Screenshot {} × {}", e.size.0, e.size.1) } else { first_line(&e.text) };
            let line = crate::ui::panel::fit_end(&what, room, Font::Body, s);
            labels.push((line, left, y + (h - th(Font::Body)) / 2.0, Font::Body, soft()));
        }
        // A thin bar at the right when there is more than fits.
        if v.entries.len() > ROWS {
            let track = CARD_H - 16.0;
            let len = track * ROWS as f32 / v.entries.len() as f32;
            let at = track * v.scroll as f32 / v.entries.len() as f32;
            fill_rrect(&mut pm, u(W - P - 6.0), u(CARD_Y + 8.0 + at), 3.0 * s, len * s, 1.5 * s, layer(), la(60));
        }

        // The footer: how much is kept, and "Clear all".
        let t = format!("{} of {} kept on this computer", v.entries.len(), crate::history::MAX_ITEMS);
        labels.push((t, P + 4.0, y_foot + (FOOT_H - th(Font::Small)) / 2.0, Font::Small, faint()));
        for (item, [x, y, w, h]) in items(v) {
            if item != Item::Clear {
                continue;
            }
            let hot = v.hover == Some(item);
            fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(if hot { 36 } else { 18 }));
            stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(20));
            let t = "Clear all";
            labels.push((t.into(), x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
        }
    }
    let o = M * s;
    for (t, x, y, font, rgb) in labels {
        text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, font, rgb, 255, s);
    }
    // (the title is larger than any of the interface's fonts)
    text::draw_px(buf, lw, lh, (o + (P + 62.0) * s).round() as i32, (o + (P + 4.0) * s).round() as i32, "Clipboard history", 22.0 * s, ink());
}

/// Keeps the selected entry in view.
pub fn follow(v: &mut View) {
    if v.selected < v.scroll {
        v.scroll = v.selected;
    } else if v.selected >= v.scroll + ROWS {
        v.scroll = v.selected + 1 - ROWS;
    }
    v.scroll = v.scroll.min(v.entries.len().saturating_sub(ROWS));
}
