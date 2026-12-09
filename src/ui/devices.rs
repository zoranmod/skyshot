//! The Devices window as a picture: the computers of the group, "Add device" with its code,
//! "Join a group" with six boxes to type the code in. The same on every system, in the look of
//! the installer's window; the window itself is each system's own (src/win/devices.rs).
//! What it shows comes from src/sync.

use crate::draw::*;
use crate::glass;
use crate::sync::View as Sync;
use crate::text::{self, Font};
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, Transform};

// Design units (multiplied by the display scaling).
pub const W: f32 = 420.0;
pub const H: f32 = 364.0;
/// Room around the window for its shadow.
pub const M: f32 = 24.0;
/// The part at the top by which the window is moved.
pub const HEAD: f32 = 84.0;
const P: f32 = 20.0;
const CARD_Y: f32 = 92.0;
const CARD_H: f32 = 200.0;
const FOOT_H: f32 = 56.0;
const ROW_H: f32 = 36.0;
/// How many computers the card has room for (under them, the switch).
const ROWS: usize = 3;
/// The two switches under the list: copied text, copied screenshots.
const SWITCH_Y: f32 = CARD_Y + CARD_H - 88.0;
const SWITCH_H: f32 = 44.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    /// The computers of the group (or, outside one, what a group is).
    Main,
    /// "Add device": the code to type on the other computer.
    Code,
    /// "Join a group": typing the code.
    Join,
    /// Joining is under way.
    Joining,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    /// The coloured button: Add device, Done, Join.
    Primary,
    /// The other one: Join a group, Leave group, Back.
    Secondary,
    /// The × at the top right.
    Close,
    /// The "Share copied text" switch.
    ShareClip,
    /// The "Share copied screenshots" switch.
    SharePictures,
    /// A computer of the list (0: this one): a click gives it another name.
    Name(usize),
}

/// What the window shows at this moment.
#[derive(Clone)]
pub struct View {
    pub page: Page,
    pub hover: Option<Item>,
    /// What sharing says (computers, the code, the last note).
    pub sync: Sync,
    /// The digits typed so far on the Join page.
    pub typed: String,
    /// "Share copied text" is on.
    pub share_clip: bool,
    /// "Share copied screenshots" is on.
    pub share_pictures: bool,
    /// Why copied text cannot go from this computer yet (on a Mac: macOS has not allowed
    /// reading what is copied); shown under the switch in place of its description.
    pub clip_note: Option<String>,
    /// Why joining did not work, on the Join page.
    pub error: String,
    /// Where the moving part of the progress bar is, 0..1.
    pub phase: f32,
    /// A computer being renamed: which one (None: this computer; else its id) and the name
    /// typed so far.
    pub editing: Option<(Option<String>, String)>,
}

/// The computers of the list as shown: (id, None for this computer; name; connected), and
/// how many rows of them fit.
fn rows(v: &View) -> (Vec<(Option<String>, String, bool)>, usize) {
    let mut rows: Vec<(Option<String>, String, bool)> = vec![(None, v.sync.name.clone(), true)];
    rows.extend(v.sync.peers.iter().map(|p| (Some(p.id.clone()), p.name.clone(), p.connected)));
    let shown = if rows.len() > ROWS { ROWS - 1 } else { rows.len() };
    (rows, shown)
}

/// The computer of row `n` (for `View::editing`): None for this one, or its id, with its name.
pub fn row_of(v: &View, n: usize) -> Option<(Option<String>, String)> {
    let (rows, shown) = rows(v);
    rows.into_iter().take(shown).nth(n).map(|(id, name, _)| (id, name))
}

fn primary_label(v: &View) -> &'static str {
    match v.page {
        Page::Main => "Add device",
        Page::Code => "Done",
        Page::Join | Page::Joining => "Join",
    }
}

fn secondary_label(v: &View) -> &'static str {
    match v.page {
        Page::Main if v.sync.in_group => "Leave group",
        Page::Main => "Join a group",
        _ => "Back",
    }
}

/// The end of what is being typed that fits in `max` design units (the caret stays in view).
fn tail_fit(t: &str, max: f32, s: f32) -> String {
    let chars: Vec<char> = t.chars().collect();
    (0..=chars.len()).map(|k| chars[k..].iter().collect::<String>()).find(|x| text::measure(x, Font::Body, s).0 as f32 / s <= max).unwrap_or_default()
}

