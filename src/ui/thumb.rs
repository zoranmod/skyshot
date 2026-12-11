//! The thumbnail of a capture, shown in a corner of the screen for a few seconds in place of
//! a text note: the picture small, what was done with it ("Copied", "Saved"), and buttons to
//! copy it, save it and close. A click on the picture pins it on the screen. The same card
//! shows after a PDF was saved and after a recording (`Kind`): then its buttons show the file
//! in its folder, and a recording can be trimmed. Here is how it is measured and drawn; its
//! window is each system's own.

use crate::draw::*;
use crate::glass;
use crate::output::Image;
use crate::text::{self, Font};
use tiny_skia::{Pixmap, PixmapMut, PixmapPaint, Transform};

/// The card, in design units.
pub const W: f32 = 236.0;
/// The part of it that holds the picture.
pub const PIC_H: f32 = 148.0;
/// The strip under the picture: what was done, and the buttons.
pub const BAR_H: f32 = 40.0;
pub const H: f32 = PIC_H + BAR_H;
/// Room around the card for its shadow.
pub const M: f32 = 30.0;
/// How far the card stands from the corner of the screen.
pub const EDGE: f32 = 18.0;
/// The picture's inset in its part of the card.
const INSET: f32 = 8.0;
/// How long the card stays, in milliseconds, once it is fully shown (it stays for as long as
/// the pointer is over it).
pub const HOLD_MS: u128 = 3000;

/// Whether this system lets the picture be dragged from the card into other programs (as
/// a file: a mail, a chat, a folder).
pub const DRAGS: bool = true;

/// How far the pointer moves with the button down before it is a drag and not a click, in
/// design units.
pub const DRAG_AFTER: f32 = 6.0;

/// How long the card of a recording stays: long enough to reach Trim.
pub const FILM_HOLD_MS: u128 = 5000;

/// What a move with the button down on the card is, once it has gone `DRAG_AFTER`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gesture {
    /// Mostly to the right, from anywhere on the card: the card follows the pointer and, let go
    /// far or fast enough, slides off the screen and is gone.
    Swipe,
    /// Any other way, from the picture: the picture is dragged out as a file.
    Drag,
    /// Any other way, from the strip: nothing (a click still counts where it is let go).
    Nothing,
}

/// What a move of (dx, dy) design units from where the button went down is; None while it is
/// still a click.
pub fn gesture(dx: f32, dy: f32, on_picture: bool) -> Option<Gesture> {
    if dx.abs() < DRAG_AFTER && dy.abs() < DRAG_AFTER {
        return None;
    }
    Some(if dx > 0.0 && dx >= dy.abs() {
        Gesture::Swipe
    } else if on_picture && DRAGS {
        Gesture::Drag
    } else {
        Gesture::Nothing
    })
}

/// How far to the right a card is let go to be gone, in design units.
pub const SWIPE_GONE: f32 = 70.0;
/// How fast a short swipe to the right must be at the end to be gone, in design units a
/// millisecond (a flick).
pub const FLICK: f32 = 0.45;
/// How long the card takes to slide off the screen, or back, once it is let go.
pub const SETTLE_MS: u128 = 180;

/// Whether a card swiped `dx` design units to the right, moving at `speed` when let go, goes.
pub fn swipe_away(dx: f32, speed: f32) -> bool {
    dx >= SWIPE_GONE || (dx >= 2.0 * DRAG_AFTER && speed >= FLICK)
}

/// How much of the card shows while it is `dx` design units to the right (1 in place, 0 gone).
pub fn swipe_alpha(dx: f32) -> f32 {
    (1.0 - dx.max(0.0) / (W + EDGE + M)).clamp(0.0, 1.0)
}

/// Where a card let go `from` design units to the right is `e` milliseconds later: off the
/// screen when it goes, back in place when not, eased; None once it is there.
pub fn settle_at(from: f32, gone: bool, e: u128) -> Option<f32> {
    if e >= SETTLE_MS {
        return None;
    }
    let to = if gone { W + EDGE + M } else { 0.0 };
    let t = e as f32 / SETTLE_MS as f32;
    let k = 1.0 - (1.0 - t).powi(3);
    Some(from + (to - from) * k)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    /// The picture itself: a click pins it on the screen (a recording: opens it to be trimmed).
    Picture,
    Copy,
    Save,
    Close,
    /// Opens the recording to be trimmed.
    Trim,
    /// Shows the saved file in its folder.
    Folder,
    /// Prints the picture (where the system prints: ui/print.rs).
    Print,
}

