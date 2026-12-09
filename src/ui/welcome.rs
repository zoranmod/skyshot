//! The first-run welcome as a picture: a few steps, each with a small moving illustration, a
//! title, a line or two and its controls; a footer with the step dots, Back, Skip and Next
//! (docs/DESIGN.md, "The first-run welcome"). The same on every system; the window, the mouse,
//! the keys, "Try it now" and the Mac's permission checks are each system's own
//! (src/win/welcome.rs). What a click on a switch, a theme or the folder does is what the
//! panel's rows do: those parts are the panel's own items (`Item::P`).

// (the permission states are the Mac's; a system without the window yet uses none of this)
#![allow(dead_code)]

use crate::draw::*;
use crate::glass;
use crate::text::{self, Font};
use crate::ui::anim::{ease_out, mix, spring};
use crate::ui::panel::{self, fit, Item as PItem, ACTS, THEMES, TOGGLES, UPDATES};
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

// Design units (multiplied by the display scaling).
pub const W: f32 = 560.0;
pub const H: f32 = 420.0;
/// Room around the window for its shadow.
pub const M: f32 = 24.0;
/// The part at the top by which the window is moved (the × excepted).
pub const HEAD: f32 = 28.0;
const P: f32 = 24.0;
const ROW: f32 = 42.0;
/// The footer's buttons.
const FOOT_Y: f32 = H - 54.0;
const BTN_H: f32 = 32.0;

/// Whether this system has the welcome window (src/win/welcome.rs, src/mac/welcome.rs).
pub const HERE: bool = true;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Hello,
    Yours,
    /// The Mac's permissions.
    Access,
    Extras,
    Ready,
}

/// The steps in their order. The permissions step only where the system has permissions to
/// give.
pub fn pages() -> &'static [Page] {
    if cfg!(target_os = "macos") {
        &[Page::Hello, Page::Yours, Page::Access, Page::Extras, Page::Ready]
    } else {
        &[Page::Hello, Page::Yours, Page::Extras, Page::Ready]
    }
}

/// The permission rows (Mac): name, what it is for, whether Skyshot works without it.
pub const ACCESS: [(&str, &str, bool); 3] = [
    ("Screen Recording", "Needed: without it nothing can be captured", true),
    ("Accessibility", "For scrolling capture", false),
    ("Paste from Other Apps", "For sharing what you copy with your computers", false),
];

/// How a permission stands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Access {
    Needs,
    Granted,
    /// Granted, but it counts only after Skyshot starts again.
    NeedsRestart,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    /// The × at the top right: closes the welcome, as skipping everything would.
    Close,
    Back,
    /// Goes on without this step (only on steps that may be skipped).
    Skip,
    /// Next, or Done on the last step.
    Next,
    /// "Try it now": the welcome steps aside and the capture opens.
    Try,
    /// A row the panel has: Start with the system, a theme, the screenshots folder, Check for
    /// updates.
    P(PItem),
    /// The "Guide lines" switch.
    Guides,
    /// "Set up now" (true) / "Not now" (false) for more than one computer.
    Devices(bool),
    /// "Open System Settings" on a permission's row (Mac).
    OpenAccess(usize),
    /// "Restart" on a permission's row (Mac).
    Restart(usize),
}

/// What the window shows at this moment.
#[derive(Clone)]
pub struct View {
    /// Which of `pages()`.
    pub page: usize,
    pub hover: Option<Item>,
    /// How far the hover highlight has faded in, 0 to 1.
    pub hover_a: f32,
    /// Where each switch's knob is, 0 (off) to 1 (on): start with the system, check for
    /// updates, guide lines.
    pub knobs: [f32; 3],
    /// How far the step's content is still shifted to the side (design units, signed): it
    /// slides in from the side it travels from.
    pub slide: f32,
    /// Where the lit step dot is, as a step number that may lie between two steps.
    pub dot: f32,
    /// Seconds since this step came up: its illustration moves by it. (With less motion asked
    /// for, the window gives a large number: everything stands as at its end.)
    pub time: f32,
    /// "Set up now" was chosen for more than one computer.
    pub devices: bool,
    /// The permissions (Mac), and how far each one's check mark has popped, 0 to 1.
    pub access: [Access; 3],
    pub pop: [f32; 3],
    /// Next was pressed on the permissions step without Screen Recording: the line that says
    /// so shows.
    pub warn: bool,
}

