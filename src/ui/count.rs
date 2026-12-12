//! The countdown of a delayed capture or recording. A seconds chip under Delay capture, Record
//! or GIF starts it: the menu shrinks into a small shape that counts, the frozen picture and
//! its dimming go so that the screen is live and usable, and at zero the same area is taken
//! again (the marks drawn before stay on the new picture) or the recording starts.
//!
//! While it counts nothing of it lies in the overlay's own picture: the overlay's window fades
//! away (`count_veil`) and lets the mouse through, and the countdown is drawn into small
//! see-through pictures of its own (`count_pane`, `count_strips`), which each system shows in
//! windows above everything, left out of what is captured. Only the countdown's shape takes a
//! click (`count_hot`): it cancels. Esc does not, for the keyboard is the other program's.
//!
//! Three looks (Settings > Capture): the menu shrinks into its own middle, a small ring or a
//! capsule with a red line that drains; a dense red core that strains outward a little more
//! each second and bursts back; or the area's own outline draining, with the seconds on a tab
//! at a corner.
//!
//! This is a part of the overlay (a child module: it reaches the overlay's own fields).

use super::*;
use crate::ui::anim::{ease_in_out as eio, ease_out as eo, mix};
use std::time::Instant;

/// What Settings > Capture calls the three looks, in the order of `config.countdown`.
pub const STYLES: [&str; 3] = ["Big bang", "Follows the menu", "Edge line"];
/// The seconds a countdown can run, as the chips offer them.
pub const SECS: [u8; 3] = [3, 5, 10];
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    Bang,
    Follow,
    Edge,
}

/// The look chosen in Settings. With less motion asked for, Big bang is Follows the menu.
pub fn style() -> Style {
    style_of(crate::config::get().countdown, crate::ui::anim::reduced())
}

pub fn style_of(setting: u8, reduced: bool) -> Style {
    match setting {
        1 => Style::Follow,
        2 => Style::Edge,
        _ if reduced => Style::Follow,
        _ => Style::Bang,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// It counts: the screen is live.
    Go,
    /// The picture was taken again: the menu grows back over it.
    Back,
    /// Cancelled by a click: the menu grows back over the old picture.
    Cancel,
}

/// What the system's window does next (`Overlay::count_tick`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    /// Nothing is counting.
    Idle,
    /// Draw the next frame.
    Run,
    /// Zero: take the screen again now and give it to `count_shot`.
    Shoot,
    /// Zero: start the recording (`Action::Record` or `Action::Gif`), from `count_handoff`.
    Start(Action),
    /// The menu is back: the countdown's windows go.
    Done,
}

/// The menu as it stood when the countdown began: what shrinks away and grows back.
#[derive(Clone)]
enum Menu {
    Ring {
        cx: f32,
        cy: f32,
        one: bool,
        hub: f32,
        b0: f32,
        b1: f32,
        /// The band of commands as it stood (stepped out for the seconds on the ring with
        /// tools) and where it rests.
        a0: f32,
        a1: f32,
        ra0: f32,
        ra1: f32,
        acts: Vec<(Btn, f32)>,
        tools: Vec<(Icon, f32)>,
        sa: f32,
        sb: f32,
    },
    Bar {
        rect: R,
        items: Vec<(Btn, R)>,
        seps: Vec<i32>,
        vertical: bool,
    },
}

pub struct Count {
    /// Delay capture, Record or GIF.
    pub src: Btn,
    pub secs: u8,
    pub style: Style,
    pub phase: Phase,
    since: Instant,
    menu: Menu,
    /// The menu's scale (`Overlay::ui`) and the screen's.
    sc: f32,
    scale: f32,
    /// Edge line: the middle of the seconds tab, and the corner the line starts from
    /// (0 top left, then clockwise).
    q: (f32, f32),
    corner: usize,
    /// The pointer is on the shape: the red cross shows in place of the number.
    hover: bool,
    hov: Glide,
    /// Where a cancel took over from the counting.
    p0: f32,
    g0: f32,
    rem0: f32,
    dim0: f32,
    reduced: bool,
}

/// One frame's numbers, as the mockup's `frameVals`.
#[derive(Clone, Copy, Debug)]
pub struct Vals {
    /// How far the menu has shrunk, 0 to 1; how far the shape has glided to the corner (edge).
    pub p: f32,
    pub g: f32,
    /// How much of the frozen picture and its dimming shows; how much of the countdown.
    pub dim: f32,
    pub vis: f32,
    /// How much time is left, 1 to 0; how far the line has drawn itself in.
    pub rem: f32,
    pub arc_in: f32,
    pub rip: f32,
    pub rip2: f32,
    pub chk: f32,
    pub num: f32,
    /// Milliseconds since the phase began, and the whole countdown's.
    pub t: f32,
    pub total: f32,
}

/// The small shape a countdown hands to the recording control, which it then flows into: its
/// middle on the screen (pixels), its size and rounding (units), the scale, and where its last
/// red was, from its middle (units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handoff {
    pub x: i32,
    pub y: i32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub scale: f32,
    pub red: (f32, f32),
    pub red_r: f32,
    pub reduced: bool,
}

const RS: f32 = 18.0;
/// The toolbar's own corner radius, which the capsule keeps.
const BAR_R: f32 = 12.0;

fn back_out(x: f32) -> f32 {
    1.0 + 2.3 * (x - 1.0).powi(3) + 1.3 * (x - 1.0).powi(2)
}

fn c01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

/// The icon of a command, as the countdown and the chips draw it.
pub fn cmd_icon(b: Btn) -> Option<Icon> {
    Some(match b {
        Btn::Delay => Icon::Stopwatch,
        Btn::Record => Icon::Video,
        Btn::Gif => Icon::Gif,
        Btn::Copy => Icon::Copy,
        Btn::Save => Icon::Save,
        Btn::Pin => Icon::Pin,
        Btn::Pdf => Icon::Pdf,
        Btn::Print => Icon::Print,
        Btn::Ocr => Icon::Ocr,
        Btn::Scroll => Icon::Scroll,
        Btn::Close => Icon::Close,
        Btn::Undo => Icon::Undo,
        Btn::Private => Icon::Private,
        radial::MARKUP => Icon::Pen,
        _ => return None,
    })
}

/// The strain of Big bang: a kick outwards at every second, harder each time, against a frame
/// it cannot pass; a tremble in the last second.
pub struct Bang {
    pub bump: f32,
    pub off: [f32; 3],
    pub max: f32,
    pub hit: f32,
    pub heat: f32,
}