/// What the card is of.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Kind {
    /// A screenshot that was copied or saved as a picture: Copy, Save, Close.
    #[default]
    Shot,
    /// A screenshot saved as a PDF: its file in its folder, Close; the picture still pins.
    Pdf,
    /// A recording (the picture is its first frame): Trim, its file in its folder, Close.
    Film,
}

/// How long the card stays once it is fully shown, in milliseconds.
pub fn hold_ms(kind: Kind) -> u128 {
    if kind == Kind::Film {
        FILM_HOLD_MS
    } else {
        HOLD_MS
    }
}

/// What the card shows at this moment.
#[derive(Clone)]
pub struct View {
    /// What was done with the picture: "Copied", "Saved".
    pub label: String,
    pub hover: Option<Item>,
}

/// Every clickable part as (item, [x, y, w, h]) in design units.
#[allow(dead_code)]
pub fn items() -> Vec<(Item, [f32; 4])> {
    items_of(Kind::Shot)
}

/// The same for a card of any kind: its buttons from the right, then the picture.
pub fn items_of(kind: Kind) -> Vec<(Item, [f32; 4])> {
    let (b, y) = (28.0, PIC_H + (BAR_H - 28.0) / 2.0);
    let buttons: &[Item] = match kind {
        Kind::Shot => &[Item::Close, Item::Save, Item::Copy, Item::Print],
        Kind::Pdf => &[Item::Close, Item::Folder, Item::Print],
        Kind::Film => &[Item::Close, Item::Folder, Item::Trim],
    };
    let buttons: Vec<Item> = buttons.iter().copied().filter(|b| *b != Item::Print || crate::ui::print::PRINTS).collect();
    let mut v: Vec<(Item, [f32; 4])> = buttons.iter().enumerate().map(|(i, item)| (*item, [W - 8.0 - (i as f32 + 1.0) * b - i as f32 * 2.0, y, b, b])).collect();
    v.push((Item::Picture, [0.0, 0.0, W, PIC_H]));
    v
}

/// What lies at (x, y), in design units from the card's top left corner.
#[allow(dead_code)]
pub fn item_at(x: f32, y: f32) -> Option<Item> {
    item_at_of(Kind::Shot, x, y)
}

pub fn item_at_of(kind: Kind, x: f32, y: f32) -> Option<Item> {
    items_of(kind).into_iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| i)
}

/// How large a picture of w x h pixels is drawn on the card, in pixels at scale `s`: as large
/// as fits its part of the card, never larger than it is.
pub fn fit(w: u32, h: u32, s: f32) -> (u32, u32) {
    let (room_w, room_h) = ((W - 2.0 * INSET) * s, (PIC_H - 2.0 * INSET) * s);
    let k = (room_w / w.max(1) as f32).min(room_h / h.max(1) as f32).min(1.0);
    (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1))
}

