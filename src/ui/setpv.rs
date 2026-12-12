//! The small pictures of Settings > Appearance and Menu: beside each choice, a drawing in
//! lines of what it does (the menu opening as chosen, the far side fading, the bands widening,
//! the menu growing). 60 by 40 design units each, in the theme's ink, so that a column of them
//! reads as icons and not as pictures. They are not the real menu made small: a few paths each.
//!
//! Each has a still, which shows the value chosen, and can play once (`t` from 0 to 1; 1 is
//! the still). Which one plays, and when, is the Settings window's business (ui/settings.rs
//! `pv_step`): one at a time, once, when its row is pointed at or its value changes; with less
//! motion asked for, never.

use crate::draw::*;
use crate::ui::anim::{ease_in_out as eio, ease_out as eo};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Rect, Stroke, StrokeDash, Transform};

/// How large a picture is, in design units.
pub const PW: f32 = 60.0;
pub const PH: f32 = 40.0;
/// How wide a preset's picture is.
pub const PRESET_W: f32 = 48.0;

/// The pictures, each named after the row it stands in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pv {
    Theme,
    Look,
    Size,
    Menu,
    See,
    Far,
    Names,
    Keys,
    Fav,
    Order,
    Grad,
    Count,
}

impl Pv {
    #[cfg(test)]
    pub const ALL: [Pv; 12] = [Pv::Theme, Pv::Look, Pv::Size, Pv::Menu, Pv::See, Pv::Far, Pv::Names, Pv::Keys, Pv::Fav, Pv::Order, Pv::Grad, Pv::Count];

    /// How long it plays, in seconds: those that go all the way round take longer.
    pub fn secs(self) -> f32 {
        match self {
            Pv::Theme => 1.7,
            Pv::See | Pv::Count => 1.6,
            Pv::Look => 1.1,
            _ => 1.0,
        }
    }
}

/// What the pictures show: the settings as they are (or as a slider shows them meanwhile).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct State {
    pub theme: u8,
    pub menu: u8,
    pub look: u8,
    pub focus: u8,
    pub far: u8,
    pub size: u16,
    pub grad: bool,
    pub names: bool,
    pub keys: bool,
    pub fav: bool,
    pub order: bool,
    pub count: u8,
}

impl State {
    pub fn of(c: &crate::config::Config) -> State {
        State {
            theme: c.theme.min(2),
            menu: c.capture_menu.min(2),
            look: c.menu_look.min(1),
            focus: c.menu_focus.min(3),
            far: c.menu_far,
            size: c.menu_size.clamp(50, 150),
            grad: c.menu_grad,
            names: c.menu_labels,
            keys: c.menu_keys,
            fav: c.menu_fav,
            order: c.menu_order,
            count: c.countdown.min(2),
        }
    }

    /// The value the picture `p` shows: when it changes, the picture plays.
    pub fn value(&self, p: Pv) -> u32 {
        match p {
            Pv::Theme => self.theme as u32,
            Pv::Look => self.look as u32,
            Pv::Size => self.size as u32,
            Pv::Menu => self.menu as u32,
            Pv::See => self.focus as u32,
            Pv::Far => self.far as u32,
            Pv::Names => self.names as u32,
            Pv::Keys => self.keys as u32,
            Pv::Fav => self.fav as u32,
            Pv::Order => self.order as u32,
            Pv::Grad => self.grad as u32,
            Pv::Count => self.count as u32,
        }
    }
}

/// The faint parts: the body of a menu, a fill.
const FAINT: f32 = 0.36;

/// A sheet of 60 by 40 units somewhere on the window: what the pictures are drawn with.
/// Angles are in degrees, clockwise from the top.
struct Sheet<'a, 'b> {
    pm: &'a mut PixmapMut<'b>,
    t: Transform,
    ink: u32,
}