pub fn bang_vals(t: f32, total: f32, counting: bool, bar: bool, hub: f32) -> Bang {
    let max = if bar { 8.0 } else { hub - 25.0 };
    let sf = if bar { 0.42 } else { 1.0 };
    let base = if bar { 1.0 } else { 0.0 };
    if !counting {
        return Bang { bump: 0.0, off: [1.0, 2.0, 3.0].map(|i: f32| (3.0 * i * sf + base).min(max)), max, hit: 0.0, heat: 0.0 };
    }
    let f = c01(t / total);
    let mut last = if t >= 340.0 { Some(340.0f32) } else { None };
    let mut n = ((total - 1.0) / 1000.0).floor() as i32;
    while n >= 1 {
        let tk = total - n as f32 * 1000.0;
        if tk > 600.0 && tk <= t {
            last = Some(tk);
        }
        n -= 1;
    }
    let mut bump = 0.0;
    if let Some(last) = last {
        let x = (t - last) / 1000.0;
        let amp = if last == 340.0 { 2.5 } else { 2.5 + 5.5 * (last / total) };
        bump = amp * (-7.0 * x).exp() * (20.0 * x).cos();
    }
    let left = total - t;
    if left < 1000.0 {
        bump += 0.7 * (t / 30.0).sin() * (1.0 - left / 1000.0);
    }
    let spread = mix(3.0, 6.0, f);
    let off = [1.0, 2.0, 3.0].map(|i: f32| ((spread * i + bump.max(0.0) * (0.5 + 0.3 * i)) * sf + base).min(max));
    Bang { bump: bump * sf, off, max, hit: c01((off[2] - (max - 1.5)) / 1.5), heat: c01(bump.abs() / 6.0 + f * 0.5) }
}

/// The small shape's size and rounding, in units.
pub fn target(style: Style, bar: bool) -> (f32, f32, f32) {
    match (style, bar) {
        (Style::Edge, _) => (28.0, 20.0, 7.0),
        (Style::Bang, true) => (66.0, 26.0, BAR_R),
        (Style::Bang, false) => (48.0, 48.0, 24.0),
        (Style::Follow, true) => (62.0, 30.0, BAR_R),
        (Style::Follow, false) => (2.0 * RS, 2.0 * RS, RS),
    }
}