/// For a picture far taller than the card (a page from a scrolling capture): the size of its
/// top part shown across the card's width, in pixels at scale `s`, and the scale it is drawn
/// at. None for any other picture (see `fit`).
fn page_size(w: u32, h: u32, s: f32) -> Option<(u32, u32, f32)> {
    let (room_w, room_h) = ((W - 2.0 * INSET) * s, (PIC_H - 2.0 * INSET) * s);
    if (h as f32 / w.max(1) as f32) <= 1.6 * room_h / room_w {
        return None;
    }
    let k = (room_w / w.max(1) as f32).min(1.0);
    Some((((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round()).min(room_h).max(1.0) as u32, k))
}

/// The size the picture has on the card, in pixels at scale `s`.
#[cfg(test)]
fn shown_size(w: u32, h: u32, s: f32) -> (u32, u32) {
    page_size(w, h, s).map(|(w, h, _)| (w, h)).unwrap_or_else(|| fit(w, h, s))
}

/// The picture made small for the card (see `fit`), once, when the card is shown.
pub fn small(img: &Image, s: f32) -> Option<Pixmap> {
    small_of(img, s, false)
}

/// The same for a freeform area (`clear`): what lies outside its shape stays see-through.
pub fn small_of(img: &Image, s: f32, clear: bool) -> Option<Pixmap> {
    let full = if clear { crate::ui::pin::prepare_clear(img)? } else { crate::ui::pin::prepare(img)? };
    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..PixmapPaint::default() };
    // A page far taller than the card (a scrolling capture) shows its top across the card's
    // width, not the whole of it as a thin strip.
    if let Some((w, h, k)) = page_size(img.w, img.h, s) {
        let mut out = Pixmap::new(w, h)?;
        out.draw_pixmap(0, 0, full.as_ref(), &paint, Transform::from_scale(k, k), None);
        return Some(out);
    }
    let (w, h) = fit(img.w, img.h, s);
    let mut out = Pixmap::new(w, h)?;
    out.draw_pixmap(0, 0, full.as_ref(), &paint, Transform::from_scale(w as f32 / img.w.max(1) as f32, h as f32 / img.h.max(1) as f32), None);
    Some(out)
}

/// Whether a label says that something could not be done ("Could not copy").
pub fn failed(label: &str) -> bool {
    label.starts_with("Could not")
}

/// What the strip says: what was done, or what a click would do.
#[allow(dead_code)]
pub fn says(v: &View) -> &str {
    says_of(v, Kind::Shot)
}

pub fn says_of(v: &View, kind: Kind) -> &str {
    match v.hover {
        // (short enough to stand whole beside four buttons; the drag needs no word: the card
        // comes with the pointer)
        Some(Item::Picture) if kind == Kind::Film => "Click to trim",
        Some(Item::Picture) => "Click to pin",
        Some(Item::Copy) => "Copy",
        Some(Item::Save) => "Save",
        Some(Item::Close) => "Close",
        Some(Item::Trim) => "Trim",
        Some(Item::Folder) => "Show in folder",
        Some(Item::Print) => "Print",
        None => &v.label,
    }
}

/// Draws the card into a premultiplied BGRA buffer of lw x lh pixels (the card and the room
/// for its shadow). `bd` is the blurred screen behind it, `pic` the picture from `small`.
#[allow(dead_code)]
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>, pic: &Pixmap) {
    draw_of(buf, lw, lh, s, v, Kind::Shot, bd, pic)
}