impl View {
    pub fn new() -> View {
        View { page: 0, hover: None, hover_a: 1.0, knobs: knob_targets(), slide: 0.0, dot: 0.0, time: 0.0, devices: false, access: [Access::Needs; 3], pop: [0.0; 3], warn: false }
    }

    pub fn current(&self) -> Page {
        pages()[self.page.min(pages().len() - 1)]
    }

    pub fn last(&self) -> bool {
        self.page + 1 >= pages().len()
    }

    /// True while this step's illustration still moves (the window then asks for frames).
    pub fn moving(&self) -> bool {
        match self.current() {
            Page::Hello => self.time < 1.6,
            Page::Extras | Page::Ready => true,
            _ => false,
        }
    }
}

/// How the three switches stand now: start with the system, check for updates, guide lines.
pub fn switches() -> [bool; 3] {
    let t = panel::toggles();
    [t[5], t[UPDATES], crate::config::get().guides]
}

pub fn knob_targets() -> [f32; 3] {
    switches().map(|on| if on { 1.0 } else { 0.0 })
}

fn skippable(p: Page) -> bool {
    matches!(p, Page::Yours | Page::Access | Page::Extras)
}

const NEXT_W: f32 = 92.0;
const SMALL_W: f32 = 68.0;

/// Every clickable part as (item, [x, y, w, h]) in design units.
pub fn items(v: &View, s: f32) -> Vec<(Item, [f32; 4])> {
    let chip = |label: &str| text::measure(label, Font::Small, s).0 as f32 / s + 16.0;
    let page = v.current();
    let mut out = vec![(Item::Close, [W - 16.0 - 28.0, 12.0, 28.0, 28.0])];
    let mut x = W - P - NEXT_W;
    out.push((Item::Next, [x, FOOT_Y, NEXT_W, BTN_H]));
    if skippable(page) {
        x -= 8.0 + SMALL_W;
        out.push((Item::Skip, [x, FOOT_Y, SMALL_W, BTN_H]));
    }
    if v.page > 0 {
        x -= 8.0 + SMALL_W;
        out.push((Item::Back, [x, FOOT_Y, SMALL_W, BTN_H]));
    }
    let cw = W - 2.0 * P;
    match page {
        Page::Hello => {
            let w = chip("Try it now") + 36.0;
            out.push((Item::Try, [(W - w) / 2.0, 300.0, w, 34.0]));
        }
        Page::Yours => {
            out.push((Item::P(PItem::Toggle(5)), [P, 92.0, cw, ROW]));
            let tw = (cw - 2.0 * 12.0) / 3.0;
            for i in 0..THEMES.len() {
                out.push((Item::P(PItem::Theme(i)), [P + i as f32 * (tw + 12.0), 148.0, tw, 104.0]));
            }
            out.push((Item::P(PItem::Change(0)), [P + cw - 12.0 - 72.0, 266.0 + 12.0, 72.0, 26.0]));
        }
        Page::Access => {
            for (i, a) in v.access.iter().enumerate() {
                let y = 92.0 + i as f32 * 62.0;
                match a {
                    Access::Needs => {
                        let w = chip("Open System Settings") + 8.0;
                        out.push((Item::OpenAccess(i), [P + cw - 12.0 - w, y + 17.0, w, 28.0]));
                    }
                    Access::NeedsRestart => {
                        let w = chip("Restart") + 12.0;
                        out.push((Item::Restart(i), [P + cw - 12.0 - w, y + 17.0, w, 28.0]));
                    }
                    Access::Granted => {}
                }
            }
        }
        Page::Extras => {
            let (a, b) = (chip("Set up now") + 8.0, chip("Not now") + 8.0);
            out.push((Item::Devices(true), [P + cw - 12.0 - b - a, 92.0 + 12.0, a, 26.0]));
            out.push((Item::Devices(false), [P + cw - 12.0 - b, 92.0 + 12.0, b, 26.0]));
            if crate::ui::store_copy() {
                out.push((Item::Guides, [P, 142.0, cw, ROW]));
            } else {
                out.push((Item::P(PItem::Toggle(UPDATES)), [P, 142.0, cw, 48.0]));
                out.push((Item::Guides, [P, 190.0, cw, ROW]));
            }
        }
        Page::Ready => {}
    }
    out
}