/// Points round a rounded box, clockwise from the end of its top left corner (as an SVG
/// rectangle is drawn), evenly spaced along it; and the same turned to start at `start` (0 to
/// 1 of the way round).
fn round_points(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut raw: Vec<(f32, f32)> = Vec::new();
    let corner = |cx: f32, cy: f32, a0: f32, raw: &mut Vec<(f32, f32)>| {
        let n = 10;
        for i in 0..=n {
            let a = (a0 + 90.0 * i as f32 / n as f32).to_radians();
            raw.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    raw.push((x + r, y));
    corner(x + w - r, y + r, -90.0, &mut raw);
    corner(x + w - r, y + h - r, 0.0, &mut raw);
    corner(x + r, y + h - r, 90.0, &mut raw);
    corner(x + r, y + r, 180.0, &mut raw);
    raw
}

/// The part of the line through `pts` from `from` to `from + len` of its whole length (each 0
/// to 1), as a path.
fn part_path(pts: &[(f32, f32)], from: f32, len: f32) -> Option<tiny_skia::Path> {
    let total: f32 = pts.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).sum();
    if total <= 0.0 || len <= 0.0 {
        return None;
    }
    let (a, b) = (from.clamp(0.0, 1.0) * total, (from + len).clamp(0.0, 1.0) * total);
    let mut pb = tiny_skia::PathBuilder::new();
    let mut run = 0.0;
    let mut begun = false;
    for p in pts.windows(2) {
        let d = (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1);
        if d <= 0.0 {
            continue;
        }
        let (s, e) = (run, run + d);
        run = e;
        if e < a || s > b {
            continue;
        }
        let at = |v: f32| {
            let k = ((v - s) / d).clamp(0.0, 1.0);
            (p[0].0 + (p[1].0 - p[0].0) * k, p[0].1 + (p[1].1 - p[0].1) * k)
        };
        if !begun {
            let (x, y) = at(a.max(s));
            pb.move_to(x, y);
            begun = true;
        }
        let (x, y) = at(b.min(e));
        pb.line_to(x, y);
    }
    pb.finish()
}

fn stroke_path(pm: &mut PixmapMut, path: &tiny_skia::Path, wd: f32, rgb: u32, a: f32) {
    let a = (a.clamp(0.0, 1.0) * 255.0) as u8;
    if a == 0 {
        return;
    }
    let st = tiny_skia::Stroke { width: wd, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
    pm.stroke_path(path, &paint(rgb, a), &st, tiny_skia::Transform::identity(), None);
}

/// A rounded outline, `a` of it showing.
fn outline(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, wd: f32, rgb: u32, a: f32) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    if let Some(p) = rrect(x, y, w, h, r.min(w / 2.0).min(h / 2.0).max(0.01)) {
        stroke_path(pm, &p, wd, rgb, a);
    }
}

/// The near-solid plate of a small shape with its soft shadow, as the recording control's:
/// there is no frosted glass over a live screen. `tint` is how solid it is (0 to 255), `k` how
/// small its shadow (0 the menu's, 1 the small shape's).
pub fn plate(pm: &mut PixmapMut, cx: f32, cy: f32, w: f32, h: f32, r: f32, sc: f32, tint: u8, k: f32, a: f32) {
    if w <= 0.5 || h <= 0.5 || a <= 0.004 {
        return;
    }
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    let r = r.min(w / 2.0).min(h / 2.0);
    let (step, drop) = (mix(2.4, 1.3, k) * sc, mix(6.0, 2.5, k) * sc);
    for i in (1..=7).rev() {
        let g = i as f32 * step;
        let f = 1.0 - i as f32 / 8.0;
        fill_rrect(pm, x - g, y - g + drop, w + 2.0 * g, h + 2.0 * g, r + g, 0x000000, ((15.0 * f * f * a).round().max(if a > 0.5 { 1.0 } else { 0.0 })) as u8);
    }
    fill_rrect(pm, x, y, w, h, r, glass_rgb(), (tint as f32 * a) as u8);
    outline(pm, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, layer(), la(40) as f32 / 255.0 * a);
}

/// The red cross on its red tile: a click here cancels.
fn cross_tile(pm: &mut PixmapMut, cx: f32, cy: f32, w: f32, h: f32, r: f32, sc: f32, on: f32, a: f32) {
    if on * a <= 0.01 {
        return;
    }
    let k = 0.7 + 0.3 * on;
    let (w, h, r) = (w * k * sc, h * k * sc, r * k * sc);
    let al = on * a;
    for (g, f) in [(3.0, 0.16), (1.5, 0.3)] {
        fill_rrect(pm, cx - w / 2.0 - g * sc, cy - h / 2.0 - g * sc, w + 2.0 * g * sc, h + 2.0 * g * sc, r + g * sc, RED, (255.0 * f * al) as u8);
    }
    fill_rrect(pm, cx - w / 2.0, cy - h / 2.0, w, h, r, RED, (255.0 * al) as u8);
    let d = 3.0 * k * sc;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(cx - d, cy - d);
    pb.line_to(cx + d, cy + d);
    pb.move_to(cx + d, cy - d);
    pb.line_to(cx - d, cy + d);
    if let Some(p) = pb.finish() {
        stroke_path(pm, &p, 1.6 * sc, 0xffffff, al);
    }
}

/// An icon with `a` of it showing.
fn icon_a(pm: &mut PixmapMut, icon: Icon, x: f32, y: f32, size: f32, rgb: u32, a: f32, deg: f32) {
    if a <= 0.02 || size < 2.0 {
        return;
    }
    if a >= 0.99 {
        draw_icon_turned(pm, icon, x, y, size, rgb, deg);
        return;
    }
    let m = (size * 0.8).ceil() as i32 + 2;
    ghost(pm, R { l: x as i32 - m, t: y as i32 - m, r: x as i32 + m, b: y as i32 + m }, a, |pm| draw_icon_turned(pm, icon, x, y, size, rgb, deg));
}

/// A number in the strong font, centred on (cx, cy), `a` of it showing.
fn number(pm: &mut PixmapMut, n: u8, cx: f32, cy: f32, sc: f32, rgb: u32, a: f32) {
    if a <= 0.02 {
        return;
    }
    let s = n.to_string();
    let (tw, th) = text::measure(&s, Font::Strong, sc);
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    text::draw(pm.data_mut(), w, h, (cx - tw as f32 / 2.0).round() as i32, (cy - th as f32 / 2.0).round() as i32, &s, Font::Strong, rgb, (a.min(1.0) * 255.0) as u8, sc);
}

/// A part of a box's outline in whole pixels: from `from` to `from + len` of the way round
/// (each 0 to 1; clockwise from the top left corner), `bw` thick, lying outside the box
/// (l, t, w, h). The red frame of a recording draws itself with this, and the area's edge
/// line drains with it.
pub fn box_run(pm: &mut PixmapMut, l: f32, t: f32, w: f32, h: f32, bw: f32, rgb: u32, a: u8, from: f32, len: f32) {
    if a == 0 || len <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let per = 2.0 * (w + h);
    let from = from.rem_euclid(1.0);
    // (a run that passes the start is two runs)
    let runs = if from + len > 1.0 { vec![(from * per, per), (0.0, (from + len - 1.0).min(1.0) * per)] } else { vec![(from * per, (from + len) * per)] };
    for (a0, a1) in runs {
        // top, right, bottom, left: each side's stretch of the way round
        let sides = [(0.0, w), (w, w + h), (w + h, 2.0 * w + h), (2.0 * w + h, per)];
        for (i, (s0, s1)) in sides.into_iter().enumerate() {
            let (mut c0, mut c1) = (a0.max(s0) - s0, a1.min(s1) - s0);
            // (a run that ends a hair short of a side's end, by rounding, ends at it)
            if c0 < 0.01 {
                c0 = 0.0;
            }
            if s1 - s0 - c1 < 0.01 {
                c1 = s1 - s0;
            }
            if c1 - c0 < 0.01 {
                continue;
            }
            // (a side drawn to its end takes its corner with it)
            let ext = if a1 >= s1 - 0.01 { bw } else { 0.0 };
            let pre = if a0 <= s0 + 0.01 { bw } else { 0.0 };
            match i {
                0 => fill_rect(pm, l + c0 - pre, t - bw, c1 - c0 + pre + ext, bw, rgb, a),
                1 => fill_rect(pm, l + w, t + c0, bw, c1 - c0, rgb, a),
                2 => fill_rect(pm, l + w - c1 - ext, t + h, c1 - c0 + ext + pre, bw, rgb, a),
                _ => fill_rect(pm, l - bw, t + h - c1, bw, c1 - c0, rgb, a),
            }
        }
    }
}

/// How far round a box (clockwise from its top left corner, 0 to 1) the point of its outline
/// nearest to (x, y) lies.
pub fn box_near(l: f32, t: f32, w: f32, h: f32, x: f32, y: f32) -> f32 {
    let per = 2.0 * (w + h);
    if per <= 0.0 {
        return 0.0;
    }
    let (px, py) = (x.clamp(l, l + w), y.clamp(t, t + h));
    let d = [(py - t).abs(), (l + w - px).abs(), (t + h - py).abs(), (px - l).abs()];
    let side = (0..4).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap_or(0);
    let along = match side {
        0 => px - l,
        1 => w + (py - t),
        2 => w + h + (l + w - px),
        _ => 2.0 * w + h + (t + h - py),
    };
    (along / per).clamp(0.0, 0.9999)
}

/// The recording control as a countdown's small shape flows into it, `k` of the way (0 to 1),
/// in the control's own window picture (`lw` by `lh`, as `recpill::render` draws it): the shape
/// opens into the control's, its last red becomes the blinking dot, and the time and the two
/// buttons come in at the end. (Where the window is meanwhile is the system's: it travels from
/// the countdown's place to the control's.)
pub fn pill_morph(buf: &mut [u8], lw: i32, lh: i32, s: f32, k: f32, from: &Handoff) {
    use crate::ui::recpill::{PH, PW};
    let k = c01(k);
    // (the control as it will stand, for the end of the way)
    let mut end = vec![0u8; buf.len()];
    crate::ui::recpill::render(&mut end, lw, lh, s, 0, false, true, false, None);
    buf.fill(0);
    let (cx, cy) = (lw as f32 / 2.0, lh as f32 / 2.0);
    if from.reduced {
        // (less motion: it only fades in where it stands)
        for (d, e) in buf.iter_mut().zip(&end) {
            *d = (*e as f32 * k) as u8;
        }
        return;
    }
    let e = eio(k);
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        let (w, h, r) = (mix(from.w, PW, e) * s, mix(from.h, PH, e) * s, mix(from.r, PH / 2.0, e) * s);
        plate(&mut pm, cx, cy, w, h, r, s, 240, 1.0, 1.0);
        // The last red of the countdown travels to where the dot blinks.
        let (dx, dy) = (mix(from.red.0, 20.0 - PW / 2.0, e) * s, mix(from.red.1, 0.0, e) * s);
        let rr = mix(from.red_r, 5.0, e) * s;
        fill_circle(&mut pm, cx + dx, cy + dy, rr + 1.5 * s, RED, (70.0 * (1.0 - k)) as u8);
        fill_circle(&mut pm, cx + dx, cy + dy, rr, RED, 255);
    }
    // (the time and the buttons, over the last part of the way)
    let a = c01((k - 0.55) / 0.45);
    if a > 0.0 {
        let ka = (a * 256.0) as u32;
        for (d, e) in buf.iter_mut().zip(&end) {
            *d = ((*d as u32 * (256 - ka) + *e as u32 * ka) >> 8) as u8;
        }
    }
}