fn tint(rgb: u32, a: f32) -> Paint<'static> {
    paint(rgb, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn at(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

/// An arc from `a0` to `a1` as a path (a line of short stretches: at this size, smooth).
fn arc_to(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, first: bool) {
    let n = (((a1 - a0).abs() / 6.0).ceil() as usize).max(2);
    for i in 0..=n {
        let (x, y) = at(cx, cy, r, a0 + (a1 - a0) * i as f32 / n as f32);
        if i == 0 && first {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
}

impl Sheet<'_, '_> {
    fn stroke(&mut self, pb: PathBuilder, w: f32, rgb: u32, a: f32, round: bool) {
        if let Some(p) = pb.finish() {
            let st = Stroke { width: w, line_cap: if round { LineCap::Round } else { LineCap::Butt }, line_join: LineJoin::Round, ..Default::default() };
            self.pm.stroke_path(&p, &tint(rgb, a), &st, self.t, None);
        }
    }

    fn fill(&mut self, pb: PathBuilder, rgb: u32, a: f32) {
        if let Some(p) = pb.finish() {
            self.pm.fill_path(&p, &tint(rgb, a), FillRule::Winding, self.t, None);
        }
    }

    fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32, rgb: u32, a: f32, round: bool) {
        let mut pb = PathBuilder::new();
        arc_to(&mut pb, cx, cy, r, a0, a1, true);
        self.stroke(pb, w, rgb, a, round);
    }

    fn ring(&mut self, cx: f32, cy: f32, r: f32, w: f32, rgb: u32, a: f32) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r.max(0.1));
        self.stroke(pb, w, rgb, a, false);
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32, rgb: u32, a: f32) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r.max(0.1));
        self.fill(pb, rgb, a);
    }

    fn plate(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: u32, a: f32) {
        if w <= 0.05 || h <= 0.05 {
            return;
        }
        if let Some(p) = rrect(x, y, w, h, r.min(w / 2.0).min(h / 2.0)) {
            self.pm.fill_path(&p, &tint(rgb, a), FillRule::Winding, self.t, None);
        }
    }

    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, sw: f32, rgb: u32, a: f32) {
        if let Some(p) = rrect(x, y, w, h, r) {
            self.pm.stroke_path(&p, &tint(rgb, a), &Stroke { width: sw, ..Default::default() }, self.t, None);
        }
    }

    /// The piece of a band between two radii and two angles.
    fn sector(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> PathBuilder {
        let mut pb = PathBuilder::new();
        arc_to(&mut pb, cx, cy, r1, a0, a1, true);
        arc_to(&mut pb, cx, cy, r0, a1, a0, false);
        pb.close();
        pb
    }

    /// A menu, small: the toolbar as a bar with dots, a ring with its middle, and round the
    /// ring with tools its band of tools. `o` is how far it has opened, 0 to 1.
    fn menu(&mut self, kind: u8, o: f32, grad: bool, cx: f32) {
        let ink = self.ink;
        if kind == 0 {
            let w = 46.0 * o;
            self.plate(cx - w / 2.0, 15.0, w, 10.0, 4.0, ink, FAINT);
            for i in 0..6 {
                if o > 0.25 + i as f32 * 0.12 {
                    self.disc(cx - 17.5 + i as f32 * 7.0, 20.0, 1.3, ink, 1.0);
                }
            }
            return;
        }
        let tools = kind == 1;
        let (r, w) = (if tools { 8.0 } else { 10.0 }, if grad && tools { 4.0 } else { 5.0 });
        if o >= 0.999 {
            self.ring(cx, 20.0, r, w, ink, FAINT);
        } else {
            self.arc(cx, 20.0, r, 0.0, (359.9 * o).max(1.0), w, ink, FAINT, false);
        }
        self.disc(cx, 20.0, if tools { 2.5 } else { 3.5 }, ink, FAINT);
        if tools {
            self.arc(cx, 20.0, if grad { 15.5 } else { 14.5 }, 90.0 - 52.0 * o, 90.0 + 52.0 * o, if grad { 7.0 } else { 5.0 }, ink, FAINT, true);
        }
    }

    /// A ring of twelve pieces with the pointer at `th`: each as solid as the far side's
    /// setting leaves it there.
    fn fade_ring(&mut self, th: f32, mode: u8, far: f32) {
        let ink = self.ink;
        for i in 0..12 {
            let mid = i as f32 * 30.0 + 15.0;
            let d = ((mid - th).rem_euclid(360.0) - 180.0).abs();
            // (0 at the pointer, 180 across from it)
            let d = 180.0 - d;
            self.arc(30.0, 20.0, 11.5, i as f32 * 30.0, i as f32 * 30.0 + 30.5, 7.0, ink, 0.62 * solid(d, mode, far), false);
        }
        let (x, y) = at(30.0, 20.0, 11.5, th);
        self.disc(x, y, 2.3, ACCENT, 1.0);
    }
}