/// The logo, wiped in from its lower left to its upper right as `t` goes from 0 to 1.
fn logo_in(pm: &mut PixmapMut, x: f32, y: f32, size: f32, t: f32) {
    if t >= 1.0 {
        draw_logo(pm, x, y, size);
        return;
    }
    let n = size.ceil().max(1.0) as u32;
    let Some(mut tmp) = Pixmap::new(n, n) else { return };
    draw_logo(&mut tmp.as_mut(), 0.0, 0.0, size);
    let reach = t * 1.35;
    for (i, px) in tmp.data_mut().chunks_exact_mut(4).enumerate() {
        let (cx, cy) = ((i as u32 % n) as f32, (i as u32 / n) as f32);
        let along = (cx + (n as f32 - cy)) / (2.0 * n as f32);
        let k = ((reach - along) / 0.35).clamp(0.0, 1.0);
        if k < 1.0 {
            for c in px.iter_mut() {
                *c = (*c as f32 * k) as u8;
            }
        }
    }
    pm.draw_pixmap(x.round() as i32, y.round() as i32, tmp.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// A small picture of the panel in one of the themes (for choosing the theme).
fn theme_preview(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, theme: usize) {
    let (bg, fg, line): (u32, u32, u8) = match theme {
        0 => (0x2c2e35, 0xffffff, 38),
        1 => (0xf1f2f5, 0x1c1e24, 34),
        _ => (0x000000, 0xffffff, 44),
    };
    fill_rrect(pm, x, y, w, h, 7.0 * s, bg, 255);
    stroke_rrect(pm, x, y, w, h, 7.0 * s, 1.0, 0x808080, 90);
    fill_circle(pm, x + 12.0 * s, y + 11.0 * s, 4.0 * s, ACCENT, 255);
    fill_rrect(pm, x + 21.0 * s, y + 8.5 * s, w * 0.34, 5.0 * s, 2.5 * s, fg, 200);
    for i in 0..3 {
        let ry = y + (22.0 + i as f32 * 11.0) * s;
        fill_rrect(pm, x + 8.0 * s, ry, 7.0 * s, 7.0 * s, 2.0 * s, [0x7dacff, 0xb6a3ff, 0xf6809e][i], 230);
        fill_rrect(pm, x + 20.0 * s, ry + 1.5 * s, w * [0.5, 0.38, 0.44][i], 4.0 * s, 2.0 * s, fg, line * 3);
    }
}

/// Draws the window into a premultiplied BGRA buffer of lw x lh pixels (the window and the
/// room for its shadow). `bd` is the blurred screen behind it.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>) {
    buf.fill(0);
    let its = items(v, s);
    let page = v.current();
    // Text is laid on afterwards: (text, x, y, font, colour, alpha), in design units.
    let mut labels: Vec<(String, f32, f32, Font, u32, u8)> = Vec::new();
    let mut big: Vec<(String, f32, f32, f32, u32)> = Vec::new();
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
    let bw = |t: &str, px: f32| text::measure_px(t, px * s).0 as f32 / s;
    let keys = panel::key_labels();
    let dx = v.slide;
    let cw = W - 2.0 * P;
    let t = v.time;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        let o = M * s;
        let u = |x: f32| o + x * s;
        let bottom = u(H).round();
        glass::panel(&mut pm, bd, o, o, W * s, bottom - o, 16.0 * s, s, 132);

        if v.hover == Some(Item::Close) {
            fill_rrect(&mut pm, u(W - 16.0 - 28.0), u(12.0), 28.0 * s, 28.0 * s, 7.0 * s, layer(), (la(24) as f32 * v.hover_a) as u8);
        }
        draw_icon(&mut pm, Icon::Close, u(W - 16.0 - 14.0), u(26.0), 14.0 * s, muted());

        let card = |pm: &mut PixmapMut, y: f32, h: f32| {
            let top = u(y).round();
            let height = u(y + h).round() - top;
            fill_rrect(pm, u(P + dx).round(), top, (cw * s).round(), height, 10.0 * s, layer(), la(13));
            stroke_rrect(pm, u(P + dx).round(), top, (cw * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
        };
        let line = |pm: &mut PixmapMut, y: f32| fill_rect(pm, u(P + dx + 12.0), u(y).round(), (cw - 24.0) * s, 1.0, layer(), la(16));
        let switch = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, k: f32| {
            let (sw, sh) = (36.0, 20.0);
            let (sx, sy) = (x + w - 12.0 - sw, y + (h - sh) / 2.0);
            fill_rrect(pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, layer(), la(30));
            stroke_rrect(pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, 1.0, layer(), (la(36) as f32 * (1.0 - k)) as u8);
            fill_rrect(pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, ACCENT, (255.0 * k) as u8);
            let kx = mix(sx + 10.0, sx + sw - 10.0, k);
            fill_circle(pm, u(kx), u(sy + 10.0), mix(6.0, 6.5, k) * s, muted(), 255);
            fill_circle(pm, u(kx), u(sy + 10.0), mix(6.0, 6.5, k) * s, 0xffffff, (255.0 * k) as u8);
        };
        let button = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, hot: f32| {
            fill_rrect(pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(18) + ((la(36) - la(18)) as f32 * hot) as u8);
            stroke_rrect(pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(22));
        };
        let accent = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, hot: f32| {
            fill_rrect(pm, u(x), u(y), w * s, h * s, 8.0 * s, ACCENT, 255);
            if hot > 0.0 {
                fill_rrect(pm, u(x), u(y), w * s, h * s, 8.0 * s, 0xffffff, (36.0 * hot) as u8);
            }
        };
        let hot_of = |item: Item| if v.hover == Some(item) { v.hover_a } else { 0.0 };
        let rect_of = |item: Item| its.iter().find(|(i, _)| *i == item).map(|(_, r)| [r[0] + dx, r[1], r[2], r[3]]);

        // The step's title and line (the first and the last step are centred pictures).
        let head = match page {
            Page::Yours => Some(("Make it yours", "Three things worth setting. All of them are in Settings later.")),
            Page::Access => Some(("Permissions", "macOS asks before an app may see the screen. Grant them in System Settings.")),
            Page::Extras => Some(("Extras", "Optional. Skip, and they stay as they are.")),
            _ => None,
        };
        if let Some((title, sub)) = head {
            big.push((title.into(), P + dx + 2.0, 26.0, 22.0, ink()));
            labels.push((sub.into(), P + dx + 2.0, 60.0, Font::Body, muted(), 255));
        }

        match page {
            Page::Hello => {
                let size = 84.0;
                logo_in(&mut pm, u((W - size) / 2.0 + dx), u(36.0), size * s, ease_out(t / 0.9));
                let title = "Welcome to Skyshot";
                big.push((title.into(), (W - bw(title, 24.0)) / 2.0 + dx, 136.0, 24.0, ink()));
                let sub = "Screenshots and screen recording, one shortcut away.";
                labels.push((sub.into(), (W - tw(sub, Font::Body)) / 2.0 + dx, 172.0, Font::Body, muted(), 255));
                // The main shortcut as a large key, which rises into place.
                let k = ease_out((t - 0.45) / 0.3);
                let key = keys.first().cloned().unwrap_or_default();
                let kw = bw(&key, 18.0) + 36.0;
                let (kx, ky) = ((W - kw) / 2.0 + dx, 210.0 + (1.0 - k) * 8.0);
                let a = |x: u8| (x as f32 * k) as u8;
                fill_rrect(&mut pm, u(kx), u(ky + 3.0), kw * s, 44.0 * s, 10.0 * s, 0x000000, a(50));
                fill_rrect(&mut pm, u(kx), u(ky), kw * s, 44.0 * s, 10.0 * s, layer(), a(la(34)));
                stroke_rrect(&mut pm, u(kx), u(ky), kw * s, 44.0 * s, 10.0 * s, 1.0, layer(), a(la(60)));
                if k > 0.5 {
                    big.push((key, kx + 18.0, ky + 10.0, 18.0, ink()));
                }
                let hint = "Press it any time to choose an area of the screen";
                labels.push((hint.into(), (W - tw(hint, Font::Small)) / 2.0 + dx, 266.0, Font::Small, faint(), (255.0 * k) as u8));
                if let Some([x, y, w, h]) = rect_of(Item::Try) {
                    button(&mut pm, x, y, w, h, hot_of(Item::Try));
                    let lw_ = tw("Try it now", Font::Small) + 22.0;
                    draw_icon(&mut pm, Icon::Area, u(x + (w - lw_) / 2.0 + 8.0), u(y + h / 2.0), 16.0 * s, ACCENT);
                    labels.push(("Try it now".into(), x + (w - lw_) / 2.0 + 22.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink(), 255));
                }
            }
            Page::Yours => {
                card(&mut pm, 92.0, ROW);
                if let Some([x, y, w, h]) = rect_of(Item::P(PItem::Toggle(5))) {
                    let hot = hot_of(Item::P(PItem::Toggle(5)));
                    if hot > 0.0 {
                        fill_rrect(&mut pm, u(x + 4.0), u(y + 4.0), (w - 8.0) * s, (h - 8.0) * s, 7.0 * s, layer(), (la(14) as f32 * hot) as u8);
                    }
                    labels.push((TOGGLES[5].into(), x + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, soft(), 255));
                    switch(&mut pm, x, y, w, h, v.knobs[0]);
                }
                for i in 0..THEMES.len() {
                    let item = Item::P(PItem::Theme(i));
                    let Some([x, y, w, h]) = rect_of(item) else { continue };
                    let chosen = theme() as usize == i;
                    let hot = hot_of(item);
                    // (the chosen one is lifted)
                    let y = if chosen { y - 4.0 } else { y - 2.0 * hot };
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 10.0 * s, layer(), la(13) + (la(10) as f32 * hot) as u8);
                    if chosen {
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 10.0 * s, (1.5 * s).max(1.0), ACCENT, 255);
                    } else {
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 10.0 * s, 1.0, layer(), la(20));
                    }
                    theme_preview(&mut pm, u(x + 10.0), u(y + 10.0), (w - 20.0) * s, 58.0 * s, s, i);
                    labels.push((THEMES[i].into(), x + (w - tw(THEMES[i], Font::Small)) / 2.0, y + 76.0, Font::Small, if chosen { ink() } else { soft() }, 255));
                }
                card(&mut pm, 266.0, 50.0);
                draw_icon(&mut pm, Icon::Folder, u(P + dx + 26.0), u(266.0 + 25.0), 18.0 * s, muted());
                labels.push((panel::FOLDERS[0].0.into(), P + dx + 50.0, 266.0 + 8.0, Font::Body, soft(), 255));
                labels.push((fit(&panel::folder(0).to_string_lossy(), cw - 50.0 - 72.0 - 30.0, s), P + dx + 50.0, 266.0 + 27.0, Font::Small, muted(), 255));
                if let Some([x, y, w, h]) = rect_of(Item::P(PItem::Change(0))) {
                    button(&mut pm, x, y, w, h, hot_of(Item::P(PItem::Change(0))));
                    labels.push(("Change".into(), x + (w - tw("Change", Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink(), 255));
                }
            }
            Page::Access => {
                card(&mut pm, 92.0, 3.0 * 62.0);
                for (i, (name, what, _)) in ACCESS.iter().enumerate() {
                    let y = 92.0 + i as f32 * 62.0;
                    if i > 0 {
                        line(&mut pm, y);
                    }
                    labels.push(((*name).into(), P + dx + 14.0, y + 12.0, Font::Body, soft(), 255));
                    labels.push(((*what).into(), P + dx + 14.0, y + 33.0, Font::Small, muted(), 255));
                    match v.access[i] {
                        Access::Granted => {
                            // (the green check pops: from 60 %, a little past, and back)
                            let k = mix(0.6, 1.0, spring(v.pop[i]));
                            let (cx, cy) = (P + dx + cw - 30.0, y + 31.0);
                            fill_circle(&mut pm, u(cx), u(cy), 11.0 * k * s, 0x34c759, 255);
                            draw_icon(&mut pm, Icon::Check, u(cx), u(cy), 14.0 * k * s, 0xffffff);
                        }
                        Access::Needs => {
                            if let Some([x, y, w, h]) = rect_of(Item::OpenAccess(i)) {
                                button(&mut pm, x, y, w, h, hot_of(Item::OpenAccess(i)));
                                let l = "Open System Settings";
                                labels.push((l.into(), x + (w - tw(l, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink(), 255));
                            }
                        }
                        Access::NeedsRestart => {
                            if let Some([x, y, w, h]) = rect_of(Item::Restart(i)) {
                                accent(&mut pm, x, y, w, h, hot_of(Item::Restart(i)));
                                labels.push(("Restart".into(), x + (w - tw("Restart", Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, 0xffffff, 255));
                                let l = "Granted: restart Skyshot";
                                labels.push((l.into(), x - 10.0 - tw(l, Font::Small), y + (h - th(Font::Small)) / 2.0, Font::Small, 0x34c759, 255));
                            }
                        }
                    }
                }
                if v.warn {
                    labels.push(("Skyshot cannot capture without Screen Recording. Press Next again to go on anyway.".into(), P + dx + 2.0, 92.0 + 3.0 * 62.0 + 12.0, Font::Small, 0xff9f0a, 255));
                }
            }
            Page::Extras => {
                // (a Store copy has no updates row: the Store keeps it up to date)
                let updates_row = if crate::ui::store_copy() { 0.0 } else { 48.0 };
                card(&mut pm, 92.0, 50.0 + updates_row + ROW);
                // More than one computer: two chips, the chosen one coloured.
                draw_icon(&mut pm, Icon::Monitor, u(P + dx + 24.0), u(92.0 + 25.0), 17.0 * s, muted());
                labels.push(("Use Skyshot on more than one computer?".into(), P + dx + 44.0, 92.0 + 8.0, Font::Body, soft(), 255));
                labels.push(("What you copy reaches your other computers".into(), P + dx + 44.0, 92.0 + 27.0, Font::Small, muted(), 255));
                for (b, label) in [(true, "Set up now"), (false, "Not now")] {
                    let Some([x, y, w, h]) = rect_of(Item::Devices(b)) else { continue };
                    let hot = hot_of(Item::Devices(b));
                    if v.devices == b {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, ACCENT, 255);
                    } else {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(14) + ((la(36) - la(14)) as f32 * hot) as u8);
                    }
                    labels.push((label.into(), x + (w - tw(label, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if v.devices == b { 0xffffff } else { soft() }, 255));
                }
                for (item, k, title, sub) in [
                    (Item::P(PItem::Toggle(UPDATES)), v.knobs[1], TOGGLES[UPDATES], "Asks GitHub for the newest version. Nothing about you is sent."),
                    (Item::Guides, v.knobs[2], "Guide lines and a magnifier while selecting", ""),
                ] {
                    let Some([x, y, w, h]) = rect_of(item) else { continue };
                    line(&mut pm, y);
                    let hot = hot_of(item);
                    if hot > 0.0 {
                        fill_rrect(&mut pm, u(x + 4.0), u(y + 4.0), (w - 8.0) * s, (h - 8.0) * s, 7.0 * s, layer(), (la(14) as f32 * hot) as u8);
                    }
                    if sub.is_empty() {
                        labels.push((title.into(), x + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, soft(), 255));
                    } else {
                        labels.push((title.into(), x + 12.0, y + 6.0, Font::Body, soft(), 255));
                        labels.push((sub.into(), x + 12.0, y + 25.0, Font::Small, muted(), 255));
                    }
                    switch(&mut pm, x, y, w, h, k);
                }
                // A small picture of the guide lines: they follow a pointer that wanders. They
                // fade with their switch.
                let (bx, by, bw_, bh) = (P + dx, 196.0 + updates_row, cw, 100.0);
                fill_rrect(&mut pm, u(bx), u(by), bw_ * s, bh * s, 10.0 * s, 0x000000, la(40));
                stroke_rrect(&mut pm, u(bx), u(by), bw_ * s, bh * s, 10.0 * s, 1.0, layer(), la(18));
                // (a few quiet shapes, as a page behind)
                for (i, (rx, rw)) in [(18.0, 150.0), (18.0, 220.0), (18.0, 110.0)].iter().enumerate() {
                    fill_rrect(&mut pm, u(bx + rx), u(by + 18.0 + i as f32 * 14.0), rw * s, 6.0 * s, 3.0 * s, layer(), la(22));
                }
                fill_rrect(&mut pm, u(bx + bw_ - 170.0), u(by + 16.0), 150.0 * s, 68.0 * s, 6.0 * s, layer(), la(14));
                let (px, py) = (bx + bw_ / 2.0 + (bw_ / 2.0 - 60.0) * (t * 0.55).sin(), by + bh / 2.0 + (bh / 2.0 - 24.0) * (t * 0.85 + 1.0).sin());
                let ga = (190.0 * v.knobs[2]) as u8;
                if ga > 0 {
                    let (dash, gap) = (5.0f32, 4.0f32);
                    let mut x = bx + 6.0;
                    while x < bx + bw_ - 6.0 {
                        fill_rect(&mut pm, u(x), u(py).round(), dash.min(bx + bw_ - 6.0 - x) * s, 1.0_f32.max(s.round()), 0xffffff, ga);
                        x += dash + gap;
                    }
                    let mut y = by + 6.0;
                    while y < by + bh - 6.0 {
                        fill_rect(&mut pm, u(px).round(), u(y), 1.0_f32.max(s.round()), dash.min(by + bh - 6.0 - y) * s, 0xffffff, ga);
                        y += dash + gap;
                    }
                }
                // (the pointer)
                let mut pb = PathBuilder::new();
                pb.move_to(u(px), u(py));
                pb.line_to(u(px), u(py + 13.0));
                pb.line_to(u(px + 3.6), u(py + 9.6));
                pb.line_to(u(px + 9.4), u(py + 9.4));
                pb.close();
                if let Some(p) = pb.finish() {
                    pm.fill_path(&p, &paint(0xffffff, 255), FillRule::Winding, Transform::identity(), None);
                    let mut st = tiny_skia::Stroke::default();
                    st.width = 1.0;
                    pm.stroke_path(&p, &paint(0x000000, 200), &st, Transform::identity(), None);
                }
            }
            Page::Ready => {
                // A piece of the taskbar (the menu bar on a Mac) with Skyshot's icon, which
                // pulses once every few seconds.
                let mac = cfg!(target_os = "macos");
                let (bx, by, bw_, bh) = ((W - 300.0) / 2.0 + dx, 22.0, 300.0, 44.0);
                fill_rrect(&mut pm, u(bx), u(by), bw_ * s, bh * s, 10.0 * s, 0x000000, la(60));
                stroke_rrect(&mut pm, u(bx), u(by), bw_ * s, bh * s, 10.0 * s, 1.0, layer(), la(22));
                for i in 0..4 {
                    fill_rrect(&mut pm, u(bx + 16.0 + i as f32 * 26.0), u(by + 14.0), 16.0 * s, 16.0 * s, 4.0 * s, layer(), la(26));
                }
                fill_rrect(&mut pm, u(bx + bw_ - 64.0), u(by + 14.0), 48.0 * s, 6.0 * s, 3.0 * s, layer(), la(30));
                fill_rrect(&mut pm, u(bx + bw_ - 52.0), u(by + 25.0), 36.0 * s, 5.0 * s, 2.5 * s, layer(), la(20));
                let (ix, iy) = (bx + bw_ - 96.0, by + bh / 2.0);
                let ph = (t % 3.0) / 1.1;
                if ph < 1.0 {
                    let k = ease_out(ph);
                    stroke_circle(&mut pm, u(ix), u(iy), (12.0 + 16.0 * k) * s, (1.5 * s).max(1.0), ACCENT, (220.0 * (1.0 - k)) as u8);
                }
                fill_circle(&mut pm, u(ix), u(iy), 14.0 * s, ACCENT, 46);
                draw_logo(&mut pm, u(ix - 10.0), u(iy - 10.0), 20.0 * s);
                let title = if mac { "Skyshot is in the menu bar" } else { "Skyshot is in the tray" };
                big.push((title.into(), (W - bw(title, 22.0)) / 2.0 + dx, 80.0, 22.0, ink()));
                let sub = if mac { "Click its icon for the panel and Settings." } else { "Right-click its icon for the panel and Settings." };
                labels.push((sub.into(), (W - tw(sub, Font::Body)) / 2.0 + dx, 111.0, Font::Body, muted(), 255));
                // (six rows: lower each than the panel's, so that they end well above the
                // buttons at the foot)
                let (top, row) = (136.0, 35.0);
                card(&mut pm, top, ACTS.len() as f32 * row);
                for (i, (name, what, icon, tint)) in ACTS.iter().enumerate() {
                    let y = top + i as f32 * row;
                    if i > 0 {
                        line(&mut pm, y);
                    }
                    fill_rrect(&mut pm, u(P + dx + 12.0), u(y + 3.5), 28.0 * s, 28.0 * s, 7.0 * s, *tint, 46);
                    draw_icon(&mut pm, *icon, u(P + dx + 26.0), u(y + 17.5), 16.0 * s, *tint);
                    labels.push(((*name).into(), P + dx + 50.0, y + 1.0, Font::Body, soft(), 255));
                    labels.push(((*what).into(), P + dx + 50.0, y + 18.5, Font::Small, muted(), 255));
                    if let Some(k) = keys.get(i) {
                        let kw = tw(k, Font::Small) + 16.0;
                        let (x, ky) = (P + dx + cw - 12.0 - kw, y + 6.5);
                        fill_rrect(&mut pm, u(x), u(ky), kw * s, 22.0 * s, 6.0 * s, layer(), la(18));
                        stroke_rrect(&mut pm, u(x), u(ky), kw * s, 22.0 * s, 6.0 * s, 1.0, layer(), la(24));
                        labels.push((k.clone(), x + 8.0, ky + (22.0 - th(Font::Small)) / 2.0, Font::Small, ink(), 255));
                    }
                }
            }
        }

        // The footer: the step dots (the lit one is a pill that travels), Back, Skip, Next.
        let n = pages().len();
        let dot_x = |i: f32| P + 4.0 + i * 14.0;
        for i in 0..n {
            fill_circle(&mut pm, u(dot_x(i as f32)), u(FOOT_Y + BTN_H / 2.0), 3.0 * s, layer(), la(50));
        }
        // (on its way it stretches, and settles as a short pill)
        let frac = (v.dot - v.dot.round()).abs() * 2.0;
        let pw = 14.0 + 12.0 * frac;
        fill_rrect(&mut pm, u(dot_x(v.dot) - pw / 2.0), u(FOOT_Y + BTN_H / 2.0 - 3.0), pw * s, 6.0 * s, 3.0 * s, ACCENT, 255);
        for (item, [x, y, w, h]) in &its {
            let hot = hot_of(*item);
            let label = match item {
                Item::Next => {
                    accent(&mut pm, *x, *y, *w, *h, hot);
                    if v.last() { "Done" } else { "Next" }
                }
                Item::Skip => {
                    button(&mut pm, *x, *y, *w, *h, hot);
                    "Skip"
                }
                Item::Back => {
                    button(&mut pm, *x, *y, *w, *h, hot);
                    "Back"
                }
                _ => continue,
            };
            labels.push((label.into(), x + (w - tw(label, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if *item == Item::Next { 0xffffff } else { ink() }, 255));
        }
    }
    let o = M * s;
    for (t, x, y, font, rgb, a) in labels {
        if a > 0 {
            text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, font, rgb, a, s);
        }
    }
    for (t, x, y, px, rgb) in big {
        text::draw_px(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, px * s, rgb);
    }
}