/// The recording control as it leaves once the file is written: it shrinks a little into its
/// own middle and fades, as the note that follows comes in. `k` 0 to 1; with less motion it
/// only fades.
pub fn pill_leave(buf: &mut [u8], lw: i32, lh: i32, s: f32, k: f32, reduced: bool) -> u8 {
    use crate::ui::recpill::{PH, PW};
    let k = c01(k);
    if !reduced {
        buf.fill(0);
        if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
            let e = eio(k);
            let (w, h) = (mix(PW, PH, e) * s, mix(PH, PH * 0.6, e) * s);
            plate(&mut pm, lw as f32 / 2.0, lh as f32 / 2.0, w, h, h / 2.0, s, 240, 1.0, 1.0);
        }
    }
    ((1.0 - eo(k)) * 255.0) as u8
}

impl Count {
    fn bar(&self) -> bool {
        matches!(self.menu, Menu::Bar { .. })
    }

    fn hub(&self) -> f32 {
        match &self.menu {
            Menu::Ring { hub, .. } => *hub,
            _ => 42.0,
        }
    }

    fn ms(&self) -> f32 {
        crate::ui::anim::since(self.since).as_secs_f32() * 1000.0
    }

    fn total(&self) -> f32 {
        self.secs as f32 * 1000.0
    }

    /// Whether the countdown ends in a recording (it then flows into the recording control
    /// instead of vanishing before a shot).
    pub fn records(&self) -> bool {
        matches!(self.src, Btn::Record | Btn::Gif)
    }

    /// How long the menu takes to grow back (ms).
    fn back_len(&self) -> f32 {
        match (self.phase, self.reduced, self.style) {
            (Phase::Back, true, _) => 200.0,
            (Phase::Back, _, Style::Edge) => 680.0,
            (Phase::Back, _, Style::Bang) => 700.0,
            (Phase::Back, _, _) => 580.0,
            (_, true, _) => 230.0,
            (_, _, Style::Edge) => 580.0,
            _ => 440.0,
        }
    }

    /// This frame's numbers.
    pub fn vals(&self) -> Vals {
        self.vals_at(self.ms())
    }

    pub fn vals_at(&self, t: f32) -> Vals {
        let (total, rm) = (self.total(), self.reduced);
        let (edge, bang) = (self.style == Style::Edge, self.style == Style::Bang);
        let mut v = Vals { p: 0.0, g: 0.0, dim: 1.0, vis: 1.0, rem: 0.0, arc_in: 1.0, rip: -1.0, rip2: -1.0, chk: 0.0, num: 0.0, t, total };
        match self.phase {
            Phase::Go => {
                if rm {
                    v.p = if t < 110.0 { 0.0 } else { 1.0 };
                    v.g = v.p;
                    v.vis = if t < 110.0 { 1.0 - t / 110.0 } else { c01((t - 110.0) / 110.0) };
                } else {
                    v.p = c01(t / if bang { 340.0 } else { 420.0 });
                    v.g = eio(c01((t - 260.0) / 480.0));
                }
                v.dim = 1.0 - eo(c01(t / 300.0));
                v.rem = c01(1.0 - t / total);
                v.arc_in = eo(c01(t / 460.0));
                v.num = 1.0;
                // (a capture: gone 160 ms before the shot. A recording: it stays, and flows
                // into the recording control at zero)
                if !self.records() {
                    v.vis *= 1.0 - c01((t - (total - 300.0)) / 140.0);
                    if !rm && t > total - 300.0 {
                        v.rip = c01((t - (total - 300.0)) / 300.0);
                    }
                }
            }
            Phase::Back => {
                v.dim = eo(c01(t / 200.0));
                if rm {
                    v.vis = c01((t - 60.0) / 120.0);
                } else {
                    v.vis = c01(t / 100.0);
                    v.g = 1.0 - eio(c01((t - 60.0) / 460.0));
                    v.p = 1.0 - c01((t - if edge { 240.0 } else if bang { 110.0 } else { 140.0 }) / if bang { 560.0 } else { 420.0 });
                    v.chk = if bang { 0.0 } else { c01(t / 100.0) * (1.0 - c01((t - 220.0) / 160.0)) };
                    if bang {
                        v.rip2 = c01((t - 110.0) / 480.0);
                    }
                }
            }
            Phase::Cancel => {
                if rm {
                    let k = t < 110.0;
                    v.p = if k { self.p0 } else { 0.0 };
                    v.g = if k { self.g0 } else { 0.0 };
                    v.vis = if k { 1.0 - t / 110.0 } else { c01((t - 110.0) / 110.0) };
                } else {
                    v.g = self.g0 * (1.0 - eio(c01(t / 420.0)));
                    v.p = self.p0 * (1.0 - c01((t - if edge { 140.0 } else { 0.0 }) / 420.0));
                }
                v.dim = mix(self.dim0, 1.0, eo(c01(t / 220.0)));
                v.rem = self.rem0 * (1.0 - eo(c01(t / 160.0)));
                v.num = 1.0 - c01(t / 120.0);
            }
        }
        if !edge {
            // (no gliding: the countdown stays where the menu is)
            v.g = 0.0;
        }
        v
    }

    /// How far the menu has shrunk into its shape, eased: Big bang implodes, and bursts back
    /// with an overshoot.
    fn shrink(&self, p: f32) -> f32 {
        if self.style != Style::Bang {
            eio(p)
        } else if self.phase == Phase::Go {
            p * p * p
        } else {
            1.0 - back_out(1.0 - p)
        }
    }

    /// The menu's middle (pixels of the overlay).
    fn home(&self) -> (f32, f32) {
        match &self.menu {
            Menu::Ring { cx, cy, .. } => (*cx, *cy),
            Menu::Bar { rect, .. } => ((rect.l + rect.r) as f32 / 2.0, (rect.t + rect.b) as f32 / 2.0),
        }
    }

    /// The shape now: its middle (pixels of the overlay), width, height and rounding (pixels),
    /// and how far the menu has shrunk (eased).
    fn shape(&self, v: &Vals) -> (f32, f32, f32, f32, f32, f32) {
        let sc = self.sc;
        let (tw, th, tr) = target(self.style, self.bar());
        let e = self.shrink(v.p);
        let (hx, hy) = self.home();
        let (cx, cy) = (mix(hx, self.q.0, v.g), mix(hy, self.q.1, v.g));
        match &self.menu {
            Menu::Ring { hub, a1, ra1, .. } => {
                let a1n = mix(*a1, *ra1, eio(c01(v.t / 300.0)));
                let a1 = if self.phase == Phase::Go { a1n } else { *ra1 };
                let rsm = tw / 2.0;
                let rout = mix(a1, rsm, e);
                let os = (rout / a1).max(1.0);
                let hub_r = hub.min(rout) * os;
                let hp = ((hub - hub_r) / (hub - rsm)).clamp(-0.5, 1.0);
                (cx, cy, mix(2.0 * hub, tw, hp) * sc, mix(2.0 * hub, th, hp) * sc, mix(*hub, tr, hp) * sc, e)
            }
            Menu::Bar { rect, .. } => (cx, cy, mix(rect.w() as f32, tw * sc, e), mix(rect.h() as f32, th * sc, e), mix(BAR_R, tr, e) * sc, e),
        }
    }