/// How solid a piece of the menu stays `d` degrees away from the pointer (1: fully), for a
/// way of going see-through (`config.menu_focus`) and how solid the far side stays (per cent).
pub fn solid(d: f32, mode: u8, far: f32) -> f32 {
    let (a, b) = match mode {
        0 => return 1.0,
        1 => (40.0, 140.0),
        2 => (45.0, 65.0),
        _ => (15.0, 40.0),
    };
    let (f, k) = (far / 100.0, if d <= a { 1.0 } else if d >= b { 0.0 } else { 1.0 - (d - a) / (b - a) });
    f + (1.0 - f) * k
}

/// A little past the end and back (the size's picture settles so).
fn back(t: f32) -> f32 {
    1.0 + 2.7 * (t - 1.0).powi(3) + 1.7 * (t - 1.0).powi(2)
}

/// A switch's picture: how far it is on at `t` of its play (it plays towards what it is).
fn toward(on: bool, t: f32, ease: fn(f32) -> f32) -> f32 {
    match (t >= 1.0, on) {
        (true, on) => on as u8 as f32,
        (false, true) => ease(t),
        (false, false) => 1.0 - ease(t),
    }
}

/// Draws the picture `p` with its corner at (x, y) pixels, `s` pixels to the unit: at `t` of
/// its play (1: its still), in the ink `ink`.
pub fn draw(pm: &mut PixmapMut, p: Pv, st: &State, x: f32, y: f32, s: f32, t: f32, ink: u32) {
    if p == Pv::Theme {
        return theme_picture(pm, st.theme, x, y, s, t);
    }
    let still = t >= 1.0;
    let mut sh = Sheet { pm, t: Transform::from_scale(s, s).post_translate(x, y), ink };
    match p {
        Pv::Theme => {}
        Pv::Menu => sh.menu(st.menu, if still { 1.0 } else { eo(t) }, st.grad, if st.menu == 1 { 26.0 } else { 30.0 }),
        Pv::Look => {
            // Three commands of a ring, seen close: Glass has a body, Halo only outlines;
            // the light goes from one to the next.
            let (cx, cy, r, w) = (30.0, 64.0, 46.0, 13.0);
            let lit = if still { 1 } else { ((t * 3.0) as usize).min(2) };
            if st.look == 0 {
                sh.arc(cx, cy, r, -27.0, 27.0, w + 4.0, ink, FAINT, false);
            }
            for (j, (a0, a1)) in [(-25.0, -9.0), (-8.0, 8.0), (9.0, 25.0)].into_iter().enumerate() {
                if j == lit {
                    sh.fill(Sheet::sector(cx, cy, r - w / 2.0, r + w / 2.0, a0, a1), ACCENT, 0.5);
                    sh.stroke(Sheet::sector(cx, cy, r - w / 2.0, r + w / 2.0, a0, a1), 1.0, ACCENT, 1.0, false);
                } else if st.look == 1 {
                    sh.stroke(Sheet::sector(cx, cy, r - w / 2.0, r + w / 2.0, a0, a1), 0.9, ink, 0.7, false);
                }
                let (px, py) = at(cx, cy, r, (a0 + a1) / 2.0);
                sh.disc(px, py, 2.0, ink, 1.0);
            }
        }
        // (the pointer goes once round, and the far side with it)
        Pv::See => sh.fade_ring(if still { 90.0 } else { 90.0 + 360.0 * eio(t) }, st.focus, st.far as f32),
        // (the far side sinks to how solid it stays; with nothing see-through, as Spotlight would)
        Pv::Far => sh.fade_ring(90.0, st.focus.max(1), if still { st.far as f32 } else { 100.0 - (100.0 - st.far as f32) * eo((t * 1.5).min(1.0)) }),
        Pv::Size => {
            // (a dotted ring for 100 %; the menu grows from small to its size)
            let k = if still { st.size as f32 } else { 55.0 + (st.size as f32 - 55.0) * back(t) } / 100.0;
            let mut pb = PathBuilder::new();
            pb.push_circle(30.0, 20.0, 10.0);
            if let Some(path) = pb.finish() {
                let dash = Stroke { width: 0.8, dash: StrokeDash::new(vec![1.5, 2.0], 0.0), ..Default::default() };
                sh.pm.stroke_path(&path, &tint(ink, FAINT), &dash, sh.t, None);
            }
            sh.ring(30.0, 20.0, 10.0 * k, 5.5 * k, ink, FAINT);
            sh.disc(30.0, 20.0, 2.8 * k, ink, FAINT);
        }
        Pv::Grad => {
            // (the band of tools widens, and the commands' ring thins a little)
            let u = toward(st.grad, t, eo);
            sh.ring(26.0, 20.0, 7.0, 5.0 - u, ink, FAINT);
            sh.disc(26.0, 20.0, 2.2, ink, FAINT);
            sh.arc(26.0, 20.0, 13.5 + 1.5 * u, 40.0, 140.0, 5.0 + 3.0 * u, if u > 0.5 { ACCENT } else { ink }, 0.36 + 0.4 * u, true);
        }
        Pv::Names => {
            // (a command: its icon, and its name coming in under it)
            let u = toward(st.names, t, eo);
            sh.plate(17.0, 5.0, 26.0, 30.0, 6.0, ink, FAINT);
            sh.frame(25.0, 12.0 - 2.0 * u, 10.0, 10.0, 2.5, 1.4, ink, 1.0);
            sh.plate(30.0 - 8.0 * u, 26.0, 16.0 * u, 2.4, 1.2, ACCENT, 1.0);
        }
        Pv::Keys => {
            // (the ring's middle: the name, and its key coming in under it)
            let u = toward(st.keys, t, eo);
            sh.disc(30.0, 20.0, 16.0, ink, FAINT);
            sh.plate(21.0, 18.0 - 4.0 * u, 18.0, 2.6, 1.3, ink, 1.0);
            sh.frame(22.0, 20.5, 16.0, 8.0, 2.5, 1.2, ACCENT, u);
        }
        Pv::Fav => {
            // (the ring moves so that the favourite, in blue, is under the pointer)
            let u = toward(st.fav, t, eo);
            let cy = 20.0 + 8.0 * u;
            sh.ring(30.0, cy, 8.0, 5.0, ink, FAINT);
            sh.arc(30.0, cy, 8.0, -22.0, 22.0, 5.0, ACCENT, 1.0, false);
            let mut pb = PathBuilder::new();
            let mut p = (30.0f32, 20.0f32);
            pb.move_to(p.0, p.1);
            for (dx, dy) in [(0.0, 9.5), (2.5, -2.3), (1.9, 4.2), (1.7, -0.8), (-1.9, -4.1), (3.4, -0.2)] {
                p = (p.0 + dx, p.1 + dy);
                pb.line_to(p.0, p.1);
            }
            pb.close();
            if let Some(path) = pb.finish() {
                sh.pm.fill_path(&path, &tint(0xffffff, 1.0), FillRule::Winding, sh.t, None);
                sh.pm.stroke_path(&path, &tint(0x10141a, 1.0), &Stroke { width: 0.7, line_join: LineJoin::Round, ..Default::default() }, sh.t, None);
            }
        }
        Pv::Order => {
            // (five commands in a row; the most used, in blue, hops to the front)
            let u = toward(st.order, t, eio);
            for i in 0..5 {
                let hot = i == 3;
                let x = if hot { 12.0 + 27.0 * (1.0 - u) } else { 12.0 + 9.0 * if i < 3 { i as f32 + u } else { i as f32 } };
                let y = if hot { 16.5 - 3.0 * (std::f32::consts::PI * u).sin() } else { 16.5 };
                sh.plate(x - 3.5, y, 7.0, 7.0, 2.0, if hot { ACCENT } else { ink }, if hot { 1.0 } else { FAINT });
            }
        }
        Pv::Count => {
            let tt = if still { 0.3 } else { t };
            match st.count {
                // Follows the menu: the menu's middle, and a red line round it that drains.
                1 => {
                    sh.disc(30.0, 20.0, 8.0, ink, FAINT);
                    sh.arc(30.0, 20.0, 12.0, 0.0, (359.0 * (1.0 - tt)).max(1.0), 1.8, RED, 1.0, true);
                }
                // Big bang: a red core that kicks outward each second, harder every time.
                0 => {
                    let k = (1.0 - (tt * 3.0).fract()).powi(2) * (0.5 + tt);
                    sh.ring(30.0, 20.0, 17.0, 0.8, ink, FAINT);
                    sh.disc(30.0, 20.0, 4.5 + 2.5 * k, RED, 1.0);
                    for a in [0.0, 120.0, 240.0] {
                        sh.arc(30.0, 20.0, 9.5 + 3.5 * k, a + 40.0 * tt, a + 60.0 + 40.0 * tt, 1.5, RED, 1.0, true);
                    }
                }
                // Edge line: the area's outline drains, the seconds on a tab at its corner.
                _ => {
                    sh.frame(10.0, 9.0, 40.0, 24.0, 3.0, 1.0, ink, FAINT);
                    if let Some(path) = rrect(10.0, 9.0, 40.0, 24.0, 3.0) {
                        let len = 2.0 * (40.0 + 24.0) - 8.0 * 3.0 + std::f32::consts::TAU * 3.0;
                        let st_ = Stroke { width: 1.8, dash: StrokeDash::new(vec![(len * (1.0 - tt)).max(0.01), len * 2.0], 0.0), ..Default::default() };
                        sh.pm.stroke_path(&path, &tint(RED, 1.0), &st_, sh.t, None);
                    }
                    sh.plate(10.0, 2.5, 9.0, 5.5, 1.5, RED, 1.0);
                }
            }
        }
    }
}

