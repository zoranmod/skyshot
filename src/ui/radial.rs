//! The round menu (Settings > Capture): once an area is chosen, the commands lie in a ring of
//! glass around the pointer instead of on the toolbar. Moving towards a command lights it, a
//! click (or letting go of the button) runs it. A drawing tool opens one more ring outward, with
//! its variants, the colours and the size. Two layouts: one ring, with the drawing tools in an
//! inner band; or two, where "Mark up" opens an arc of the tools outside the commands.
//!
//! The part of the ring towards the pointer is solid; the far side goes see-through, so that
//! what is under it still shows. Right-click opens the ring again; pressing on the selection's
//! edges or dragging it puts the ring aside until the button is let go.
//!
//! This is a part of the overlay (a child module: it reaches the overlay's own fields).

use super::*;
use crate::ui::anim::{ease_out, Glide};
use std::time::Instant;

/// "Mark up", on the ring of two: it opens the arc of drawing tools. (`Tool::None` is no tool
/// the toolbar shows, so it can stand for it.)
pub const MARKUP: Btn = Btn::Tool(Tool::None);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// One ring: the commands outside, the drawing tools in a band inside it.
    One,
    /// Two rings: "Mark up" among the commands opens an arc of the drawing tools outside them.
    Two,
}

/// The round menu chosen in Settings, if any.
pub fn chosen() -> Option<Kind> {
    match crate::config::get().capture_menu {
        1 => Some(Kind::One),
        2 => Some(Kind::Two),
        _ => None,
    }
}

/// The rings' radii, in units: the hub, the band of commands (a), the band or arc of tools (b);
/// and how many degrees each tool takes.
struct Geo {
    hub: f32,
    a0: f32,
    a1: f32,
    b0: f32,
    b1: f32,
    tstep: f32,
}

fn geo(k: Kind) -> Geo {
    match k {
        Kind::Two => Geo { hub: 46.0, a0: 88.0, a1: 132.0, b0: 138.0, b1: 182.0, tstep: 17.0 },
        Kind::One => Geo { hub: 42.0, b0: 47.0, b1: 91.0, a0: 96.0, a1: 140.0, tstep: 360.0 / 7.0 },
    }
}

/// The empty middle, in units: closer than this the pointer means nothing (a little less once
/// something is lit, so it does not flicker on the edge).
const DEAD_IN: f32 = 24.0;
const DEAD_OUT: f32 = 18.0;
/// How long the ring takes to draw itself, the whole opening, the tool arc and a ring of options
/// to open, how long the pointer rests on a tool before its options open, and the closing; s.
const SWEEP: f32 = 0.25;
const OPEN: f32 = 0.43;
const SUB: f32 = 0.30;
const DWELL: f32 = 0.25;
const CLOSE: f32 = 0.16;
/// How solid the far side of the ring stays (the owner chose 70 %).
pub const FAR: f32 = 0.7;
/// The ring of options: how far outside the last band it begins, and how thick it is (units).
const OPT_GAP: f32 = 6.0;
const OPT_W: f32 = 40.0;

/// Something the pointer can light: a command, a drawing tool, a part of the ring of options.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slot {
    Act(usize),
    Tool(usize),
    Opt(usize),
}

/// The ring of options of a tool (or of the selected mark): its parts, each with where it
/// begins and ends (degrees), and where the ring is centred.
#[derive(Clone)]
pub struct Opts {
    pub tool: Tool,
    /// What of the colours and the size applies (as `Tool::style`).
    pub style: u8,
    /// The tool it belongs to, as its place among `Tool::ALL` (None: the selected mark's).
    pub parent: Option<usize>,
    pub segs: Vec<(Btn, f32, f32)>,
    /// Its middle (degrees) and the angle it unfolds from.
    pub mid: f32,
    pub from: f32,
    pub span: f32,
    since: Option<Instant>,
}

pub struct Ring {
    pub kind: Kind,
    /// The centre, in the overlay's pixels.
    pub cx: i32,
    pub cy: i32,
    /// The commands, clockwise from the top.
    pub acts: Vec<Btn>,
    pub hover: Option<Slot>,
    pub opts: Option<Opts>,
    /// Since when it opens (None: it is there at once) and since when it closes.
    since: Option<Instant>,
    closing: Option<Instant>,
    /// The arc of tools (two rings), 0 shut to 1 open.
    sub: Glide,
    /// The highlight on the band of commands and on the tools: its angle and how much it shows.
    wedge: Glide,
    wedge_on: Glide,
    twedge: Glide,
    twedge_on: Glide,
    /// How strongly the far side goes see-through, 0 to 1.
    focus: Glide,
    /// The pointer, seen from the centre: its angle (degrees) and distance (units).
    pub ang: f32,
    pub dist: f32,
    /// The pointer has moved since the ring opened (a ring moved in from the screen's edge
    /// waits for this, so the place it was opened from lights nothing).
    armed: bool,
    origin: (i32, i32),
    /// The keyboard leads: the pointer is not heard until it moves on.
    pub kb: bool,
    /// The button went down on the ring; the size's arc is being dragged.
    pub pressed: bool,
    pub sliding: bool,
    /// A tool the pointer rests on, and since when (its options open after `DWELL`).
    dwell: Option<(usize, Instant)>,
}

/// The shortest turn from `a` to `b`, in degrees (-180 to 180).
fn turn(a: f32, b: f32) -> f32 {
    (b - a + 540.0).rem_euclid(360.0) - 180.0
}

/// A damped spring as an easing, for what pops into place (about 11 % past it).
fn pop(x: f32) -> f32 {
    if x >= 1.0 {
        return 1.0;
    }
    let x = x.max(0.0);
    let (a, b) = (7.0f32, 10.0f32);
    1.0 - (-a * x).exp() * ((b * x).cos() + a / b * (b * x).sin())
}

/// Points along a circle from `a0` to `a1` (degrees), at least one every 4 degrees.
fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() / 4.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A part of a ring between the radii r0 and r1 and the angles a0 and a1 (degrees); a whole
/// ring when it goes all the way round. (The inner edge runs back the other way, so it is a
/// hole for the usual fill.)
fn band_path(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    if a1 - a0 >= 359.9 {
        pb.push_circle(cx, cy, r1);
        let inner = arc_pts(cx, cy, r0, 360.0, 0.0);
        pb.move_to(inner[0].0, inner[0].1);
        for p in &inner[1..] {
            pb.line_to(p.0, p.1);
        }
        pb.close();
    } else {
        let outer = arc_pts(cx, cy, r1, a0, a1);
        let inner = arc_pts(cx, cy, r0, a1, a0);
        pb.move_to(outer[0].0, outer[0].1);
        for p in outer[1..].iter().chain(&inner) {
            pb.line_to(p.0, p.1);
        }
        pb.close();
    }
    pb.finish()
}

/// A rounded tile of a ring: from r0 to r1 and from a0 to a1 (degrees), with corners of radius
/// `c` and a gap of `gap` on each side that keeps its width outwards.
fn tile_path(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32, gap: f32, c: f32) -> Option<tiny_skia::Path> {
    let h = gap / 2.0;
    // (the side edges are straight lines `h` off the radii at a0 and a1; the corners are cut
    // where they meet the arcs, then rounded with a few points)
    let side = |a: f32, off: f32, r: f32| {
        let ar = a.to_radians();
        let l = (r * r - off * off).max(0.0).sqrt();
        (cx + l * ar.cos() - off * ar.sin(), cy + l * ar.sin() + off * ar.cos())
    };
    let ang_at = |r: f32| ((h + c) / r).clamp(-1.0, 1.0).asin().to_degrees();
    let (p1, p0) = (ang_at(r1 - c), ang_at(r0 + c));
    if a1 - a0 <= 2.0 * p1.max(p0) {
        return band_path(cx, cy, r0, r1, a0, a1);
    }
    let mut pts: Vec<(f32, f32)> = Vec::new();
    // outer arc
    pts.extend(arc_pts(cx, cy, r1, a0 + p1, a1 - p1));
    // corner to the side at a1, down the side, corner to the inner arc
    pts.push(side(a1, -h, r1 - c * 0.3));
    pts.push(side(a1, -h, r0 + c * 0.3));
    // inner arc, backwards
    pts.extend(arc_pts(cx, cy, r0, a1 - p0, a0 + p0));
    pts.push(side(a0, h, r0 + c * 0.3));
    pts.push(side(a0, h, r1 - c * 0.3));
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        pb.line_to(p.0, p.1);
    }
    pb.close();
    pb.finish()
}