    /// Whether the menu is still on its way into the shape or out of it (the larger picture).
    fn morphing(&self, v: &Vals) -> bool {
        self.phase != Phase::Go || v.p < 1.0 || (self.style == Style::Edge && v.g < 1.0)
    }
}

impl Overlay {
    /// The seconds of `src` were chosen: the countdown begins (asked for by `Action::Count`,
    /// which `gate` lets through). False when there is nothing to count for.
    pub(super) fn count_begin(&mut self) -> bool {
        let Some((src, secs)) = self.count_ask.take() else { return false };
        let Some(sel) = self.sel else { return false };
        if !DELAYS || self.count.is_some() {
            return false;
        }
        self.count_use(src);
        let sc = self.ui();
        let style = style();
        let menu = if let Some(r) = self.ring.as_mut().filter(|r| r.closing_is_none()) {
            let (one, hub, b0, b1, a0, a1, ra0, ra1, sa, sb) = r.count_geo();
            let acts = r.acts.iter().enumerate().map(|(i, b)| (*b, r.act_angle(i))).collect();
            let tools = if one { Tool::ALL.iter().enumerate().map(|(k, t)| (t.var(self.vars[t.idx()]).0, r.tool_angle(k))).collect() } else { Vec::new() };
            let m = Menu::Ring { cx: r.cx as f32, cy: r.cy as f32, one, hub, b0, b1, a0, a1, ra0, ra1, acts, tools, sa, sb };
            // (the seconds are chosen: they go, and the ring stands as it rests when it is back)
            r.count_rest();
            m
        } else if let Some(bar) = self.layout_target() {
            Menu::Bar { rect: bar.rect, items: bar.items, seps: bar.seps, vertical: bar.vertical }
        } else {
            return false;
        };
        self.palette = false;
        self.row_cmd = None;
        self.cmd_sticky = false;
        self.cmd_dwell = None;
        self.row_open = Glide::at(0.0);
        self.menu = None;
        let bar = matches!(menu, Menu::Bar { .. });
        // Edge line: the tab stands just outside the corner furthest from the pointer, on the
        // screen; the line starts at that corner.
        let (tw, th, _) = target(Style::Edge, bar);
        let (tw, th, gap) = (tw * sc, th * sc, 6.0 * sc);
        let m = self.monitor_of(sel);
        let (mx, my) = (self.mouse.0 as f32, self.mouse.1 as f32);
        let mut best: Option<(f32, usize, (f32, f32))> = None;
        for (k, (right, low)) in [(false, false), (true, false), (true, true), (false, true)].into_iter().enumerate() {
            let (px, py) = (if right { sel.r } else { sel.l } as f32, if low { sel.b } else { sel.t } as f32);
            let x = if right { sel.r as f32 - tw / 2.0 } else { sel.l as f32 + tw / 2.0 };
            let mut y = if low { sel.b as f32 + gap + th / 2.0 } else { sel.t as f32 - gap - th / 2.0 };
            // (no room outside on this screen: just inside the corner)
            if y - th / 2.0 < m.t as f32 + 2.0 || y + th / 2.0 > m.b as f32 - 2.0 {
                y = if low { sel.b as f32 - gap - th / 2.0 } else { sel.t as f32 + gap + th / 2.0 };
            }
            let d = (px - mx).hypot(py - my);
            if best.map(|b| d > b.0).unwrap_or(true) {
                best = Some((d, k, (x, y)));
            }
        }
        let (_, corner, q) = best.unwrap_or((0.0, 0, (sel.l as f32, sel.t as f32)));
        self.count = Some(Count {
            src,
            secs,
            style,
            phase: Phase::Go,
            since: crate::ui::anim::now(),
            menu,
            sc,
            scale: self.scale,
            q,
            corner,
            hover: false,
            hov: Glide::at(0.0),
            p0: 1.0,
            g0: 1.0,
            rem0: 0.0,
            dim0: 0.0,
            reduced: crate::ui::anim::reduced() || !self.animate,
        });
        self.inval = Some(self.bounds());
        true
    }

    /// For the tests and the pictures: starts a countdown of `secs` for `src` as a click on
    /// its chip does.
    pub fn count_start(&mut self, src: Btn, secs: u8) -> bool {
        self.count_ask = Some((src, secs));
        self.count_begin()
    }

    /// For the tests: the countdown's phase began `ms` ago.
    #[cfg(test)]
    pub fn count_age(&mut self, ms: f32) {
        if let Some(c) = self.count.as_mut() {
            c.since = crate::ui::anim::now().checked_sub(std::time::Duration::from_secs_f32(ms / 1000.0)).unwrap_or(c.since);
        }
    }

    /// Whether the screen is live now: the overlay's window lets the mouse through and holds
    /// no keyboard, and only `count_hot` takes a click.
    pub fn count_live(&self) -> bool {
        self.count.as_ref().map(|c| c.phase == Phase::Go).unwrap_or(false)
    }

    /// How much of the overlay's own picture (the frozen screen, its dimming, the frame, the
    /// marks) shows, 0 to 1: its window is that solid. 1 when nothing counts.
    pub fn count_veil(&self) -> f32 {
        self.count.as_ref().map(|c| c.vals().dim).unwrap_or(1.0)
    }

    /// One step of the countdown; the system's window asks every frame and does what it says.
    pub fn count_tick(&mut self) -> Step {
        let Some(c) = self.count.as_mut() else { return Step::Idle };
        let t = c.ms();
        match c.phase {
            Phase::Go if t >= c.total() => match c.src {
                Btn::Record => Step::Start(Action::Record),
                Btn::Gif => Step::Start(Action::Gif),
                _ => Step::Shoot,
            },
            Phase::Go => Step::Run,
            _ if t >= c.back_len() => {
                self.count = None;
                self.mouse_back();
                Step::Done
            }
            _ => Step::Run,
        }
    }

    /// The menu is back: what the pointer means on it is worked out afresh.
    fn mouse_back(&mut self) {
        if self.ring_live() {
            let (x, y) = self.mouse;
            self.ring_moved(x, y);
        }
        self.inval = Some(self.bounds());
        self.refresh();
    }

    /// The screen was taken again at zero: the same area is on the new picture, with the marks
    /// drawn before, and the menu grows back. False when the picture is not the overlay's size
    /// (a screen came or went meanwhile): the system then closes the capture.
    pub fn count_shot(&mut self, shot: Shot) -> bool {
        if !self.retake(shot) {
            return false;
        }
        if let Some(c) = self.count.as_mut() {
            c.phase = Phase::Back;
            c.since = crate::ui::anim::now();
            c.hover = false;
            c.hov = Glide::at(0.0);
        }
        true
    }

    /// A new picture of the screen under the same area and the same marks ("now" under Delay
    /// capture, and the end of a countdown).
    pub fn retake(&mut self, shot: Shot) -> bool {
        if shot.w != self.shot.w || shot.h != self.shot.h || shot.px.len() != self.shot.px.len() {
            return false;
        }
        self.shot = shot;
        // (what was read or blurred from the old picture's glass is of the old picture)
        self.drop_words();
        *self.bar_under.borrow_mut() = None;
        if let Some(r) = self.ring.as_ref() {
            r.forget_glass();
        }
        self.warned = None;
        self.inval = Some(self.bounds());
        true
    }