/// Every clickable part as (item, [x, y, w, h]) in design units.
pub fn items(v: &View) -> Vec<(Item, [f32; 4])> {
    let fy = H - FOOT_H + 12.0;
    let close = (Item::Close, [W - P - 26.0, P - 4.0, 28.0, 28.0]);
    let primary = (Item::Primary, [W - P - 104.0, fy, 104.0, 32.0]);
    let secondary = (Item::Secondary, [W - P - 104.0 - 8.0 - 104.0, fy, 104.0, 32.0]);
    match v.page {
        Page::Joining => vec![close],
        Page::Code => vec![close, primary],
        Page::Main if v.sync.in_group => {
            let mut it = vec![close, primary, secondary, (Item::ShareClip, [P, SWITCH_Y, W - 2.0 * P, SWITCH_H]), (Item::SharePictures, [P, SWITCH_Y + SWITCH_H, W - 2.0 * P, SWITCH_H])];
            for n in 0..rows(v).1 {
                it.push((Item::Name(n), [P, CARD_Y + 4.0 + n as f32 * ROW_H, W - 2.0 * P, ROW_H]));
            }
            it
        }
        _ => vec![close, primary, secondary],
    }
}

/// Draws the window into a premultiplied BGRA buffer of lw x lh pixels (the window and the
/// room for its shadow). `bd` is the blurred screen behind it.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>) {
    buf.fill(0);
    // Text is laid on afterwards: (text, x, y, font, colour), in design units.
    let mut labels: Vec<(String, f32, f32, Font, u32)> = Vec::new();
    // Text larger than the interface's fonts: (text, x, y, pixel size at 100 %, colour).
    let mut big: Vec<(String, f32, f32, f32, u32)> = Vec::new();
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
    let mid = W / 2.0;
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

        // Header: the feather, the title, a line about what it is.
        draw_logo(&mut pm, u(P + 4.0), u(P + 2.0), 46.0 * s);
        big.push(("Devices".into(), P + 64.0, P + 2.0, 22.0, ink()));
        labels.push(("Share between your computers on this network".into(), P + 64.0, P + 32.0, Font::Small, muted()));

        // The card in the middle.
        let top = u(CARD_Y).round();
        let height = u(CARD_Y + CARD_H).round() - top;
        fill_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, layer(), la(13));
        stroke_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
        let line = |pm: &mut PixmapMut, y: f32| fill_rect(pm, u(P + 12.0), u(y).round(), (W - 2.0 * P - 24.0) * s, 1.0, layer(), la(16));
        match v.page {
            Page::Main if v.sync.in_group => {
                // This computer first, then the others: a dot says whether each is connected.
                // (more than fit: the last row says how many more there are) A click on a row
                // renames that computer: the row becomes a field until Enter or Esc.
                let (rows, shown) = rows(v);
                let more = rows.len() - shown;
                for (n, (id, name, on)) in rows.iter().take(shown).enumerate() {
                    let me = id.is_none();
                    let y = CARD_Y + 4.0 + n as f32 * ROW_H;
                    if n > 0 {
                        line(&mut pm, y);
                    }
                    draw_icon(&mut pm, Icon::Monitor, u(P + 24.0), u(y + ROW_H / 2.0), 16.0 * s, muted());
                    if let Some((_, typed)) = v.editing.as_ref().filter(|(e, _)| e == id) {
                        let (fx, fw) = (P + 36.0, W - 2.0 * P - 48.0);
                        fill_rrect(&mut pm, u(fx), u(y + 4.0), fw * s, (ROW_H - 8.0) * s, 6.0 * s, layer(), la(22));
                        stroke_rrect(&mut pm, u(fx), u(y + 4.0), fw * s, (ROW_H - 8.0) * s, 6.0 * s, 1.5 * s, ACCENT, 255);
                        // (the key is called Return on a Mac's keyboard)
                        let hint = match (me, cfg!(target_os = "macos")) {
                            (true, false) => "Enter saves · the others see it",
                            (false, false) => "Enter saves · Esc cancels",
                            (true, true) => "Return saves · the others see it",
                            (false, true) => "Return saves · Esc cancels",
                        };
                        let hw = tw(hint, Font::Small);
                        let room = fw - 16.0 - hw - 12.0;
                        let shown_text = tail_fit(typed, room, s);
                        labels.push((shown_text.clone(), fx + 8.0, y + (ROW_H - th(Font::Body)) / 2.0, Font::Body, ink()));
                        let cx = fx + 8.0 + tw(&shown_text, Font::Body) + 1.0;
                        fill_rect(&mut pm, u(cx), u(y + 10.0), (1.5 * s).max(1.0), (ROW_H - 20.0) * s, ACCENT, 255);
                        labels.push((hint.into(), fx + fw - 8.0 - hw, y + (ROW_H - th(Font::Small)) / 2.0, Font::Small, faint()));
                        continue;
                    }
                    if v.hover == Some(Item::Name(n)) {
                        fill_rrect(&mut pm, u(P + 4.0), u(y + 3.0), (W - 2.0 * P - 8.0) * s, (ROW_H - 6.0) * s, 7.0 * s, layer(), la(14));
                        draw_icon(&mut pm, Icon::Pen, u(P + 44.0 + tw(name, Font::Body) + 14.0), u(y + ROW_H / 2.0), 13.0 * s, muted());
                    }
                    labels.push((name.clone(), P + 44.0, y + (ROW_H - th(Font::Body)) / 2.0, Font::Body, soft()));
                    let state = if me { "This computer" } else if *on { "Connected" } else { "Not connected" };
                    let sw = tw(state, Font::Small);
                    labels.push((state.into(), W - P - 14.0 - sw, y + (ROW_H - th(Font::Small)) / 2.0, Font::Small, muted()));
                    let dot = if me || *on { 0x34c759 } else { 0x8e8e93 };
                    fill_circle(&mut pm, u(W - P - 24.0 - sw), u(y + ROW_H / 2.0), 3.5 * s, dot, 255);
                }
                if rows.len() == 1 {
                    let t = "No other computer yet: Add device, then type its code there";
                    labels.push((t.into(), mid - tw(t, Font::Small) / 2.0, CARD_Y + 4.0 + ROW_H + 22.0, Font::Small, muted()));
                } else if more > 0 {
                    let t = format!("and {more} more");
                    let y = CARD_Y + 4.0 + shown as f32 * ROW_H;
                    line(&mut pm, y);
                    labels.push((t.clone(), P + 44.0, y + (ROW_H - th(Font::Small)) / 2.0, Font::Small, muted()));
                }
                // What is shared: two switches under the list.
                let text_line = match (&v.clip_note, v.share_clip) {
                    (Some(n), true) => (n.clone(), RED),
                    _ => ("What you copy here can be pasted on the others".to_string(), muted()),
                };
                let rows = [
                    (Item::ShareClip, "Share copied text", text_line, v.share_clip),
                    (Item::SharePictures, "Share copied screenshots", ("Screenshots you copy go to the others too".to_string(), muted()), v.share_pictures),
                ];
                for (k, (item, title, (sub, sub_rgb), on)) in rows.into_iter().enumerate() {
                    let y = SWITCH_Y + k as f32 * SWITCH_H;
                    line(&mut pm, y);
                    if v.hover == Some(item) {
                        fill_rrect(&mut pm, u(P + 4.0), u(y + 4.0), (W - 2.0 * P - 8.0) * s, (SWITCH_H - 8.0) * s, 7.0 * s, layer(), la(14));
                    }
                    labels.push((title.into(), P + 12.0, y + 5.0, Font::Body, soft()));
                    labels.push((sub, P + 12.0, y + 24.0, Font::Small, sub_rgb));
                    let (sw, sh) = (36.0, 20.0);
                    let (sx, sy) = (W - P - 12.0 - sw, y + (SWITCH_H - sh) / 2.0);
                    if on {
                        fill_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, ACCENT, 255);
                        fill_circle(&mut pm, u(sx + sw - 10.0), u(sy + 10.0), 6.5 * s, 0xffffff, 255);
                    } else {
                        fill_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, layer(), la(30));
                        stroke_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, 1.0, layer(), la(36));
                        fill_circle(&mut pm, u(sx + 10.0), u(sy + 10.0), 6.0 * s, muted(), 255);
                    }
                }
            }
            Page::Main => {
                // Outside a group: what it is, and the two ways in.
                draw_icon(&mut pm, Icon::Monitor, u(P + 26.0), u(CARD_Y + 30.0), 18.0 * s, muted());
                labels.push(("Make a group on one computer".into(), P + 52.0, CARD_Y + 13.0, Font::Body, soft()));
                labels.push(("Add device shows a six-digit code".into(), P + 52.0, CARD_Y + 32.0, Font::Small, muted()));
                line(&mut pm, CARD_Y + 58.0);
                draw_icon(&mut pm, Icon::Check, u(P + 26.0), u(CARD_Y + 84.0), 18.0 * s, muted());
                labels.push(("Type it on the other one".into(), P + 52.0, CARD_Y + 67.0, Font::Body, soft()));
                labels.push(("Join a group, then the code: they connect".into(), P + 52.0, CARD_Y + 86.0, Font::Small, muted()));
                line(&mut pm, CARD_Y + 112.0);
                draw_icon(&mut pm, Icon::Info, u(P + 26.0), u(CARD_Y + 139.0), 18.0 * s, muted());
                labels.push(("Encrypted, on your local network only".into(), P + 52.0, CARD_Y + 122.0, Font::Body, soft()));
                labels.push(("No account, nothing goes to the internet".into(), P + 52.0, CARD_Y + 141.0, Font::Small, muted()));
            }
            Page::Code => {
                let (code, left) = v.sync.code.clone().unwrap_or_default();
                let shown = if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code };
                let (cw, _) = text::measure_px(&shown, 44.0 * s);
                big.push((shown, mid - cw as f32 / s / 2.0, CARD_Y + 24.0, 44.0, ink()));
                let t = "On the other computer: Devices, Join a group, this code";
                labels.push((t.into(), mid - tw(t, Font::Small) / 2.0, CARD_Y + 92.0, Font::Small, muted()));
                let t = format!("Good for {}:{:02}, and for one try", left / 60, left % 60);
                labels.push((t.clone(), mid - tw(&t, Font::Small) / 2.0, CARD_Y + 114.0, Font::Small, faint()));
            }
            Page::Join | Page::Joining => {
                // Six boxes, the digits typed so far in them.
                let (bw, gap) = (40.0, 8.0);
                let x0 = mid - (6.0 * bw + 5.0 * gap + 12.0) / 2.0;
                for n in 0..6 {
                    let x = x0 + n as f32 * (bw + gap) + if n >= 3 { 12.0 } else { 0.0 };
                    let cur = v.page == Page::Join && n == v.typed.len();
                    fill_rrect(&mut pm, u(x), u(CARD_Y + 26.0), bw * s, 50.0 * s, 8.0 * s, layer(), la(20));
                    stroke_rrect(&mut pm, u(x), u(CARD_Y + 26.0), bw * s, 50.0 * s, 8.0 * s, if cur { 2.0 * s } else { 1.0 }, if cur { ACCENT } else { layer() }, if cur { 255 } else { la(30) });
                    if let Some(c) = v.typed.chars().nth(n) {
                        let d = c.to_string();
                        let (dw, _) = text::measure_px(&d, 28.0 * s);
                        big.push((d, x + bw / 2.0 - dw as f32 / s / 2.0, CARD_Y + 34.0, 28.0, ink()));
                    }
                }
                if v.page == Page::Joining {
                    let (bx, bw, by) = (P + 60.0, W - 2.0 * P - 120.0, CARD_Y + 112.0);
                    fill_rrect(&mut pm, u(bx), u(by), bw * s, 4.0 * s, 2.0 * s, layer(), la(30));
                    let part = bw * 0.3;
                    let at = bx + (bw - part) * (0.5 - 0.5 * (v.phase * std::f32::consts::TAU).cos());
                    fill_rrect(&mut pm, u(at), u(by), part * s, 4.0 * s, 2.0 * s, ACCENT, 255);
                    let t = "Looking for the other computer…";
                    labels.push((t.into(), mid - tw(t, Font::Small) / 2.0, CARD_Y + 126.0, Font::Small, muted()));
                } else if !v.error.is_empty() {
                    labels.push((v.error.clone(), mid - tw(&v.error, Font::Small) / 2.0, CARD_Y + 100.0, Font::Small, RED));
                } else {
                    let t = "Type the code that Add device shows on the other computer";
                    labels.push((t.into(), mid - tw(t, Font::Small) / 2.0, CARD_Y + 100.0, Font::Small, muted()));
                }
            }
        }

        // The footer: the last note, and the buttons.
        if v.page == Page::Main && !v.sync.note.is_empty() {
            // (up to the buttons; a longer note ends in "…")
            let room = W - P - 104.0 - 8.0 - 104.0 - 12.0 - (P + 4.0);
            let n = crate::ui::panel::fit_end(&v.sync.note, room, Font::Small, s);
            labels.push((n, P + 4.0, y_foot + (FOOT_H - th(Font::Small)) / 2.0, Font::Small, faint()));
        }
        for (item, [x, y, w, h]) in items(v) {
            let hot = v.hover == Some(item);
            match item {
                Item::Primary => {
                    let t = primary_label(v);
                    let off = v.page == Page::Join && v.typed.len() != 6;
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, ACCENT, if off { 110 } else { 255 });
                    if hot && !off {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 0xffffff, 36);
                    }
                    labels.push((t.into(), x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, 0xffffff));
                }
                Item::Secondary => {
                    let t = secondary_label(v);
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(if hot { 36 } else { 18 }));
                    stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(20));
                    labels.push((t.into(), x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                }
                Item::ShareClip | Item::SharePictures | Item::Name(_) => {}
                Item::Close => {
                    if hot {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(26));
                    }
                    draw_icon(&mut pm, Icon::Close, u(x + w / 2.0), u(y + h / 2.0), 14.0 * s, muted());
                }
            }
        }
    }
    let o = M * s;
    for (t, x, y, font, rgb) in labels {
        text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, font, rgb, 255, s);
    }
    for (t, x, y, px, rgb) in big {
        text::draw_px(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, px * s, rgb);
    }
}

/// What the panel's Devices row says under its title.
pub fn summary(v: &Sync) -> String {
    if !v.in_group {
        return "Not set up".into();
    }
    if !v.running {
        return "Sharing is off".into();
    }
    let on = v.peers.iter().filter(|p| p.connected).count();
    match v.peers.len() {
        0 => "No other computer yet".into(),
        n => format!("{on} of {n} connected"),
    }
}