/// A preset's picture, 48 by 40: the menu it chooses, open.
pub fn draw_preset(pm: &mut PixmapMut, menu: u8, grad: bool, x: f32, y: f32, s: f32, ink: u32) {
    let mut sh = Sheet { pm, t: Transform::from_scale(s, s).post_translate(x, y), ink };
    sh.menu(menu.min(2), 1.0, grad, if menu == 1 { 20.0 } else { 24.0 });
}

/// The theme's picture: a piece of glass in the theme chosen, over a light page, a colourful
/// picture and a dark one, to show what it does on each; playing, it passes over all three.
/// (It has fills to its corners, so it is drawn on a sheet of its own and laid on rounded.)
fn theme_picture(pm: &mut PixmapMut, theme: u8, x: f32, y: f32, s: f32, t: f32) {
    let (w, h) = ((PW * s).round().max(1.0) as u32, (PH * s).round().max(1.0) as u32);
    let Some(mut sheet) = Pixmap::new(w, h) else { return };
    let k = Transform::from_scale(s, s);
    {
        let mut m = sheet.as_mut();
        let mut rect = |x: f32, y: f32, w: f32, h: f32, rgb: u32| {
            if let Some(r) = Rect::from_xywh(x, y, w, h) {
                m.fill_rect(r, &paint(rgb, 255), k, None);
            }
        };
        rect(0.0, 0.0, 20.0, PH, 0xf4f5f7);
        for (y, w) in [(9.0, 13.0), (14.0, 10.0), (26.0, 13.0), (31.0, 9.0)] {
            rect(3.0, y - 0.75, w, 1.5, 0x8a93a0);
        }
        // (the colourful picture: three bands of it, as a sunset has)
        for (i, rgb) in [0xff4f9a, 0xffa63a, 0x12c4b0].into_iter().enumerate() {
            rect(20.0, i as f32 * PH / 3.0, 20.0, PH / 3.0 + 0.5, rgb);
        }
        rect(40.0, 0.0, 20.0, PH, 0x12151b);
        let mut sh = Sheet { pm: &mut m, t: k, ink: 0 };
        sh.disc(52.0, 12.0, 4.0, 0xa8672c, 1.0);
        let gx = if t >= 1.0 { 17.0 } else { 17.0 + 15.0 * (std::f32::consts::TAU * t).sin() };
        let (fill, a, ink, rim, rim_a) = match theme {
            1 => (0xf3f4f7, 0.88, 0x1a1c21, 0x000000, 0.2),
            2 => (0x000000, 0.93, 0xf5f6f8, 0xffffff, 0.3),
            _ => (0x1e2127, 0.84, 0xf3f5f8, 0xffffff, 0.3),
        };
        sh.plate(gx, 12.0, 26.0, 16.0, 5.0, fill, a);
        sh.frame(gx, 12.0, 26.0, 16.0, 5.0, 0.8, rim, rim_a);
        sh.plate(gx + 5.0, 17.0, 16.0, 2.0, 1.0, ink, 1.0);
        sh.plate(gx + 5.0, 21.5, 10.0, 2.0, 1.0, ink, 0.75);
    }
    // Laid on with the corners of the box it stands in.
    let mut mask = tiny_skia::Mask::new(w, h);
    if let (Some(mask), Some(p)) = (mask.as_mut(), rrect(0.0, 0.0, w as f32, h as f32, 8.0 * s)) {
        mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
        sheet.apply_mask(mask);
    }
    pm.draw_pixmap(x.round() as i32, y.round() as i32, sheet.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State { theme: 0, menu: 1, look: 0, focus: 1, far: 60, size: 100, grad: true, names: false, keys: false, fav: true, order: false, count: 0 }
    }

    fn drawn(p: Pv, st: &State, s: f32, t: f32) -> Pixmap {
        let mut pm = Pixmap::new((PW * s) as u32 + 8, (PH * s) as u32 + 8).unwrap();
        draw(&mut pm.as_mut(), p, st, 4.0, 4.0, s, t, 0xf3f5f8);
        pm
    }

    fn inked(pm: &Pixmap) -> usize {
        pm.data().chunks_exact(4).filter(|p| p[3] > 0).count()
    }

    #[test]
    fn every_picture_draws_its_still_and_stays_in_its_box() {
        for s in [1.0f32, 1.5, 2.0] {
            for p in Pv::ALL {
                for t in [0.0, 0.13, 0.5, 0.87, 1.0] {
                    let pm = drawn(p, &state(), s, t);
                    assert!(inked(&pm) > 20, "{p:?} at {t} draws nothing");
                    // (nothing in the margin round the box)
                    let (w, h) = (pm.width() as usize, pm.height() as usize);
                    for (i, q) in pm.data().chunks_exact(4).enumerate() {
                        let (x, y) = (i % w, i / w);
                        if x < 3 || y < 3 || x >= w - 3 || y >= h - 3 {
                            assert_eq!(q[3], 0, "{p:?} at {t}, scale {s}: ink at {x}, {y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_picture_moves_while_it_plays_and_ends_as_its_still() {
        for p in Pv::ALL {
            // (as it is with its switch on, so that every one has something to show)
            let st = State { names: true, keys: true, order: true, size: 120, ..state() };
            let (a, b, end) = (drawn(p, &st, 2.0, 0.2), drawn(p, &st, 2.0, 0.6), drawn(p, &st, 2.0, 1.0));
            assert!(a.data() != b.data(), "{p:?} stands still while it plays");
            assert!(drawn(p, &st, 2.0, 1.0).data() == end.data());
            assert!(drawn(p, &st, 2.0, 7.0).data() == end.data(), "{p:?} goes on after its end");
        }
    }

    #[test]
    fn each_still_shows_the_value_chosen() {
        let base = state();
        let other = [
            (Pv::Theme, State { theme: 1, ..base }),
            (Pv::Theme, State { theme: 2, ..base }),
            (Pv::Look, State { look: 1, ..base }),
            (Pv::Size, State { size: 80, ..base }),
            (Pv::Menu, State { menu: 0, ..base }),
            (Pv::Menu, State { menu: 2, ..base }),
            (Pv::See, State { focus: 0, ..base }),
            (Pv::See, State { focus: 2, ..base }),
            (Pv::See, State { focus: 3, ..base }),
            (Pv::Far, State { far: 90, ..base }),
            (Pv::Names, State { names: true, ..base }),
            (Pv::Keys, State { keys: true, ..base }),
            (Pv::Fav, State { fav: false, ..base }),
            (Pv::Order, State { order: true, ..base }),
            (Pv::Grad, State { grad: false, ..base }),
            (Pv::Count, State { count: 1, ..base }),
            (Pv::Count, State { count: 2, ..base }),
        ];
        for (p, st) in other {
            assert!(drawn(p, &base, 2.0, 1.0).data() != drawn(p, &st, 2.0, 1.0).data(), "{p:?} looks the same for {st:?}");
            assert_ne!(base.value(p), st.value(p), "{p:?}");
        }
    }

    #[test]
    fn the_far_side_is_as_solid_as_the_setting_says() {
        // (off: nothing fades; at the pointer everything is solid; far away, what the per
        // cent says)
        for far in [50.0, 60.0, 90.0] {
            assert_eq!(solid(180.0, 0, far), 1.0);
            for mode in 1..=3 {
                assert_eq!(solid(0.0, mode, far), 1.0);
                assert!((solid(180.0, mode, far) - far / 100.0).abs() < 1e-6);
                // (and never more solid further away)
                let mut last = 1.0;
                for d in 0..=180 {
                    let v = solid(d as f32, mode, far);
                    assert!(v <= last + 1e-6);
                    last = v;
                }
            }
        }
        // (Near only keeps the neighbours whole, Lens only what is pointed at)
        assert_eq!(solid(40.0, 2, 50.0), 1.0);
        assert!(solid(40.0, 3, 50.0) < 0.51);
    }

    #[test]
    fn a_frame_of_a_picture_is_quick() {
        // (well under a frame at 200 %: all twelve together, mid-play, many times)
        let st = state();
        let mut pm = Pixmap::new(140, 100).unwrap();
        let t0 = std::time::Instant::now();
        let rounds = 40;
        for i in 0..rounds {
            for p in Pv::ALL {
                draw(&mut pm.as_mut(), p, &st, 4.0, 4.0, 2.0, (i as f32 + 0.5) / rounds as f32, 0xf3f5f8);
            }
        }
        let each = t0.elapsed().as_secs_f64() * 1000.0 / (rounds * Pv::ALL.len()) as f64;
        assert!(each < 1.0, "a frame of one picture takes {each:.3} ms");
    }
}