    /// The pointer is at (x, y), in the overlay's pixels (asked for every frame while the
    /// screen is live: the countdown's window gets no moves of its own while clicks pass).
    pub fn count_point(&mut self, x: i32, y: i32) {
        let on = self.count_hot().map(|r| r.has(x, y)).unwrap_or(false);
        let anim = self.animate;
        if let Some(c) = self.count.as_mut() {
            if c.hover != on {
                c.hover = on;
                c.hov.go(if on { 1.0 } else { 0.0 }, 0.11, anim && !c.reduced);
            }
        }
    }

    /// A click at (x, y): on the countdown it cancels, and the menu grows back over the old
    /// picture. True when it did.
    pub fn count_click(&mut self, x: i32, y: i32) -> bool {
        if !self.count_hot().map(|r| r.has(x, y)).unwrap_or(false) {
            return false;
        }
        self.count_cancel()
    }

    pub fn count_cancel(&mut self) -> bool {
        let Some(c) = self.count.as_mut().filter(|c| c.phase == Phase::Go) else { return false };
        let v = c.vals();
        (c.p0, c.g0, c.rem0, c.dim0) = (v.p, v.g, v.rem * v.arc_in, v.dim);
        c.phase = Phase::Cancel;
        c.since = crate::ui::anim::now();
        c.hover = false;
        c.hov = Glide::at(0.0);
        self.inval = Some(self.bounds());
        true
    }

    /// Where a click cancels: the countdown's shape and 6 units round it. None while nothing
    /// counts, and once it has all but vanished before the shot.
    pub fn count_hot(&self) -> Option<R> {
        let c = self.count.as_ref().filter(|c| c.phase == Phase::Go)?;
        let v = c.vals();
        if v.vis <= 0.5 {
            return None;
        }
        let (cx, cy, w, h, _, _) = c.shape(&v);
        let m = 6.0 * c.sc;
        Some(R { l: (cx - w / 2.0 - m).floor() as i32, t: (cy - h / 2.0 - m).floor() as i32, r: (cx + w / 2.0 + m).ceil() as i32, b: (cy + h / 2.0 + m).ceil() as i32 })
    }

    /// The picture of the countdown's shape (and of the menu while it shrinks into it or grows
    /// back): where it lies now, in the overlay's pixels. It changes size twice at most: large
    /// while the menu moves, small while it only counts.
    pub fn count_pane(&self) -> Option<R> {
        let c = self.count.as_ref()?;
        let v = c.vals();
        let sc = c.sc;
        let (hx, hy) = c.home();
        let (cx, cy) = (mix(hx, c.q.0, v.g), mix(hy, c.q.1, v.g));
        let (half_w, half_h) = if c.morphing(&v) {
            match &c.menu {
                Menu::Ring { a1, .. } => {
                    let h = (a1 * 1.12 + 26.0) * sc;
                    (h, h)
                }
                Menu::Bar { rect, .. } => (rect.w() as f32 / 2.0 + 44.0 * sc, rect.h() as f32 / 2.0 + 44.0 * sc),
            }
        } else {
            let (tw, th, _) = target(c.style, c.bar());
            ((tw / 2.0 + 36.0) * sc, (th / 2.0 + 36.0) * sc)
        };
        let (hw, hh) = (half_w.ceil() as i32, half_h.ceil() as i32);
        let (x, y) = (cx.round() as i32, cy.round() as i32);
        Some(R { l: x - hw, t: y - hh, r: x + hw, b: y + hh })
    }

    /// The four thin pictures along the area's edges (top, bottom, left, right), in the
    /// overlay's pixels: its outline while the screen is live, and the line that drains
    /// (`Style::Edge`). The mouse goes through all of them.
    pub fn count_strips(&self) -> Option<[R; 4]> {
        let c = self.count.as_ref()?;
        let s = self.sel?;
        let th = (8.0 * c.scale).ceil() as i32;
        Some([
            R { l: s.l - th, t: s.t - th, r: s.r + th, b: s.t + th },
            R { l: s.l - th, t: s.b - th, r: s.r + th, b: s.b + th },
            R { l: s.l - th, t: s.t + th, r: s.l + th, b: s.b - th },
            R { l: s.r - th, t: s.t + th, r: s.r + th, b: s.b - th },
        ])
    }

    /// Draws strip `i` of `count_strips` into `buf` (premultiplied BGRA, the strip's size).
    pub fn count_paint_strip(&self, i: usize, buf: &mut [u8]) {
        buf.fill(0);
        let (Some(c), Some(s), Some(strips)) = (self.count.as_ref(), self.sel, self.count_strips()) else { return };
        let r = strips[i.min(3)];
        if r.w() <= 0 || r.h() <= 0 || buf.len() < (r.w() * r.h() * 4) as usize {
            return;
        }
        let Some(mut pm) = PixmapMut::from_bytes(buf, r.w() as u32, r.h() as u32) else { return };
        let v = c.vals();
        let live = (1.0 - v.dim) * v.vis;
        let (l, t, w, h) = ((s.l - r.l) as f32, (s.t - r.t) as f32, s.w() as f32, s.h() as f32);
        let one = c.scale.round().max(1.0);
        if c.style != Style::Edge {
            // (a quiet outline, so that the area is still seen on the live screen)
            box_run(&mut pm, l, t, w, h, one, ACCENT, (255.0 * 0.55 * live) as u8, 0.0, 1.0);
            return;
        }
        let counting = c.phase != Phase::Back;
        if !counting {
            return;
        }
        box_run(&mut pm, l, t, w, h, one, RED, (255.0 * 0.28 * live) as u8, 0.0, 1.0);
        let shown = v.rem * v.arc_in;
        if shown > 0.0005 {
            // (it starts at the tab's corner and drains from there, clockwise)
            let per = 2.0 * (w + h);
            let start = [0.0, w, w + h, 2.0 * w + h][c.corner.min(3)] / per.max(1.0);
            let from = start + (1.0 - v.rem);
            let wd = (1.5 * c.scale).round().max(1.0);
            box_run(&mut pm, l - 1.5 * c.scale, t - 1.5 * c.scale, w + 3.0 * c.scale, h + 3.0 * c.scale, wd + 3.0 * c.scale - 1.5 * c.scale, RED, (255.0 * 0.22 * v.vis) as u8, from, shown);
            box_run(&mut pm, l, t, w, h, wd, RED, (255.0 * v.vis) as u8, from, shown);
        }
    }