/// The same for a card of any kind.
#[allow(clippy::too_many_arguments)]
pub fn draw_of(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, kind: Kind, bd: Option<&Pixmap>, pic: &Pixmap) {
    buf.fill(0);
    let o = (M * s).round();
    let u = |x: f32| o + x * s;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        glass::panel(&mut pm, bd, o, o, W * s, H * s, 14.0 * s, s * 0.8, 150);
        // The picture, in the middle of its part, on a darker ground with a thin line around.
        let (pw, ph) = (pic.width() as f32, pic.height() as f32);
        let (px, py) = ((u(W / 2.0) - pw / 2.0).round(), (u(PIC_H / 2.0) - ph / 2.0).round());
        fill_rrect(&mut pm, u(INSET) - 2.0, u(INSET) - 2.0, (W - 2.0 * INSET) * s + 4.0, (PIC_H - 2.0 * INSET) * s + 4.0, 8.0 * s, 0x000000, 46);
        pm.draw_pixmap(px as i32, py as i32, pic.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        stroke_rrect(&mut pm, px - 0.5, py - 0.5, pw + 1.0, ph + 1.0, 1.0, 1.0, layer(), la(40));
        if v.hover == Some(Item::Picture) {
            // (under the pointer: a light veil and a pin in the middle say that a click pins it)
            fill_rrect(&mut pm, px, py, pw, ph, 1.0, 0x000000, 70);
            fill_circle(&mut pm, u(W / 2.0), u(PIC_H / 2.0), 17.0 * s, ACCENT, 255);
            draw_icon(&mut pm, if kind == Kind::Film { Icon::Trim } else { Icon::Pin }, u(W / 2.0), u(PIC_H / 2.0), 16.0 * s, 0xffffff);
        }
        // The strip: a tick with what was done, and the buttons.
        fill_rrect(&mut pm, u(0.0) + 1.0, u(PIC_H).round(), W * s - 2.0, 1.0, 0.0, layer(), la(20));
        if v.hover.is_none() {
            // (a tick for what was done; what could not be done has no tick)
            let (icon, rgb) = if failed(&v.label) { (Icon::Warn, warn()) } else { (Icon::Check, pick(0x7fd9a4, 0x1f7a4d, 0x7fd9a4)) };
            draw_icon(&mut pm, icon, u(18.0), u(PIC_H + BAR_H / 2.0), 14.0 * s, rgb);
        }
        for (item, [x, y, w, h]) in items_of(kind) {
            let icon = match item {
                Item::Copy => Icon::Copy,
                Item::Save => Icon::Save,
                Item::Close => Icon::Close,
                Item::Trim => Icon::Trim,
                Item::Folder => Icon::Folder,
                Item::Print => Icon::Print,
                Item::Picture => continue,
            };
            let hot = v.hover == Some(item);
            // (pointed at: the glowing tile of the rest of Skyshot, red on the close button)
            if hot {
                hover_tile(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, item == Item::Close, true, s);
            }
            draw_icon(&mut pm, icon, u(x + w / 2.0), u(y + h / 2.0), 15.0 * s, if hot { lit_ink(item == Item::Close) } else { soft() });
        }
    }
    let words = says_of(v, kind);
    // (cut to the room left of the buttons)
    let room = items_of(kind).iter().filter(|(i, _)| *i != Item::Picture).map(|(_, r)| r[0]).fold(W, f32::min) - if v.hover.is_none() { 30.0 } else { 14.0 } - 6.0;
    let th = text::measure("Ag", Font::Body, s).1 as f32 / s;
    let x = if v.hover.is_none() { 30.0 } else { 14.0 };
    // What went wrong is said in full: if it has no room beside the buttons it stands on a
    // line of its own above them, over the foot of the picture (it ended in "…").
    if v.hover.is_none() && failed(words) && text::measure(words, Font::Body, s).0 as f32 / s > room {
        let band = 26.0;
        if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
            fill_rect(&mut pm, u(INSET), u(PIC_H - INSET - band).round(), (W - 2.0 * INSET) * s, band * s, solid_rgb(), 235);
        }
        let words = &crate::ui::panel::fit_end(words, W - 2.0 * INSET - 16.0, Font::Body, s);
        text::draw(buf, lw, lh, (o + (INSET + 8.0) * s).round() as i32, (o + (PIC_H - INSET - band + (band - th) / 2.0) * s).round() as i32, words, Font::Body, warn(), 255, s);
        return;
    }
    let words = &crate::ui::panel::fit_end(words, room, Font::Body, s);
    text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + (PIC_H + (BAR_H - th) / 2.0) * s).round() as i32, words, Font::Body, if failed(words) { warn() } else { soft() }, 255, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_lie_in_the_strip_and_do_not_overlap() {
        let its = items();
        let buttons: Vec<[f32; 4]> = its.iter().filter(|(i, _)| *i != Item::Picture).map(|(_, r)| *r).collect();
        assert_eq!(buttons.len(), 3 + crate::ui::print::PRINTS as usize);
        for r in &buttons {
            assert!(r[0] >= 0.0 && r[0] + r[2] <= W && r[1] >= PIC_H && r[1] + r[3] <= H, "{r:?}");
            assert!(r[2] >= 24.0 && r[3] >= 24.0);
        }
        for (a, ra) in buttons.iter().enumerate() {
            for rb in buttons.iter().skip(a + 1) {
                assert!(ra[0] + ra[2] <= rb[0] || rb[0] + rb[2] <= ra[0], "{ra:?} {rb:?}");
            }
        }
    }

    #[test]
    fn every_part_is_hit_where_it_is_drawn() {
        for (item, r) in items() {
            assert_eq!(item_at(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(item));
        }
        assert_eq!(item_at(W / 2.0, PIC_H / 2.0), Some(Item::Picture));
        assert_eq!(item_at(10.0, PIC_H + BAR_H / 2.0), None);
        assert_eq!(item_at(-1.0, 10.0), None);
        assert_eq!(item_at(W + 1.0, 10.0), None);
        assert_eq!(item_at(10.0, H + 1.0), None);
    }

    #[test]
    fn a_picture_fits_its_part_and_keeps_its_shape() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            for (w, h) in [(1920u32, 1080u32), (1080, 1920), (3000, 200), (200, 3000), (640, 480), (7680, 4320)] {
                let (fw, fh) = fit(w, h, s);
                assert!(fw as f32 <= (W - 2.0 * INSET) * s + 1.0 && fh as f32 <= (PIC_H - 2.0 * INSET) * s + 1.0, "{w}x{h} at {s}: {fw}x{fh}");
                assert!(fw >= 1 && fh >= 1);
                // (the same shape, to within a pixel of rounding)
                let (a, b) = (w as f32 / h as f32, fw as f32 / fh as f32);
                assert!(fw <= 3 || fh <= 3 || (a / b - 1.0).abs() < 0.12, "{w}x{h}: {fw}x{fh}");
            }
        }
    }

    #[test]
    fn a_small_picture_is_not_made_larger() {
        assert_eq!(fit(40, 30, 1.0), (40, 30));
        assert_eq!(fit(1, 1, 2.0), (1, 1));
        assert_eq!(fit(0, 0, 1.0), (1, 1));
    }

    #[test]
    fn the_strip_says_what_was_done_or_what_a_click_does() {
        let mut v = View { label: "Copied".into(), hover: None };
        assert_eq!(says(&v), "Copied");
        v.hover = Some(Item::Picture);
        assert_eq!(says(&v), "Click to pin");
        v.hover = Some(Item::Save);
        assert_eq!(says(&v), "Save");
        v.hover = Some(Item::Copy);
        assert_eq!(says(&v), "Copy");
        v.hover = Some(Item::Close);
        assert_eq!(says(&v), "Close");
    }

    #[test]
    fn a_card_of_every_kind_has_its_own_buttons_in_the_strip() {
        let names = |k: Kind| items_of(k).into_iter().map(|(i, _)| i).collect::<Vec<_>>();
        let print: Vec<Item> = if crate::ui::print::PRINTS { vec![Item::Print] } else { Vec::new() };
        assert_eq!(names(Kind::Shot), [vec![Item::Close, Item::Save, Item::Copy], print.clone(), vec![Item::Picture]].concat());
        assert_eq!(names(Kind::Pdf), [vec![Item::Close, Item::Folder], print, vec![Item::Picture]].concat());
        assert_eq!(names(Kind::Film), vec![Item::Close, Item::Folder, Item::Trim, Item::Picture]);
        // (the card of a screenshot is as it was)
        assert_eq!(items(), items_of(Kind::Shot));
        for kind in [Kind::Shot, Kind::Pdf, Kind::Film] {
            let its = items_of(kind);
            let buttons: Vec<[f32; 4]> = its.iter().filter(|(i, _)| *i != Item::Picture).map(|(_, r)| *r).collect();
            for (a, ra) in buttons.iter().enumerate() {
                assert!(ra[0] >= 0.0 && ra[0] + ra[2] <= W && ra[1] >= PIC_H && ra[1] + ra[3] <= H, "{ra:?}");
                for rb in buttons.iter().skip(a + 1) {
                    assert!(ra[0] + ra[2] <= rb[0] || rb[0] + rb[2] <= ra[0], "{ra:?} {rb:?}");
                }
            }
            for (item, r) in its {
                assert_eq!(item_at_of(kind, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(item));
            }
        }
        assert_eq!(hold_ms(Kind::Shot), HOLD_MS);
        assert!(hold_ms(Kind::Film) > HOLD_MS);
    }

    #[test]
    fn a_card_swiped_to_the_right_goes_and_the_picture_still_drags_any_other_way() {
        // (a small move is still a click)
        assert_eq!(gesture(3.0, 2.0, true), None);
        // to the right, from the picture or the strip: a swipe
        assert_eq!(gesture(20.0, 5.0, true), Some(Gesture::Swipe));
        assert_eq!(gesture(20.0, -12.0, false), Some(Gesture::Swipe));
        // any other way from the picture: the file is dragged out, as before
        let other = if DRAGS { Gesture::Drag } else { Gesture::Nothing };
        assert_eq!(gesture(-20.0, 0.0, true), Some(other));
        assert_eq!(gesture(5.0, -20.0, true), Some(other));
        assert_eq!(gesture(-20.0, 3.0, false), Some(Gesture::Nothing));
        // let go far enough, or short but fast: gone; short and slow: back
        assert!(swipe_away(SWIPE_GONE, 0.0));
        assert!(swipe_away(20.0, 1.0));
        assert!(!swipe_away(20.0, 0.1));
        assert!(!swipe_away(8.0, 2.0));
        // it fades as it goes, and is see-through once off the screen
        assert_eq!(swipe_alpha(0.0), 1.0);
        assert_eq!(swipe_alpha(-10.0), 1.0);
        assert!(swipe_alpha(60.0) < 1.0 && swipe_alpha(60.0) > 0.5);
        assert_eq!(swipe_alpha(W + EDGE + M), 0.0);
        // let go, it slides off the screen or back into place, and is then done
        assert_eq!(settle_at(40.0, true, 0), Some(40.0));
        let mid = settle_at(40.0, true, SETTLE_MS / 2).unwrap();
        assert!(mid > 40.0 && mid < W + EDGE + M);
        let back = settle_at(40.0, false, SETTLE_MS / 2).unwrap();
        assert!(back < 40.0 && back > 0.0);
        assert_eq!(settle_at(40.0, false, SETTLE_MS), None);
        // (and it stays a short while: a few seconds, a recording's a little longer)
        assert!(HOLD_MS <= 3000 && FILM_HOLD_MS <= 5000);
    }

    #[test]
    fn a_recordings_card_says_trim_and_a_long_label_is_cut_before_the_buttons() {
        let mut v = View { label: "Recording saved".into(), hover: Some(Item::Picture) };
        assert_eq!(says_of(&v, Kind::Film), "Click to trim");
        assert!(says_of(&v, Kind::Pdf).starts_with("Click to pin"));
        v.hover = Some(Item::Trim);
        assert_eq!(says_of(&v, Kind::Film), "Trim");
        v.hover = Some(Item::Folder);
        assert_eq!(says_of(&v, Kind::Film), "Show in folder");
        // (drawn for every kind and every part under the pointer)
        let img = Image { w: 300, h: 200, px: [40u8, 90, 200, 255].repeat(300 * 200) };
        let s = 1.0;
        let pic = small(&img, s).unwrap();
        let (lw, lh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let mut buf = vec![0u8; (lw * lh * 4) as usize];
        for kind in [Kind::Shot, Kind::Pdf, Kind::Film] {
            for hover in [None, Some(Item::Picture), Some(Item::Trim), Some(Item::Folder), Some(Item::Close)] {
                let v = View { label: "The trimmed recording could not be saved at all".into(), hover };
                draw_of(&mut buf, lw, lh, s, &v, kind, None, &pic);
                let at = |x: f32, y: f32| ((((M + y) * s) as i32 * lw + ((M + x) * s) as i32) * 4 + 3) as usize;
                assert!(buf[at(W / 2.0, PIC_H / 2.0)] > 200);
                assert_eq!(buf[3], 0);
            }
        }
    }

    /// Every hint of the card stands whole beside its buttons, and what went wrong is written
    /// in full on a line of its own over the foot of the picture (both ended in "…").
    #[test]
    fn nothing_on_the_card_is_cut_off() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let wide = |t: &str| text::measure(t, Font::Body, s).0 as f32 / s;
            for kind in [Kind::Shot, Kind::Pdf, Kind::Film] {
                let room = items_of(kind).iter().filter(|(i, _)| *i != Item::Picture).map(|(_, r)| r[0]).fold(W, f32::min) - 14.0 - 6.0;
                for (item, _) in items_of(kind) {
                    let v = View { label: String::new(), hover: Some(item) };
                    assert!(wide(says_of(&v, kind)) <= room, "{:?} {:?} at {s}: {}", kind, item, says_of(&v, kind));
                }
            }
            // the failures: whole in the band above the buttons
            for label in ["Could not copy", "Could not save"] {
                assert!(wide(label) <= W - 2.0 * INSET - 16.0, "{label} at {s}");
            }
        }
        // the band is drawn: the foot of the picture is covered there for a failure only
        let img = Image { w: 300, h: 200, px: [40u8, 90, 200, 255].repeat(300 * 200) };
        let pic = small(&img, 1.0).unwrap();
        let (lw, lh) = ((W + 2.0 * M).round() as i32, (H + 2.0 * M).round() as i32);
        let at = |x: f32, y: f32| (((M + y) as i32 * lw + (M + x) as i32) * 4) as usize;
        let mut done = vec![0u8; (lw * lh * 4) as usize];
        draw_of(&mut done, lw, lh, 1.0, &View { label: "Saved".into(), hover: None }, Kind::Shot, None, &pic);
        let mut failed_ = vec![0u8; (lw * lh * 4) as usize];
        draw_of(&mut failed_, lw, lh, 1.0, &View { label: "Could not save".into(), hover: None }, Kind::Shot, None, &pic);
        let spot = at(W - INSET - 6.0, PIC_H - INSET - 6.0);
        assert_ne!(done[spot..spot + 3], failed_[spot..spot + 3], "the band lies over the picture's foot");
        let above = at(W / 2.0, PIC_H / 2.0);
        assert_eq!(done[above..above + 3], failed_[above..above + 3], "and nowhere else");
    }

    #[test]
    fn a_failure_is_told_from_what_was_done() {
        assert!(failed("Could not copy"));
        assert!(failed("Could not save"));
        assert!(!failed("Copied"));
        assert!(!failed("Saved"));
    }

    #[test]
    fn the_picture_itself_is_on_the_card() {
        // (a picture of one loud colour: that colour is in the middle of the card)
        let img = Image { w: 300, h: 200, px: [10u8, 220, 30, 255].repeat(300 * 200) };
        let s = 1.0;
        let pic = small(&img, s).unwrap();
        let (lw, lh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let mut buf = vec![0u8; (lw * lh * 4) as usize];
        draw(&mut buf, lw, lh, s, &View { label: "Copied".into(), hover: None }, None, &pic);
        let i = ((((M + PIC_H / 2.0) * s) as i32 * lw + ((M + W / 2.0) * s) as i32) * 4) as usize;
        assert!(buf[i] < 40 && buf[i + 1] > 180 && buf[i + 2] < 60, "{:?}", &buf[i..i + 4]);
    }

    #[test]
    fn a_tall_page_shows_its_top_across_the_card() {
        // (a scrolling capture of 1200 x 6000: as wide as the card's picture allows, and as
        // tall as its part of the card, not a thin strip of the whole page)
        let s = 1.0;
        let (w, h) = shown_size(1200, 6000, s);
        assert_eq!(w as f32, ((W - 2.0 * INSET) * s).round());
        assert_eq!(h as f32, ((PIC_H - 2.0 * INSET) * s).floor());
        // (an ordinary picture is drawn whole, as before)
        assert_eq!(shown_size(300, 200, s), fit(300, 200, s));
    }

    #[test]
    fn the_card_is_drawn_whole_for_any_picture() {
        for (w, h) in [(300u32, 200u32), (20, 600), (900, 10), (1, 1)] {
            let img = Image { w, h, px: [40u8, 90, 200, 0].repeat((w * h) as usize) };
            for s in [1.0f32, 1.5] {
                let pic = small(&img, s).expect("a small picture");
                assert_eq!((pic.width(), pic.height()), shown_size(w, h, s));
                let (lw, lh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
                let mut buf = vec![0u8; (lw * lh * 4) as usize];
                for hover in [None, Some(Item::Picture), Some(Item::Copy), Some(Item::Save), Some(Item::Close)] {
                    draw(&mut buf, lw, lh, s, &View { label: "Copied".into(), hover }, None, &pic);
                    // (something is there, in the middle of the picture's part and in the strip)
                    let at = |x: f32, y: f32| ((((M + y) * s) as i32 * lw + ((M + x) * s) as i32) * 4 + 3) as usize;
                    assert!(buf[at(W / 2.0, PIC_H / 2.0)] > 200);
                    assert!(buf[at(W / 2.0, PIC_H + BAR_H / 2.0)] > 100);
                    // (and the far corner of the room for the shadow is clear)
                    assert_eq!(buf[3], 0);
                }
            }
        }
    }
}