/// A fast angle (degrees, -180 to 180) of the point (x, y) from the origin: within a few
/// hundredths of a degree, cheap enough for every pixel of the ring.
fn fast_angle(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let (mn, mx) = (ax.min(ay), ax.max(ay));
    if mx == 0.0 {
        return 0.0;
    }
    let a = mn / mx;
    let s = a * a;
    let mut r = ((-0.046_496_475 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    if ay > ax {
        r = std::f32::consts::FRAC_PI_2 - r;
    }
    if x < 0.0 {
        r = std::f32::consts::PI - r;
    }
    if y < 0.0 {
        r = -r;
    }
    r.to_degrees()
}

impl Ring {
    fn g(&self) -> Geo {
        geo(self.kind)
    }

    /// Where command `i` sits (degrees; -90 is the top).
    pub fn act_angle(&self, i: usize) -> f32 {
        -90.0 + i as f32 * 360.0 / self.acts.len().max(1) as f32
    }

    fn markup(&self) -> Option<usize> {
        self.acts.iter().position(|b| *b == MARKUP)
    }

    /// Where tool `k` sits: round the inner band, or on the arc beside "Mark up".
    pub fn tool_angle(&self, k: usize) -> f32 {
        let g = self.g();
        match self.kind {
            Kind::One => -90.0 + k as f32 * g.tstep,
            Kind::Two => self.markup().map(|m| self.act_angle(m)).unwrap_or(-90.0) + (k as f32 - 3.0) * g.tstep,
        }
    }

    /// How far round the arc of tools reaches (two rings), in degrees.
    fn tool_span(&self) -> f32 {
        Tool::ALL.len() as f32 * self.g().tstep
    }

    /// Whether the arc of tools stands open (two rings): "Mark up", a tool or an option is lit.
    fn tools_up(&self) -> bool {
        self.kind == Kind::Two && (matches!(self.hover, Some(Slot::Tool(_)) | Some(Slot::Opt(_))) || (self.hover.is_some() && self.hover == self.markup().map(Slot::Act)))
    }

    /// The radii of the ring of options (units).
    fn opt_radii(&self) -> (f32, f32) {
        let g = self.g();
        let c0 = if self.kind == Kind::Two { g.b1 } else { g.a1 } + OPT_GAP;
        (c0, c0 + OPT_W)
    }

    /// How far out anything of it reaches now (units).
    fn reach(&self) -> f32 {
        let g = self.g();
        if self.opts.is_some() {
            self.opt_radii().1
        } else if self.kind == Kind::Two && self.sub.val() > 0.0 {
            g.b1
        } else {
            g.a1
        }
    }

    /// How far the opening has come, in seconds (all of it when it is not animated).
    fn opened(&self) -> f32 {
        self.since.map(|s| s.elapsed().as_secs_f32()).unwrap_or(OPEN + 1.0)
    }

    /// Whether anything of it is still moving.
    pub fn busy(&self) -> bool {
        self.opened() < OPEN + 0.05
            || self.closing.is_some()
            || [&self.sub, &self.wedge, &self.wedge_on, &self.twedge, &self.twedge_on, &self.focus].iter().any(|g| g.busy())
            || self.opts.as_ref().and_then(|o| o.since).map(|s| s.elapsed().as_secs_f32() < SUB + 0.05).unwrap_or(false)
            || self.dwell.is_some()
    }

    /// Whether the point (units from the centre, angle in degrees) lies on the ring.
    fn has(&self, d: f32, ang: f32) -> bool {
        let g = self.g();
        if d <= g.a1 + 10.0 {
            return true;
        }
        if self.kind == Kind::Two && self.sub.val() > 0.5 && d <= g.b1 + 10.0 {
            let m = self.markup().map(|m| self.act_angle(m)).unwrap_or(-90.0);
            if turn(m, ang).abs() <= self.tool_span() / 2.0 + 6.0 {
                return true;
            }
        }
        if let Some(o) = &self.opts {
            let (_, c1) = self.opt_radii();
            if d <= c1 + 10.0 && turn(o.mid, ang).abs() <= o.span / 2.0 + 6.0 {
                return true;
            }
        }
        false
    }
}

/// A short name and a line under it, for the hub.
fn act_words(b: Btn, hidden_private: bool) -> (&'static str, &'static str) {
    match b {
        Btn::Copy => ("Copy", "to the clipboard"),
        Btn::Save => ("Save", "to a file"),
        Btn::Pin => ("Pin", "above the windows"),
        Btn::Pdf => ("PDF", "save as PDF"),
        Btn::Print => ("Print", "to a printer"),
        MARKUP => ("Mark up", "7 tools"),
        Btn::Undo => ("Undo", "the last change"),
        Btn::Ocr => ("Copy text", "read the text"),
        Btn::Private if hidden_private => ("Show details", "hidden before"),
        Btn::Private => ("Hide private", "details"),
        Btn::Scroll => ("Whole page", "scrolling"),
        Btn::Record => ("Record video", "this area"),
        Btn::Gif => ("Record GIF", "this area"),
        Btn::Close => ("Close", "Esc"),
        _ => ("", ""),
    }
}

fn tool_words(t: Tool) -> (&'static str, &'static str) {
    match t {
        Tool::Arrow => ("Arrow", "drag to draw"),
        Tool::Shape => ("Shapes", "drag to draw"),
        Tool::Pen => ("Pen", "draw by hand"),
        Tool::Text => ("Text", "click to type"),
        Tool::Step => ("Numbered step", "click to place"),
        Tool::Hide => ("Blur", "drag to hide"),
        Tool::Focus => ("Spotlight", "drag to show"),
        Tool::None => ("", ""),
    }
}

const COLOR_NAMES: [&str; 5] = ["Red", "Yellow", "Green", "Blue", "Black"];

/// Whether `b` is one of the commands in red.
fn red(b: Btn) -> bool {
    matches!(b, Btn::Record | Btn::Gif | Btn::Close)
}

impl Overlay {
    /// Whether the round menu takes the toolbar's place now (not while recording, copying text,
    /// or with words read: those keep their small toolbar).
    pub fn ring_mode(&self) -> bool {
        self.ring_kind.is_some() && !self.video && !self.text && self.words.is_none()
    }

    /// The commands of the ring, clockwise from the top: what goes out first, then editing,
    /// text and privacy, capturing more, and Close last.
    fn ring_acts(&self, kind: Kind) -> Vec<Btn> {
        let mut v = vec![Btn::Copy, Btn::Save, Btn::Pin, Btn::Pdf, Btn::Print];
        if kind == Kind::Two {
            v.push(MARKUP);
        }
        v.extend([Btn::Undo, Btn::Ocr, Btn::Private, Btn::Scroll, Btn::Record, Btn::Gif, Btn::Close]);
        v.retain(|b| match b {
            Btn::Print => PRINTS,
            Btn::Private => crate::ui::private::FINDS,
            Btn::Ocr | Btn::Pin => EXTRAS,
            _ => true,
        });
        v
    }

    /// Opens the ring around (x, y): moved in from the screen's edges as far as it must be.
    pub fn open_ring(&mut self, x: i32, y: i32) {
        let Some(kind) = self.ring_kind else { return };
        if !self.ring_mode() || self.sel.is_none() {
            return;
        }
        let acts = self.ring_acts(kind);
        let g = geo(kind);
        let sc = self.scale;
        let m = self.monitor_of(R { l: x, t: y, r: x + 1, b: y + 1 });
        // How far it reaches each way: the band of commands, and with two rings the arc of tools
        // beside "Mark up" too.
        let mut ring = Ring {
            kind,
            cx: x,
            cy: y,
            acts,
            hover: None,
            opts: None,
            since: (self.animate && !crate::ui::anim::reduced()).then(Instant::now),
            closing: None,
            sub: Glide::at(0.0),
            wedge: Glide::at(0.0),
            wedge_on: Glide::at(0.0),
            twedge: Glide::at(0.0),
            twedge_on: Glide::at(0.0),
            focus: Glide::at(0.0),
            ang: 0.0,
            dist: 0.0,
            armed: true,
            origin: (x, y),
            kb: false,
            pressed: false,
            sliding: false,
            dwell: None,
        };
        let edge = (g.a1 + 12.0) * sc;
        let (mut el, mut et, mut er, mut eb) = (edge, edge, edge, edge);
        if kind == Kind::Two {
            let (from, span) = (ring.tool_angle(0) - g.tstep / 2.0, ring.tool_span());
            for i in 0..=20 {
                let a = (from + span * i as f32 / 20.0).to_radians();
                let (ex, ey) = (a.cos() * (g.b1 + 14.0) * sc, a.sin() * (g.b1 + 14.0) * sc);
                (er, el, eb, et) = (er.max(ex), el.max(-ex), eb.max(ey), et.max(-ey));
            }
        }
        let clampf = |v: f32, lo: f32, hi: f32| if hi < lo { lo } else { v.clamp(lo, hi) };
        ring.cx = clampf(x as f32, m.l as f32 + el, m.r as f32 - er).round() as i32;
        ring.cy = clampf(y as f32, m.t as f32 + et, m.b as f32 - eb).round() as i32;
        // (moved in: the spot it was opened from may lie on a command; nothing lights until the
        // pointer moves)
        ring.armed = (ring.cx - x).abs() < 2 && (ring.cy - y).abs() < 2;
        self.menu = None;
        self.ring = Some(ring);
        self.ring_back = false;
        self.ring_pick(Instant::now());
    }

    /// Opens the ring at (x, y) with the tool in use (or the selected mark) already lit and its
    /// options open: what right-click does once something is being drawn.
    pub fn reopen_ring(&mut self, x: i32, y: i32) {
        self.open_ring(x, y);
        let anim = self.animate && !crate::ui::anim::reduced();
        let want = self.row_want();
        let Some(r) = self.ring.as_mut() else { return };
        if self.tool != Tool::None {
            let k = self.tool.idx();
            r.hover = Some(Slot::Tool(k));
            r.armed = false;
            r.origin = (x, y);
            if r.kind == Kind::Two {
                r.sub.go(1.0, SUB, anim);
            }
            let a = r.tool_angle(k);
            r.twedge = Glide::at(a);
            r.twedge_on.go(1.0, 0.12, anim);
        } else if want.is_none() {
            return;
        }
        if let Some((tool, style)) = want {
            let parent = (tool != Tool::None).then(|| tool.idx());
            self.open_opts(tool, style, parent);
        }
    }

    /// Closes the ring (it fades out when animated).
    pub fn close_ring(&mut self) {
        let anim = self.animate && !crate::ui::anim::reduced();
        if let Some(r) = self.ring.as_mut() {
            if anim {
                if r.closing.is_none() {
                    r.closing = Some(Instant::now());
                }
            } else {
                self.ring = None;
            }
        }
        self.palette = false;
    }

    /// Whether the ring is open and taking the mouse (not fading out).
    pub fn ring_live(&self) -> bool {
        self.ring.as_ref().map(|r| r.closing.is_none()).unwrap_or(false)
    }

    /// Whether (x, y) lies on the open ring.
    pub fn on_ring(&self, x: i32, y: i32) -> bool {
        let Some(r) = self.ring.as_ref().filter(|r| r.closing.is_none()) else { return false };
        let sc = self.scale;
        let (dx, dy) = ((x - r.cx) as f32 / sc, (y - r.cy) as f32 / sc);
        r.has(dx.hypot(dy), dy.atan2(dx).to_degrees())
    }

    /// Opens the ring of options of `tool` (with `style`, as `Tool::style`), beside the tool
    /// `parent` (or at the top, for the selected mark's colours and size).
    fn open_opts(&mut self, tool: Tool, style: u8, parent: Option<usize>) {
        let anim = self.animate && !crate::ui::anim::reduced();
        let sc = self.scale;
        let Some(r) = self.ring.as_ref() else { return };
        let (c0, c1) = r.opt_radii();
        let rm = (c0 + c1) / 2.0;
        let deg = |px: f32| (px / rm).to_degrees();
        let mut parts: Vec<(Option<Btn>, f32)> = Vec::new();
        if tool != Tool::None && tool.count() > 1 {
            for v in 0..tool.count() {
                parts.push((Some(Btn::Var(v)), deg(34.0)));
            }
        }
        if style & 1 != 0 {
            if !parts.is_empty() {
                parts.push((None, deg(10.0)));
            }
            for i in 0..COLORS.len() {
                parts.push((Some(Btn::Color(i)), deg(23.0)));
            }
            parts.push((Some(Btn::Palette), deg(23.0)));
        }
        if style & 2 != 0 {
            if !parts.is_empty() {
                parts.push((None, deg(10.0)));
            }
            parts.push((Some(Btn::Slider), deg(112.0)));
        }
        if parts.is_empty() {
            return;
        }
        let span = parts.iter().map(|p| p.1).sum::<f32>() + deg(12.0);
        let from = parent.map(|k| r.tool_angle(k)).unwrap_or(-90.0);
        // Kept on the screen: turned round the ring as little as it takes.
        let m = self.monitor_of(R { l: r.cx, t: r.cy, r: r.cx + 1, b: r.cy + 1 });
        let (cx, cy) = (r.cx as f32, r.cy as f32);
        let fits = |mid: f32| {
            (0..=8).all(|k| {
                let a = (mid - span / 2.0 + span * k as f32 / 8.0).to_radians();
                let (x, y) = (cx + a.cos() * (c1 + 4.0) * sc, cy + a.sin() * (c1 + 4.0) * sc);
                x >= (m.l + 6) as f32 && y >= (m.t + 6) as f32 && x <= (m.r - 6) as f32 && y <= (m.b - 6) as f32
            })
        };
        let mut mid = from;
        for s in (0..=150).step_by(3) {
            if fits(from + s as f32) {
                mid = from + s as f32;
                break;
            }
            if fits(from - s as f32) {
                mid = from - s as f32;
                break;
            }
        }
        let mut a = mid - span / 2.0 + deg(6.0);
        let mut segs = Vec::new();
        for (b, w) in parts {
            if let Some(b) = b {
                segs.push((b, a, a + w));
            }
            a += w;
        }
        let opts = Opts { tool, style, parent, segs, mid, from, span, since: anim.then(Instant::now) };
        if let Some(r) = self.ring.as_mut() {
            r.opts = Some(opts);
            r.dwell = None;
        }
    }

    /// Works out what the pointer means on the ring, and moves what glides after it.
    fn ring_pick(&mut self, now: Instant) {
        let anim = self.animate && !crate::ui::anim::reduced();
        let sc = self.scale;
        let (mx, my) = self.mouse;
        let want_tool = |t: Tool| t.count() > 1 || t.style() != 0;
        let Some(r) = self.ring.as_mut() else { return };
        if r.closing.is_some() {
            return;
        }
        let g = r.g();
        let (dx, dy) = ((mx - r.cx) as f32 / sc, (my - r.cy) as f32 / sc);
        let (d, ang) = (dx.hypot(dy), dy.atan2(dx).to_degrees());
        if !r.armed && ((mx - r.origin.0).abs() > 3 || (my - r.origin.1).abs() > 3) {
            r.armed = true;
        }
        if r.kb && ((mx - r.origin.0).abs() > 4 || (my - r.origin.1).abs() > 4) {
            r.kb = false;
        }
        if r.armed && !r.kb {
            r.ang = ang;
            r.dist = d;
            let n = r.acts.len().max(1);
            let sec = 360.0 / n as f32;
            let before = r.hover;
            let mut hover = before;
            let mut decided = false;
            // The ring of options first: outside it, within its span.
            if let Some(o) = &r.opts {
                let (c0, _) = r.opt_radii();
                let within = turn(o.mid, ang).abs() <= o.span / 2.0 + 3.0;
                if d > c0 - 3.0 && within {
                    let k = o.segs.iter().position(|(_, a0, a1)| turn(*a0, ang) >= 0.0 && turn(*a1, ang) < 0.0).unwrap_or_else(|| {
                        let mut best = 0;
                        for (i, (_, a0, a1)) in o.segs.iter().enumerate() {
                            if turn((a0 + a1) / 2.0, ang).abs() < turn((o.segs[best].1 + o.segs[best].2) / 2.0, ang).abs() {
                                best = i;
                            }
                        }
                        best
                    });
                    hover = Some(Slot::Opt(k));
                    decided = true;
                } else if within && matches!(before, Some(Slot::Opt(_)) | Some(Slot::Tool(_))) && d > (g.b0 + g.b1) / 2.0 + 2.0 && d < c0 - 3.0 {
                    // (on the way out from the tool to its options, under them: across the
                    // neighbouring tools, or the commands of one ring, nothing changes)
                    decided = true;
                }
            }
            if !decided {
                let dead = if before.is_some() { DEAD_OUT } else { DEAD_IN };
                if d < dead {
                    hover = None;
                } else {
                    let mut i = ((ang + 90.0) / sec).round().rem_euclid(n as f32) as usize % n;
                    if let Some(Slot::Act(h)) = before {
                        if turn(r.act_angle(h), ang).abs() < sec / 2.0 + 2.5 {
                            i = h;
                        }
                    }
                    match r.kind {
                        Kind::One => {
                            let bias = match before {
                                Some(Slot::Tool(_)) => 3.0,
                                Some(Slot::Act(_)) => -3.0,
                                _ => 0.0,
                            };
                            if d < (g.b1 + g.a0) / 2.0 + bias {
                                let nt = Tool::ALL.len();
                                let mut k = ((ang + 90.0) / g.tstep).round().rem_euclid(nt as f32) as usize % nt;
                                if let Some(Slot::Tool(h)) = before {
                                    if turn(r.tool_angle(h), ang).abs() < g.tstep / 2.0 + 3.0 {
                                        k = h;
                                    }
                                }
                                hover = Some(Slot::Tool(k));
                            } else {
                                hover = Some(Slot::Act(i));
                            }
                        }
                        Kind::Two => {
                            let mk = r.markup();
                            let mid = mk.map(|m| r.act_angle(m)).unwrap_or(-90.0);
                            let rel = turn(mid, ang);
                            let in_span = rel.abs() <= r.tool_span() / 2.0 + 5.0;
                            let up = matches!(before, Some(Slot::Tool(_)) | Some(Slot::Opt(_))) || (before.is_some() && before == mk.map(Slot::Act));
                            if up && d > g.b0 - 3.0 && in_span {
                                let nt = Tool::ALL.len();
                                let mut k = (((rel + r.tool_span() / 2.0) / g.tstep).floor().max(0.0) as usize).min(nt - 1);
                                if let Some(Slot::Tool(h)) = before {
                                    if (rel - (h as f32 - 3.0) * g.tstep).abs() < g.tstep / 2.0 + 1.5 {
                                        k = h;
                                    }
                                }
                                hover = Some(Slot::Tool(k));
                            } else if up && Some(i) != mk && d > g.a0 + 12.0 && in_span {
                                // On the way from "Mark up" to a tool at the end of the arc the
                                // pointer cuts across a neighbour: it waits a moment before the
                                // neighbour takes over and the arc shuts.
                                match r.dwell {
                                    Some((di, at)) if di == 1000 + i && at.elapsed().as_secs_f32() >= 0.13 => hover = Some(Slot::Act(i)),
                                    Some((di, _)) if di == 1000 + i => {}
                                    _ => r.dwell = Some((1000 + i, now)),
                                }
                            } else {
                                hover = Some(Slot::Act(i));
                            }
                        }
                    }
                }
            }
            r.hover = hover;
        }
        // A tool the pointer rests on opens its options after a moment.
        match r.hover {
            Some(Slot::Tool(k)) if want_tool(Tool::ALL[k]) && r.opts.as_ref().map(|o| o.parent != Some(k)).unwrap_or(true) => {
                if !matches!(r.dwell, Some((dk, _)) if dk == k) {
                    r.dwell = Some((k, now));
                }
            }
            _ => {
                if matches!(r.dwell, Some((dk, _)) if dk < 1000) {
                    r.dwell = None;
                }
            }
        }
        // Moving off a tool's options (to another tool or a command) shuts them.
        let keep_opts = match (r.hover, r.opts.as_ref()) {
            (_, None) => true,
            (Some(Slot::Opt(_)), _) | (None, _) => true,
            (Some(Slot::Tool(k)), Some(o)) => o.parent == Some(k),
            (Some(Slot::Act(_)), Some(_)) => false,
        };
        if !keep_opts {
            r.opts = None;
        }
        // What glides after it: the arc of tools, the highlights, the far side.
        let tools_up = r.tools_up();
        r.sub.go(if tools_up { 1.0 } else { 0.0 }, if tools_up { SUB } else { SUB / 1.7 }, anim);
        match r.hover {
            Some(Slot::Act(i)) => {
                let target = r.act_angle(i);
                let cur = r.wedge.val();
                if r.wedge_on.val() < 0.04 {
                    r.wedge = Glide::at(target);
                } else {
                    r.wedge.go(cur + turn(cur, target), 0.14, anim);
                }
                r.wedge_on.go(1.0, 0.1, anim);
            }
            Some(Slot::Tool(_)) | Some(Slot::Opt(_)) if r.kind == Kind::Two => {
                // ("Mark up" stays half lit while its tools are picked from)
                r.wedge_on.go(0.5, 0.1, anim);
            }
            _ => r.wedge_on.go(0.0, 0.12, anim),
        }
        // (the tool whose options are open stays lit while they are picked from)
        let parent = r.opts.as_ref().and_then(|o| o.parent).map(Slot::Tool);
        let lit_tool = match r.hover {
            Some(Slot::Opt(_)) | None => parent.or(r.hover),
            h => h,
        };
        match lit_tool {
            Some(Slot::Tool(k)) => {
                let target = r.tool_angle(k);
                let cur = r.twedge.val();
                if r.twedge_on.val() < 0.04 {
                    r.twedge = Glide::at(target);
                } else {
                    r.twedge.go(cur + turn(cur, target), 0.14, anim);
                }
                r.twedge_on.go(1.0, 0.1, anim);
            }
            _ => r.twedge_on.go(0.0, 0.12, anim),
        }
        let on = r.hover.is_some() && (r.kb || r.dist > DEAD_OUT);
        r.focus.go(if on { 1.0 } else { 0.0 }, 0.2, anim);
    }

    /// A tool's options open once the pointer has rested on it (`tick` calls this).
    fn ring_dwell(&mut self) {
        let Some(r) = self.ring.as_ref() else { return };
        let Some((k, at)) = r.dwell else { return };
        if k >= 1000 {
            if at.elapsed().as_secs_f32() >= 0.13 {
                self.ring_pick(Instant::now());
            }
            return;
        }
        if at.elapsed().as_secs_f32() >= DWELL || !self.animate {
            let t = Tool::ALL[k];
            self.open_opts(t, t.style(), Some(k));
        }
    }

    /// The tool `t` is in use from now on: the rings close.
    fn ring_use_tool(&mut self, t: Tool) {
        self.tool = t;
        self.palette = false;
        self.selected = None;
        self.close_ring();
    }

    /// Runs what is lit (a click, a let-go, or Enter).
    pub fn ring_activate(&mut self) -> Action {
        let Some(r) = self.ring.as_ref() else { return Action::None };
        if r.closing.is_some() {
            return Action::None;
        }
        let hover = r.hover;
        let opts = r.opts.clone();
        let kb = r.kb;
        match hover {
            // The empty middle: with a tool's options open the tool is taken; otherwise the
            // ring closes.
            None => {
                match opts {
                    Some(o) if o.tool != Tool::None => self.ring_use_tool(o.tool),
                    _ => self.close_ring(),
                }
                Action::None
            }
            Some(Slot::Act(i)) => {
                let b = r.acts[i];
                match b {
                    MARKUP => {
                        if kb {
                            if let Some(r) = self.ring.as_mut() {
                                r.hover = Some(Slot::Tool(0));
                                r.sub.go(1.0, SUB, self.animate && !crate::ui::anim::reduced());
                            }
                        }
                        Action::None
                    }
                    Btn::Close => Action::Close,
                    Btn::Undo => {
                        self.undo();
                        Action::None
                    }
                    _ => {
                        // (scrolling and recording keep no marks: with marks placed the first
                        // click only says so, in the middle, and the ring stays)
                        let warn = matches!(b, Btn::Scroll | Btn::Record | Btn::Gif) && !self.marks.is_empty() && self.warned != Some(b);
                        let a = self.click(b);
                        if !warn {
                            self.close_ring();
                        }
                        a
                    }
                }
            }
            Some(Slot::Tool(k)) => {
                let t = Tool::ALL[k];
                let open_for = opts.as_ref().map(|o| o.parent == Some(k)).unwrap_or(false);
                if (t.count() > 1 || t.style() != 0) && !open_for {
                    self.open_opts(t, t.style(), Some(k));
                } else {
                    self.ring_use_tool(t);
                }
                Action::None
            }
            Some(Slot::Opt(j)) => {
                let Some(o) = opts else { return Action::None };
                let Some((b, _, _)) = o.segs.get(j).copied() else { return Action::None };
                match b {
                    Btn::Var(v) => {
                        if o.tool != Tool::None && v < o.tool.count() {
                            self.vars[o.tool.idx()] = v;
                            if crate::config::get().vars != self.vars {
                                let vars = self.vars;
                                crate::config::update(|c| c.vars = vars);
                            }
                            self.ring_use_tool(o.tool);
                        }
                    }
                    Btn::Color(i) => {
                        self.set_color(COLORS[i]);
                        if o.tool != Tool::None {
                            self.ring_use_tool(o.tool);
                        } else {
                            self.close_ring();
                        }
                    }
                    Btn::Palette => self.palette = !self.palette,
                    Btn::Slider => {
                        if kb && o.tool != Tool::None {
                            self.ring_use_tool(o.tool);
                        }
                    }
                    _ => {}
                }
                Action::None
            }
        }
    }

    /// The size from where the pointer is along the size's arc.
    fn ring_slide(&mut self) {
        let Some(r) = self.ring.as_ref() else { return };
        let Some(o) = &r.opts else { return };
        let Some((_, a0, a1)) = o.segs.iter().find(|(b, _, _)| *b == Btn::Slider).copied() else { return };
        let (c0, c1) = r.opt_radii();
        let pad = (10.0 / ((c0 + c1) / 2.0)).to_degrees();
        let a = o.mid + turn(o.mid, r.ang);
        let f = ((a - a0 - pad) / (a1 - a0 - 2.0 * pad).max(1.0)).clamp(0.0, 1.0);
        self.set_size(1.0 + f * (SIZE_MAX - 1.0));
    }

    /// The button went down on the ring.
    pub fn ring_down(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        self.ring_pick(Instant::now());
        let on_slider = {
            let Some(r) = self.ring.as_mut() else { return };
            r.pressed = true;
            r.kb = false;
            r.armed = true;
            matches!((r.hover, &r.opts), (Some(Slot::Opt(j)), Some(o)) if o.segs.get(j).map(|s| s.0 == Btn::Slider).unwrap_or(false))
        };
        if on_slider {
            if self.selected.map(|i| i < self.marks.len()).unwrap_or(false) {
                self.checkpoint();
            }
            if let Some(r) = self.ring.as_mut() {
                r.sliding = true;
            }
            self.ring_slide();
        }
    }

    /// The pointer moved with the ring open.
    pub fn ring_moved(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        let sliding = self.ring.as_ref().map(|r| r.sliding).unwrap_or(false);
        if sliding {
            let sc = self.scale;
            if let Some(r) = self.ring.as_mut() {
                let (dx, dy) = ((x - r.cx) as f32 / sc, (y - r.cy) as f32 / sc);
                r.ang = dy.atan2(dx).to_degrees();
            }
            self.ring_slide();
        } else {
            self.ring_pick(Instant::now());
        }
    }

    /// The button was let go after it went down on the ring: what is lit runs (not after a
    /// drag along the size's arc).
    pub fn ring_up(&mut self, x: i32, y: i32) -> Action {
        self.mouse = (x, y);
        let Some(r) = self.ring.as_mut() else { return Action::None };
        r.pressed = false;
        if r.sliding {
            r.sliding = false;
            // (a press on the size that changed nothing is not a change)
            if self.history.last() == Some(&self.marks) {
                self.history.pop();
            }
            return Action::None;
        }
        self.ring_pick(Instant::now());
        self.ring_activate()
    }

    /// A key with the ring open. None: the ring does not take it.
    pub fn ring_key(&mut self, k: Key) -> Option<Action> {
        let (mx, my) = self.mouse;
        let Some(r) = self.ring.as_mut() else { return None };
        if r.closing.is_some() {
            return None;
        }
        let n = r.acts.len();
        let nt = Tool::ALL.len();
        let mk = r.markup();
        let lead = |r: &mut Ring| {
            r.kb = true;
            r.origin = (mx, my);
        };
        match k {
            Key::Esc => {
                // One ring at a time: the options, then the arc of tools, then the ring.
                if self.palette {
                    self.palette = false;
                } else if r.opts.is_some() {
                    r.opts = None;
                } else if r.kind == Kind::Two && matches!(r.hover, Some(Slot::Tool(_))) {
                    r.hover = mk.map(Slot::Act);
                } else {
                    self.close_ring();
                }
            }
            Key::Left | Key::Right => {
                let d: isize = if k == Key::Right { 1 } else { -1 };
                lead(r);
                r.hover = Some(match r.hover {
                    Some(Slot::Opt(j)) => {
                        let len = r.opts.as_ref().map(|o| o.segs.len()).unwrap_or(1) as isize;
                        Slot::Opt((j as isize + d).rem_euclid(len) as usize)
                    }
                    Some(Slot::Tool(t)) if r.kind == Kind::Two => Slot::Tool((t as isize + d).clamp(0, nt as isize - 1) as usize),
                    Some(Slot::Tool(t)) => Slot::Tool((t as isize + d).rem_euclid(nt as isize) as usize),
                    Some(Slot::Act(i)) => Slot::Act((i as isize + d).rem_euclid(n as isize) as usize),
                    None => Slot::Act(if d > 0 { 0 } else { n - 1 }),
                });
                if !matches!(r.hover, Some(Slot::Opt(_))) {
                    r.opts = None;
                }
            }
            Key::Down | Key::Up => {
                // Down goes out to the tools (and to a tool's options), Up comes back.
                let out = k == Key::Down;
                lead(r);
                let tools_at = |r: &Ring, a: f32| (0..nt).min_by(|x, y| turn(r.tool_angle(*x), a).abs().total_cmp(&turn(r.tool_angle(*y), a).abs())).unwrap_or(0);
                let acts_at = |r: &Ring, a: f32| (0..n).min_by(|x, y| turn(r.act_angle(*x), a).abs().total_cmp(&turn(r.act_angle(*y), a).abs())).unwrap_or(0);
                match (out, r.hover) {
                    (true, Some(Slot::Act(i))) => {
                        r.hover = Some(Slot::Tool(if r.kind == Kind::Two { if Some(i) == mk { 0 } else { usize::MAX } } else { tools_at(r, r.act_angle(i)) }));
                        if r.hover == Some(Slot::Tool(usize::MAX)) {
                            r.hover = mk.map(Slot::Act);
                        }
                    }
                    (true, None) => r.hover = Some(if r.kind == Kind::Two { mk.map(Slot::Act).unwrap_or(Slot::Act(0)) } else { Slot::Tool(0) }),
                    (true, Some(Slot::Tool(t))) => {
                        let tool = Tool::ALL[t];
                        if tool.count() > 1 || tool.style() != 0 {
                            self.open_opts(tool, tool.style(), Some(t));
                            if let Some(r) = self.ring.as_mut() {
                                r.hover = Some(Slot::Opt(0));
                            }
                        }
                    }
                    (false, Some(Slot::Opt(_))) => {
                        let p = r.opts.as_ref().and_then(|o| o.parent);
                        r.opts = None;
                        r.hover = p.map(Slot::Tool);
                    }
                    (false, Some(Slot::Tool(t))) => r.hover = Some(Slot::Act(if r.kind == Kind::Two { mk.unwrap_or(0) } else { acts_at(r, r.tool_angle(t)) })),
                    _ => {}
                }
            }
            Key::Enter => {
                if let Some(r) = self.ring.as_mut() {
                    r.kb = true;
                }
                let a = self.ring_activate();
                self.ring_pick_keep();
                self.refresh();
                return Some(a);
            }
            _ => return None,
        }
        self.ring_pick_keep();
        self.refresh();
        Some(Action::None)
    }

    /// Moves what glides after the lit slot, without asking the pointer (the keyboard leads).
    fn ring_pick_keep(&mut self) {
        let kb = self.ring.as_ref().map(|r| r.kb).unwrap_or(false);
        if kb {
            if let Some(r) = self.ring.as_mut() {
                r.armed = false;
            }
        }
        self.ring_pick(Instant::now());
        if let Some(r) = self.ring.as_mut() {
            r.armed = !kb;
        }
    }

    /// One frame of the ring: its closing ends, a tool's options open after the pointer rested.
    pub fn ring_tick(&mut self) {
        if self.ring.as_ref().and_then(|r| r.closing).map(|c| c.elapsed().as_secs_f32() >= CLOSE).unwrap_or(false) {
            self.ring = None;
            return;
        }
        self.ring_dwell();
    }

    /// The palette, opened from "More colours" on the ring of options: outside the ring, in the
    /// direction of that dot, kept on the screen.
    pub fn ring_palette_layout(&self) -> Option<(R, Vec<(u32, R)>)> {
        let r = self.ring.as_ref()?;
        let o = r.opts.as_ref()?;
        let (_, a0, a1) = *o.segs.iter().find(|(b, _, _)| *b == Btn::Palette)?;
        let (_, c1) = r.opt_radii();
        let (cell, pad) = (self.px(24.0), self.px(8.0));
        let colors = palette_colors();
        let rows = (colors.len() as i32 + PALETTE_COLS - 1) / PALETTE_COLS;
        let (w, h) = (PALETTE_COLS * cell + 2 * pad, rows * cell + 2 * pad);
        let a = ((a0 + a1) / 2.0).to_radians();
        let dist = c1 * self.scale + self.px(14.0) as f32 + (w.max(h) as f32) / 2.0;
        let (mx, my) = (r.cx as f32 + a.cos() * dist, r.cy as f32 + a.sin() * dist);
        let m = self.monitor_of(R { l: r.cx, t: r.cy, r: r.cx + 1, b: r.cy + 1 });
        let e = self.px(8.0);
        let x = (mx.round() as i32 - w / 2).min(m.r - w - e).max(m.l + e);
        let y = (my.round() as i32 - h / 2).min(m.b - h - e).max(m.t + e);
        let swatches = colors
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let (sx, sy) = (x + pad + (i as i32 % PALETTE_COLS) * cell, y + pad + (i as i32 / PALETTE_COLS) * cell);
                (c, R { l: sx, t: sy, r: sx + cell, b: sy + cell })
            })
            .collect();
        Some((R { l: x, t: y, r: x + w, b: y + h }, swatches))
    }

    /// What the ring covers, for repainting.
    pub fn ring_extent(&self) -> Option<R> {
        let r = self.ring.as_ref()?;
        let g = r.g();
        let reach = r.reach().max(if r.kind == Kind::Two { g.b1 } else { g.a1 }) + 44.0;
        let m = (reach * self.scale).ceil() as i32;
        Some(R { l: r.cx - m, t: r.cy - m, r: r.cx + m, b: r.cy + m })
    }

    /// What the hub says now: a name and a line under it.
    fn hub_words(&self, r: &Ring) -> (String, String) {
        match r.hover {
            Some(Slot::Act(i)) => {
                let b = r.acts[i];
                if self.warned == Some(b) {
                    return ("Marks are not kept".into(), "click again to go on".into());
                }
                if b == Btn::Undo && !self.can_undo() {
                    return ("Undo".into(), "nothing to undo".into());
                }
                let (n, s) = act_words(b, self.private_hidden());
                (n.into(), s.into())
            }
            Some(Slot::Tool(k)) => {
                let (n, s) = tool_words(Tool::ALL[k]);
                (n.into(), s.into())
            }
            Some(Slot::Opt(j)) => {
                let Some(o) = &r.opts else { return (String::new(), String::new()) };
                match o.segs.get(j).map(|s| s.0) {
                    Some(Btn::Var(v)) => {
                        // (the tooltip's name, without how it is used: "Callout (click, then type)")
                        let full = o.tool.var(v).1;
                        let name = full.split(" (").next().unwrap_or(full).split(':').next().unwrap_or(full);
                        (name.into(), "variant".into())
                    }
                    Some(Btn::Color(i)) => (COLOR_NAMES[i].into(), "colour".into()),
                    Some(Btn::Palette) => ("More colours".into(), "palette".into()),
                    Some(Btn::Slider) => {
                        let what = if o.style == 2 { "Strength" } else { "Size" };
                        (format!("{} {}", what, self.width as i32), "drag along the arc".into())
                    }
                    _ => (String::new(), String::new()),
                }
            }
            None => {
                let s = self.sel.map(|s| format!("{} × {}", s.w(), s.h())).unwrap_or_default();
                let sub = match &r.opts {
                    Some(o) if o.tool != Tool::None => "click to draw",
                    _ => "click to close",
                };
                (s, sub.into())
            }
        }
    }

    /// Draws the ring (with its hub's words added to `labels`).
    pub fn draw_ring(&self, pm: &mut PixmapMut, labels: &mut Vec<(String, i32, i32, Font, u32)>) {
        let Some(r) = self.ring.as_ref() else { return };
        let Some(ext) = self.ring_extent() else { return };
        let sc = self.scale;
        let g = r.g();
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let (cx, cy) = (r.cx as f32, r.cy as f32);
        let p = if crate::ui::anim::reduced() { OPEN + 1.0 } else { r.opened() };
        let closing = r.closing.map(|c| (c.elapsed().as_secs_f32() / CLOSE).clamp(0.0, 1.0)).unwrap_or(0.0);
        let global = (1.0 - ease_out(closing)) * if crate::ui::anim::reduced() { 1.0 } else { 1.0 };
        let sw = ease_out(p / SWEEP);
        let sw_b = ease_out((p - 0.05) / SWEEP);
        let box_ = R { l: ext.l.clamp(0, w), t: ext.t.clamp(0, h), r: ext.r.clamp(0, w), b: ext.b.clamp(0, h) };
        if box_.w() <= 0 || box_.h() <= 0 {
            return;
        }
        // What was there before: the far side is mixed back towards it.
        let row = (box_.w() * 4) as usize;
        let mut old = Vec::with_capacity(row * box_.h() as usize);
        for y in box_.t..box_.b {
            let a = ((y * w + box_.l) * 4) as usize;
            old.extend_from_slice(&pm.data_mut()[a..a + row]);
        }
        let bd = glass::backdrop(pm.as_ref().data(), w as usize, h as usize, box_.l, box_.t, box_.w(), box_.h());
        let (bx, by, bw, bh) = (box_.l as f32, box_.t as f32, box_.w() as f32, box_.h() as f32);
        let glass_band = |pm: &mut PixmapMut, r0: f32, r1: f32, a0: f32, a1: f32| {
            if let Some(path) = band_path(cx, cy, r0 * sc, r1 * sc, a0, a1) {
                glass::fill(pm, bd.as_ref(), &path, bx, by, bw, bh, sc, 160);
            }
        };
        let hair = |pm: &mut PixmapMut, rad: f32, a0: f32, a1: f32, alpha: u8| {
            if a1 - a0 >= 359.9 {
                stroke_circle(pm, cx, cy, rad * sc, 1.0, layer(), alpha);
            } else if a1 > a0 {
                let pts = arc_pts(cx, cy, rad * sc, a0, a1);
                let mut pb = tiny_skia::PathBuilder::new();
                pb.move_to(pts[0].0, pts[0].1);
                for q in &pts[1..] {
                    pb.line_to(q.0, q.1);
                }
                if let Some(path) = pb.finish() {
                    pm.stroke_path(&path, &paint(layer(), alpha), &tiny_skia::Stroke { width: 1.0, ..Default::default() }, tiny_skia::Transform::identity(), None);
                }
            }
        };
        // A soft shadow under the outer band.
        let shade = sw * sw;
        if shade > 0.01 {
            for i in (1..=8).rev() {
                let gg = i as f32 * 2.5;
                let f = 1.0 - i as f32 / 9.0;
                let a = (12.0 * f * f * shade).round().max(1.0) as u8;
                let mut pb = tiny_skia::PathBuilder::new();
                pb.push_circle(cx, cy + 9.0 * sc, (g.a1 + gg) * sc);
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(0x000000, a), tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                }
            }
            // (the shadow is under the band only: the hole shows the selection again)
            let inner = if r.kind == Kind::One { g.b0 } else { g.a0 } * sc - 1.0;
            let (il, it, ir, ib) = ((cx - inner).floor() as i32, (cy - inner).floor() as i32, (cx + inner).ceil() as i32, (cy + inner).ceil() as i32);
            for y in it.max(box_.t)..ib.min(box_.b) {
                for x in il.max(box_.l)..ir.min(box_.r) {
                    let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    if dx * dx + dy * dy < inner * inner {
                        let a = ((y * w + x) * 4) as usize;
                        let o = (((y - box_.t) * box_.w() + (x - box_.l)) * 4) as usize;
                        pm.data_mut()[a..a + 4].copy_from_slice(&old[o..o + 4]);
                    }
                }
            }
        }
        // The band of commands draws itself clockwise from the top; the inner band of tools
        // (one ring) a moment after it.
        let a_end = -90.0 + 374.0 * sw;
        glass_band(pm, g.a0, g.a1, -90.0, a_end.min(270.0).max(-90.0));
        hair(pm, g.a1 - 0.4, -90.0, a_end.min(270.0), la(40));
        hair(pm, g.a0 + 0.4, -90.0, a_end.min(270.0), la(28));
        if r.kind == Kind::One {
            let b_end = (-90.0 + 374.0 * sw_b).min(270.0);
            if b_end > -90.0 {
                glass_band(pm, g.b0, g.b1, -90.0, b_end);
                hair(pm, g.b1 - 0.4, -90.0, b_end, la(40));
                hair(pm, g.b0 + 0.4, -90.0, b_end, la(28));
            }
        }
        // Two rings: the arc of tools beside "Mark up", widening from it.
        let sub = r.sub.val();
        if r.kind == Kind::Two && sub > 0.001 {
            let mid = r.markup().map(|m| r.act_angle(m)).unwrap_or(-90.0);
            let full = r.tool_span() + 6.0;
            let span = 16.0 + (full - 16.0) * pop(sub).min(1.04);
            let r1 = g.b1 - 14.0 * (1.0 - ease_out(sub / 0.67));
            let (a0, a1) = (mid - span / 2.0, mid + span / 2.0);
            if let Some(path) = tile_path(cx, cy, g.b0 * sc, r1 * sc, a0, a1, 0.0, 12.0 * sc) {
                glass::fill(pm, bd.as_ref(), &path, bx, by, bw, bh, sc, 160);
                pm.stroke_path(&path, &paint(layer(), la(34)), &tiny_skia::Stroke { width: 1.0, ..Default::default() }, tiny_skia::Transform::identity(), None);
            }
        }
        // The ring of options, unfolding from its tool.
        let opt_q = r.opts.as_ref().map(|o| o.since.map(|s| (s.elapsed().as_secs_f32() / SUB).clamp(0.0, 1.0)).unwrap_or(1.0));
        if let (Some(o), Some(q)) = (&r.opts, opt_q) {
            let (c0, c1) = r.opt_radii();
            let k = pop(q).min(1.04);
            let (a0, a1) = (o.from - 7.0 + (o.mid - o.span / 2.0 - (o.from - 7.0)) * k, o.from + 7.0 + (o.mid + o.span / 2.0 - (o.from + 7.0)) * k);
            let r1 = c1 - 12.0 * (1.0 - ease_out(q / 0.67));
            if let Some(path) = tile_path(cx, cy, c0 * sc, r1 * sc, a0, a1, 0.0, 12.0 * sc) {
                glass::fill(pm, bd.as_ref(), &path, bx, by, bw, bh, sc, 160);
                pm.stroke_path(&path, &paint(layer(), la(34)), &tiny_skia::Stroke { width: 1.0, ..Default::default() }, tiny_skia::Transform::identity(), None);
            }
        }
        // The highlights: a rounded tile that glides from one command (or tool) to the next.
        let hl = |pm: &mut PixmapMut, r0: f32, r1: f32, at: f32, wdeg: f32, on: f32, danger: bool| {
            if on <= 0.01 {
                return;
            }
            let (fillc, edge) = if danger { (RED, 0xff8a80) } else { (ACCENT, 0x97c0ff) };
            if let Some(path) = tile_path(cx, cy, (r0 + 3.0) * sc, (r1 - 3.0) * sc, at - wdeg / 2.0, at + wdeg / 2.0, 3.0 * sc, 8.0 * sc) {
                pm.fill_path(&path, &paint(fillc, (78.0 * on) as u8), tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                pm.stroke_path(&path, &paint(edge, (120.0 * on) as u8), &tiny_skia::Stroke { width: 1.0, ..Default::default() }, tiny_skia::Transform::identity(), None);
            }
        };
        let sec = 360.0 / r.acts.len().max(1) as f32;
        let vis = (p / 0.16).clamp(0.0, 1.0);
        let danger = matches!(r.hover, Some(Slot::Act(i)) if red(r.acts[i]));
        hl(pm, g.a0, g.a1, r.wedge.val(), sec, r.wedge_on.val() * vis, danger);
        let tw_on = r.twedge_on.val() * vis * if r.kind == Kind::Two { (sub / 0.4).clamp(0.0, 1.0) } else { 1.0 };
        hl(pm, g.b0, g.b1, r.twedge.val(), g.tstep, tw_on, false);
        if let (Some(o), Some(Slot::Opt(j)), Some(q)) = (&r.opts, r.hover, opt_q) {
            if let Some((b, a0, a1)) = o.segs.get(j) {
                if *b != Btn::Slider && q > 0.6 {
                    let (c0, c1) = r.opt_radii();
                    hl(pm, c0, c1, (a0 + a1) / 2.0, a1 - a0, 1.0, false);
                }
            }
        }
        // The icons: each pops in a moment after the ring has passed it.
        let hot = pick(0xffffff, 0x0d5be0, 0xffffff);
        let n = r.acts.len().max(1);
        let icon_at = |a: f32, rad: f32| {
            let ar = a.to_radians();
            (cx + ar.cos() * rad * sc, cy + ar.sin() * rad * sc)
        };
        let item_l = |i: usize| ((p - 0.04 - i as f32 * 0.16 / (n as f32 - 1.0).max(1.0)) / 0.2).clamp(0.0, 1.0);
        let put = |pm: &mut PixmapMut, labels: &mut Vec<(String, i32, i32, Font, u32)>, b: Btn, x: f32, y: f32, l: f32, lit: bool, red_ink: bool| {
            if l < 0.05 {
                return;
            }
            let s = (0.35 + 0.65 * pop(l)) * if lit { 1.15 } else { 1.0 };
            let half = (16.0 * sc).round() as i32;
            let br = R { l: x.round() as i32 - half, t: y.round() as i32 - half, r: x.round() as i32 + half, b: y.round() as i32 + half };
            match b {
                MARKUP => draw_icon(pm, Icon::Pen, x, y, 20.0 * sc * s, if lit { hot } else { ink() }),
                Btn::Close => draw_icon(pm, Icon::Close, x, y, 20.0 * sc * s, if lit { 0xffffff } else if red_ink { RED } else { muted() }),
                Btn::Copy | Btn::Save | Btn::Pin | Btn::Pdf | Btn::Print | Btn::Ocr | Btn::Scroll if lit => {
                    let icon = match b {
                        Btn::Copy => Icon::Copy,
                        Btn::Save => Icon::Save,
                        Btn::Pin => Icon::Pin,
                        Btn::Pdf => Icon::Pdf,
                        Btn::Print => Icon::Print,
                        Btn::Ocr => Icon::Ocr,
                        _ => Icon::Scroll,
                    };
                    draw_icon(pm, icon, x, y, 20.0 * sc * s, hot)
                }
                _ => self.draw_item(pm, labels, b, br, s.min(1.15), false, None),
            }
        };
        for (i, b) in r.acts.iter().enumerate() {
            let (x, y) = icon_at(r.act_angle(i), (g.a0 + g.a1) / 2.0);
            let lit = r.hover == Some(Slot::Act(i)) || (*b == MARKUP && r.kind == Kind::Two && matches!(r.hover, Some(Slot::Tool(_)) | Some(Slot::Opt(_))));
            // (Close is red only when lit; recording keeps its colour)
            put(pm, labels, *b, x, y, item_l(i), lit, false);
        }
        let tools_shown = match r.kind {
            Kind::One => true,
            Kind::Two => sub > 0.02,
        };
        if tools_shown {
            for (k, t) in Tool::ALL.iter().enumerate() {
                let a = r.tool_angle(k);
                let l = match r.kind {
                    Kind::One => ((p - 0.09 - k as f32 * 0.02) / 0.19).clamp(0.0, 1.0),
                    Kind::Two => ((sub * SUB - 0.05 - (k as f32 - 3.0).abs() * 0.022) / 0.18).clamp(0.0, 1.0),
                };
                let (x, y) = icon_at(a, (g.b0 + g.b1) / 2.0);
                let lit = r.hover == Some(Slot::Tool(k)) || r.opts.as_ref().map(|o| o.parent == Some(k)).unwrap_or(false);
                if l < 0.05 {
                    continue;
                }
                let s = (0.4 + 0.6 * pop(l)) * if lit { 1.15 } else { 1.0 };
                let fg = if lit { hot } else if *t == self.tool { tool_ink() } else { ink() };
                draw_icon(pm, t.var(self.vars[t.idx()]).0, x, y, 19.0 * sc * s, fg);
            }
        }
        // The options: the variants, the colours as dots, the size as an arc with a knob.
        if let (Some(o), Some(q)) = (&r.opts, opt_q) {
            let (c0, c1) = r.opt_radii();
            let rm = (c0 + c1) / 2.0;
            for (j, (b, a0, a1)) in o.segs.iter().enumerate() {
                let l = ((q * SUB - 0.05 - j as f32 * 0.012) / 0.16).clamp(0.0, 1.0);
                if l < 0.05 {
                    continue;
                }
                let lit = r.hover == Some(Slot::Opt(j));
                let (x, y) = icon_at((a0 + a1) / 2.0, rm);
                let s = 0.4 + 0.6 * pop(l);
                match b {
                    Btn::Var(v) => {
                        let cur = self.vars[o.tool.idx()] == *v;
                        if cur && !lit {
                            if let Some(path) = tile_path(cx, cy, (c0 + 3.0) * sc, (c1 - 3.0) * sc, *a0, *a1, 3.0 * sc, 8.0 * sc) {
                                pm.fill_path(&path, &paint(layer(), la(30)), tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                            }
                        }
                        draw_icon(pm, o.tool.var(*v).0, x, y, 18.0 * sc * s * if lit { 1.12 } else { 1.0 }, if lit { hot } else { ink() });
                    }
                    Btn::Color(i) => {
                        let c = COLORS[*i];
                        let rad = 6.5 * sc * s * if lit { 1.2 } else { 1.0 };
                        fill_circle(pm, x, y, rad, c, 255);
                        stroke_circle(pm, x, y, rad, 1.0, layer(), la(70));
                        if c == self.color {
                            stroke_circle(pm, x, y, 9.6 * sc, 1.5 * sc, ink(), 255);
                        }
                    }
                    Btn::Palette => {
                        draw_color_wheel(pm, x, y, 7.6 * sc * s);
                        if !COLORS.contains(&self.color) {
                            stroke_circle(pm, x, y, 10.4 * sc, 1.5 * sc, self.color, 255);
                        }
                    }
                    Btn::Slider => {
                        let pad = (10.0 / rm).to_degrees();
                        let (s0, s1) = (a0 + pad, a1 - pad);
                        let f = (self.width - 1.0) / (SIZE_MAX - 1.0);
                        let at = s0 + (s1 - s0) * f;
                        let track = arc_pts(cx, cy, rm * sc, s0, s1);
                        let mut pb = tiny_skia::PathBuilder::new();
                        pb.move_to(track[0].0, track[0].1);
                        for pt in &track[1..] {
                            pb.line_to(pt.0, pt.1);
                        }
                        let st = tiny_skia::Stroke { width: 4.0 * sc, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                        if let Some(path) = pb.finish() {
                            pm.stroke_path(&path, &paint(layer(), la(46)), &st, tiny_skia::Transform::identity(), None);
                        }
                        let fillp = arc_pts(cx, cy, rm * sc, s0, at.max(s0 + 0.5));
                        let mut pb = tiny_skia::PathBuilder::new();
                        pb.move_to(fillp[0].0, fillp[0].1);
                        for pt in &fillp[1..] {
                            pb.line_to(pt.0, pt.1);
                        }
                        if let Some(path) = pb.finish() {
                            pm.stroke_path(&path, &paint(ACCENT, 255), &st, tiny_skia::Transform::identity(), None);
                        }
                        let (kx, ky) = icon_at(at, rm);
                        let kr = (5.5 + 3.0 * f) * sc * if lit || r.sliding { 1.12 } else { 1.0 };
                        fill_circle(pm, kx, ky, kr + 1.0, 0x000000, 70);
                        fill_circle(pm, kx, ky, kr, 0xffffff, 255);
                    }
                    _ => {}
                }
            }
        }
        // The far side goes see-through: the band away from the pointer is mixed back towards
        // what was under it (down to `FAR`), smoothly round the ring. (And all of it while the
        // ring fades out.)
        let focus = r.focus.val() * if r.closing.is_some() { 0.0 } else { 1.0 };
        let centre = match (r.kb, r.hover) {
            (true, Some(Slot::Act(i))) => r.act_angle(i),
            (true, Some(Slot::Tool(k))) => r.tool_angle(k),
            (true, Some(Slot::Opt(j))) => r.opts.as_ref().and_then(|o| o.segs.get(j)).map(|s| (s.1 + s.2) / 2.0).unwrap_or(r.ang),
            _ => r.ang,
        };
        let hub_r = g.hub * sc;
        if focus > 0.004 || global < 0.996 {
            let mut lut = [0u16; 360];
            for (k, v) in lut.iter_mut().enumerate() {
                let d = turn(centre, k as f32 - 180.0).abs();
                let (hold, fall) = (30.0, 120.0);
                let plateau = if d <= hold {
                    1.0
                } else if d >= hold + fall {
                    0.0
                } else {
                    let x = (d - hold) / fall;
                    1.0 - x * x * (3.0 - 2.0 * x)
                };
                let a = (1.0 - focus * (1.0 - FAR) * (1.0 - plateau)) * global;
                *v = (a.clamp(0.0, 1.0) * 256.0) as u16;
            }
            let g256 = (global.clamp(0.0, 1.0) * 256.0) as u32;
            let data = pm.data_mut();
            for y in box_.t..box_.b {
                let fy = y as f32 + 0.5 - cy;
                let a = ((y * w + box_.l) * 4) as usize;
                let o = ((y - box_.t) as usize) * row;
                for x in 0..box_.w() {
                    let fx = (box_.l + x) as f32 + 0.5 - cx;
                    let i = (x * 4) as usize;
                    let (d, s) = (&mut data[a + i..a + i + 4], &old[o + i..o + i + 4]);
                    if d == s {
                        continue;
                    }
                    let k = if fx * fx + fy * fy <= hub_r * hub_r {
                        g256
                    } else {
                        let ang = fast_angle(fy, fx);
                        lut[((ang + 180.0) as usize).min(359)] as u32
                    };
                    if k >= 256 {
                        continue;
                    }
                    for c in 0..4 {
                        d[c] = ((d[c] as u32 * k + s[c] as u32 * (256 - k)) >> 8) as u8;
                    }
                }
            }
        }
        // The hub: a disc of glass that pops in, with what is lit written in it.
        if closing > 0.0 {
            return;
        }
        let k = 0.55 + 0.45 * pop(p / 0.24);
        let hr = hub_r * k;
        if p > 0.0 {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_circle(cx, cy, hr);
            if let Some(path) = pb.finish() {
                glass::fill(pm, bd.as_ref(), &path, bx, by, bw, bh, sc, 175);
            }
            stroke_circle(pm, cx, cy, hr, 1.0, layer(), la(40));
        }
        if p < 0.11 {
            return;
        }
        let (name, sub) = self.hub_words(r);
        let room = (2.0 * hub_r - 12.0 * sc) as i32;
        let font = if text::measure(&name, Font::Body, sc).0 <= room { Font::Body } else { Font::Small };
        let (nw, nh) = text::measure(&name, font, sc);
        let (sw_, sh) = text::measure(&sub, Font::Small, sc);
        let total = nh + if sub.is_empty() { 0 } else { sh + self.px(1.0) };
        let top = (cy - total as f32 / 2.0).round() as i32;
        let lit_red = matches!(r.hover, Some(Slot::Act(i)) if r.acts[i] == Btn::Close);
        labels.push((name, (cx - nw as f32 / 2.0).round() as i32, top, font, if lit_red { RED } else { ink() }));
        if !sub.is_empty() {
            labels.push((sub, (cx - sw_ as f32 / 2.0).round() as i32, top + nh + self.px(1.0), Font::Small, muted()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_angle_is_close_to_the_true_one() {
        for i in 0..720 {
            let a = (i as f32 * 0.5 - 180.0).to_radians();
            let (x, y) = (a.cos() * 37.0, a.sin() * 37.0);
            let d = turn(fast_angle(y, x), y.atan2(x).to_degrees()).abs();
            assert!(d < 0.05, "at {} degrees it is off by {d}", i as f32 * 0.5 - 180.0);
        }
    }

    #[test]
    fn turning_takes_the_short_way_round() {
        assert_eq!(turn(170.0, -170.0), 20.0);
        assert_eq!(turn(-170.0, 170.0), -20.0);
        assert_eq!(turn(0.0, 90.0), 90.0);
    }
}