    /// What a recording that follows the countdown starts from: the small shape as it stands
    /// at zero (`Handoff`), with (ox, oy) the overlay's place on the screen.
    pub fn count_handoff(&self) -> Option<Handoff> {
        let c = self.count.as_ref()?;
        let mut v = c.vals();
        (v.p, v.g) = (1.0, if c.style == Style::Edge { 1.0 } else { 0.0 });
        let (cx, cy, w, h, r, _) = c.shape(&v);
        let sc = c.sc;
        let (w, h, r) = (w / sc, h / sc, r / sc);
        // (the last red: where the line ran out, or the core itself)
        let (red, red_r) = match c.style {
            Style::Bang => ((0.0, 0.0), 8.0),
            Style::Follow if c.bar() => ((r - w / 2.0, -h / 2.0), 1.5),
            Style::Follow => ((0.0, -h / 2.0), 1.5),
            Style::Edge => ((0.0, 0.0), 1.5),
        };
        Some(Handoff { x: self.shot.x + cx.round() as i32, y: self.shot.y + cy.round() as i32, w, h, r, scale: sc, red, red_r, reduced: c.reduced })
    }

    /// Draws the countdown into `buf` (premultiplied BGRA, the size of `count_pane`).
    pub fn count_paint(&self, buf: &mut [u8]) {
        buf.fill(0);
        let (Some(c), Some(pane)) = (self.count.as_ref(), self.count_pane()) else { return };
        if pane.w() <= 0 || pane.h() <= 0 || buf.len() < (pane.w() * pane.h() * 4) as usize {
            return;
        }
        let Some(mut pm) = PixmapMut::from_bytes(buf, pane.w() as u32, pane.h() as u32) else { return };
        let pm = &mut pm;
        let v = c.vals();
        if v.vis <= 0.004 {
            return;
        }
        let sc = c.sc;
        let (ox, oy) = (pane.l as f32, pane.t as f32);
        let (edge, bar, bang) = (c.style == Style::Edge, c.bar(), c.style == Style::Bang);
        let (sx, sy, w, h, r, e) = c.shape(&v);
        let (cx, cy) = (sx - ox, sy - oy);
        let hov = c.hov.val();
        let counting = c.phase != Phase::Back;
        let small = true;
        // (the plate is as solid as the frozen picture is gone: over a live screen there is
        // no glass)
        let tint = (168.0 + 72.0 * (1.0 - v.dim)) as u8;
        let vis = v.vis;
        // Where the command's own icon stands in the capsule, and the number beside it.
        let capsule = bar && !edge;
        let mut ix = cx;
        match &c.menu {
            Menu::Ring { one, hub, b0, b1, a0, a1, ra0, ra1, acts, tools, sa, sb, .. } => {
                // The iris: one radius closes, and the bands are held inside it.
                let back = eio(c01(v.t / 300.0));
                let (a0, a1) = if c.phase == Phase::Go { (mix(*a0, *ra0, back), mix(*a1, *ra1, back)) } else { (*ra0, *ra1) };
                let rsm = target(c.style, false).0 / 2.0;
                let rout = mix(a1, rsm, e);
                let os = (rout / a1).max(1.0);
                let rad = |x: f32| x.min(rout) * os;
                let (hub_r, rb0, rb1, ra0n, ra1n) = (rad(*hub), rad(*b0), rad(*b1), rad(a0), rad(a1));
                let twist = if c.reduced { 0.0 } else { 14.0 * e };
                let fade = 1.0 - c01(v.p * 1.02 - 0.02);
                let band = |pm: &mut PixmapMut, r0: f32, r1: f32| {
                    let th = r1 - r0;
                    if th < 0.5 {
                        return;
                    }
                    let k = c01(th / 6.0) * vis;
                    // (one soft ring of shadow under it, gone with the band: more of them were
                    // most of a frame at the larger sizes)
                    stroke_circle(pm, cx, cy + 5.0 * sc, (r0 + r1) / 2.0 * sc, (th + 10.0) * sc, 0x000000, (22.0 * k * c01(th / 20.0)) as u8);
                    if let Some(path) = radial::band_path(cx, cy, r0 * sc, r1 * sc, -90.0, 270.0) {
                        pm.fill_path(&path, &paint(glass_rgb(), (tint as f32 * k) as u8), tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                    }
                    stroke_circle(pm, cx, cy, r1 * sc - 0.5, 1.0, layer(), (la(38) as f32 * k) as u8);
                    stroke_circle(pm, cx, cy, r0 * sc + 0.5, 1.0, layer(), (la(38) as f32 * k) as u8);
                };
                if hub_r < ra1n - 0.5 {
                    band(pm, ra0n, ra1n);
                    if *one {
                        band(pm, rb0, rb1);
                    }
                    let glyph = |pm: &mut PixmapMut, icon: Icon, deg: f32, r0: f32, r1: f32, base: f32, rgb: u32, turn: bool| {
                        let th = r1 - r0;
                        let k = c01((th - 16.0) / 24.0);
                        let a = (deg - twist).to_radians();
                        let mid = (r0 + r1) / 2.0;
                        let size = 20.0 * sc * (0.55 + 0.45 * k) * base;
                        icon_a(pm, icon, cx + a.cos() * mid * sc, cy + a.sin() * mid * sc, size, rgb, k * vis, if turn { radial::icon_turn(icon, deg - twist) } else { 0.0 });
                    };
                    for (b, deg) in acts {
                        let Some(icon) = cmd_icon(*b) else { continue };
                        let rgb = match b {
                            Btn::Delay | Btn::Record | Btn::Gif => VIDEO,
                            Btn::Close => muted(),
                            Btn::Undo if !self.can_undo() => dimmed(),
                            _ => ink(),
                        };
                        let icon = if *b == Btn::Private && self.private_hidden() { Icon::Eye } else { icon };
                        glyph(pm, icon, *deg, ra0n, ra1n, *sa, rgb, false);
                    }
                    for (icon, deg) in tools {
                        glyph(pm, *icon, *deg, rb0, rb1, *sb, ink(), true);
                    }
                }
                let _ = fade;
                plate(pm, cx, cy, w, h, r, sc, tint.max(175), c01(e), vis);
            }
            Menu::Bar { rect, items, seps, vertical } => {
                plate(pm, cx, cy, w, h, r, sc, tint, c01(e), vis);
                let (hx, hy) = c.home();
                let (gx, gy) = (sx - hx, sy - hy);
                let others = (1.0 - c01(v.p / 0.5)) * vis;
                for sp in seps {
                    let k = 1.0 - e;
                    if others <= 0.02 {
                        break;
                    }
                    let a = (la(26) as f32 * others) as u8;
                    if *vertical {
                        let y = hy + (*sp as f32 - hy) * k + gy - oy;
                        fill_rect(pm, cx - w / 2.0 + 11.0 * sc, y, (w - 22.0 * sc).max(0.0), 1.0, layer(), a);
                    } else {
                        let x = hx + (*sp as f32 - hx) * k + gx - ox;
                        fill_rect(pm, x, cy - h / 2.0 + 11.0 * sc, 1.0, (h - 22.0 * sc).max(0.0), layer(), a);
                    }
                }
                let _ = rect;
                ix = cx - 13.0 * sc * c01(e) + (1.0 - c01(e)) * 0.0;
                for (b, br) in items {
                    let (mx, my) = ((br.l + br.r) as f32 / 2.0, (br.t + br.b) as f32 / 2.0);
                    let me = *b == c.src;
                    let (icon, rgb, turn) = match b {
                        Btn::Tool(t) => (t.var(self.vars[t.idx()]).0, if *t == self.tool { tool_ink() } else { ink() }, 0.0),
                        Btn::More => continue,
                        _ => match cmd_icon(*b) {
                            Some(i) => (if *b == Btn::Private && self.private_hidden() { Icon::Eye } else { i }, match b {
                                Btn::Delay | Btn::Record | Btn::Gif => VIDEO,
                                Btn::Close => muted(),
                                Btn::Undo if !self.can_undo() => dimmed(),
                                _ => ink(),
                            }, 0.0),
                            None => continue,
                        },
                    };
                    if me && capsule {
                        // (the command that counts: it goes to the capsule's left and stays)
                        let x = mix(mx + gx - ox, cx - 13.0 * sc, c01(e));
                        let y = mix(my + gy - oy, cy, c01(e));
                        ix = x;
                        icon_a(pm, icon, x, y, 20.0 * sc * mix(1.0, 0.85, c01(e)), rgb, (1.0 - hov) * vis, turn);
                    } else {
                        let k = 1.0 - e;
                        icon_a(pm, icon, hx + (mx - hx) * k + gx - ox, hy + (my - hy) * k + gy - oy, 20.0 * sc, rgb, others, turn);
                    }
                }
            }
        }
        if !small {
            return;
        }
        // Big bang: the squeezed lines, the frame they cannot pass, the red in the core.
        let (mut w, mut h, mut r) = (w, h, r);
        if bang {
            let b = bang_vals(v.t, v.total, c.phase == Phase::Go, bar, c.hub());
            let (w0, h0) = (w, h);
            w += b.bump * if bar { 2.0 } else { 1.0 } * sc;
            h += b.bump * if bar { 0.4 } else { 1.0 } * sc;
            r += b.bump * if bar { 0.2 } else { 0.5 } * sc;
            let kb = c01((v.p - 0.75) / 0.25)
                * vis
                * match c.phase {
                    Phase::Go => 1.0,
                    Phase::Cancel => c01(1.0 - v.t / 150.0),
                    Phase::Back => 0.0,
                };
            if kb > 0.004 {
                let (x, y) = (cx - w / 2.0, cy - h / 2.0);
                // (the core itself: dense and red, hotter with every kick)
                let heat = kb * (0.5 + 0.5 * b.heat);
                fill_rrect(pm, x, y, w, h, r, RED, (255.0 * 0.2 * heat) as u8);
                for (inset, f) in [(0.75, 0.5), (2.25, 0.3), (4.0, 0.17), (6.0, 0.08)] {
                    let d = inset * sc;
                    outline(pm, x + d, y + d, w - 2.0 * d, h - 2.0 * d, r - d, 1.5 * sc, RED, f * heat);
                }
                for (i, f) in [0.8, 0.5, 0.28].into_iter().enumerate() {
                    let o = b.off[i] * sc;
                    outline(pm, x - o, y - o, w + 2.0 * o, h + 2.0 * o, r + o, 4.5 * sc, RED, kb * f * 0.2);
                    outline(pm, x - o, y - o, w + 2.0 * o, h + 2.0 * o, r + o, (1.25 * sc).max(1.0), RED, kb * f);
                }
                let o = (b.max + 1.5) * sc;
                outline(pm, cx - w0 / 2.0 - o, cy - h0 / 2.0 - o, w0 + 2.0 * o, h0 + 2.0 * o, r + o, 1.0, if b.hit > 0.05 { RED } else { layer() }, kb * (0.5 + 0.5 * b.hit) * if b.hit > 0.05 { 1.0 } else { la(60) as f32 / 255.0 });
            }
        }
        let (x, y) = (cx - w / 2.0, cy - h / 2.0);
        // The red line round the shape that drains (not the edge line: the area's own drains).
        let shown = v.rem * v.arc_in;
        if !edge && counting && shown > 0.0005 {
            let a = c01((v.p - 0.35) / 0.3) * vis;
            let d = 0.75 * sc;
            let pts = round_points(x + d, y + d, w - 2.0 * d, h - 2.0 * d, (r - d).max(0.0));
            if let Some(path) = part_path(&pts, 1.0 - v.rem, shown) {
                stroke_path(pm, &path, 4.5 * sc, RED, a * 0.22);
                stroke_path(pm, &path, (1.5 * sc).max(1.0), RED, a);
            }
        }
        // A ripple as it goes before the shot, and a shock line as Big bang bursts back.
        let rip = if (0.0..1.0).contains(&v.rip) {
            Some((eo(v.rip) * 9.0, (1.0 - v.rip) * 0.55))
        } else if (0.0..1.0).contains(&v.rip2) {
            Some((eo(v.rip2) * if bar { 30.0 } else { 118.0 }, (1.0 - v.rip2) * 0.4))
        } else {
            None
        };
        if let Some((d, a)) = rip {
            let d = d * sc;
            outline(pm, x - d, y - d, w + 2.0 * d, h + 2.0 * d, r + d, 1.0, RED, a * if v.rip >= 0.0 { 1.0 } else { vis });
        }
        // The seconds: each new one slides up into place as the one before leaves.
        let nx = if capsule { ix + 24.0 * sc } else { cx };
        let n_op = c01((v.p - 0.6) / 0.3) * v.num * vis * if capsule { 1.0 } else { 1.0 - hov };
        if counting && n_op > 0.02 {
            let left = (v.total - v.t).max(0.0);
            let n = ((left / 1000.0).ceil() as u8).clamp(1, c.secs);
            // (how long this number has shown)
            let dt = if c.phase == Phase::Go { v.t - (v.total - n as f32 * 1000.0) } else { 1000.0 };
            let k = if c.reduced { 1.0 } else { eo(c01(dt / 170.0)) };
            number(pm, n, nx, cy + 7.0 * sc * (1.0 - k), sc, ink(), n_op * k);
            if k < 1.0 && n < c.secs {
                number(pm, n + 1, nx, cy - 7.0 * sc * c01(dt / 170.0), sc, ink(), n_op * (1.0 - c01(dt / 170.0)));
            }
        }
        // The red cross under the pointer: a click cancels.
        let (tw2, th2, tr2) = if edge { (22.0, 14.0, 4.5) } else if capsule { (20.0, 20.0, 10.0) } else { (26.0, 26.0, 13.0) };
        cross_tile(pm, if capsule { ix } else { cx }, cy, tw2, th2, tr2, sc, hov, if c.phase == Phase::Go { vis } else { 1.0 });
        // A check as the menu comes back with the new picture.
        if v.chk > 0.02 {
            icon_a(pm, Icon::Check, nx, cy, 14.0 * sc, ink(), v.chk * vis, 0.0);
        }
    }
}
