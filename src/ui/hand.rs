//! Whole page, scrolled by hand: the user scrolls the page (the wheel, the scroll bar, the
//! keys), the chosen area is photographed again and again, and what passes is joined into one
//! picture with the same matching as the automatic scrolling capture (ui/stitch.rs).
//!
//! Here is everything that is the same on every system: the joining (`Joiner`), what a click
//! and a key mean while it runs (`Clicks`, `Keys`), and the small control beside the area (a
//! capsule with the picture's height and Done). Photographing the area, the control's window
//! (left out of what is captured, never taking the keyboard) and seeing the mouse and the keys
//! without taking them from the page are the platform's (src/win/scroll.rs).

use crate::draw::*;
use crate::text::{self, Font};
use crate::ui::stitch::{clear_leaving_side, paint_sides, row_bands, settled, shift_bands, still_bottom, still_sides, BANDS};
use std::collections::HashMap;
use tiny_skia::PixmapMut;

/// What one more picture of the area did to the joined picture.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Step {
    /// The page did not move (a pause): nothing was added.
    Same,
    /// The page moved on by so many rows, and they were added.
    Added(usize),
    /// The page was scrolled back up, to rows that are already there: nothing was added.
    Back,
    /// The picture could not be lined up with the last one joined (scrolled too far at once,
    /// or the page changed): nothing was added, and the place is kept for when it comes back.
    Lost,
    /// The picture is as tall as it may be: nothing more is added.
    Full,
}

/// Joins the pictures of the area as the page moves under it.
///
/// The picture joined last is the place kept: a new one is lined up with it. Moved on, its
/// new rows are added and it becomes the place kept; the same or scrolled back, nothing is
/// added and the place stays, so nothing is ever added twice.
///
/// The automatic scrolling capture joins its pictures with this too (`by_hand` false): it
/// only ever moves on, by about as far as it asked the page to, a good stretch every time.
pub struct Joiner {
    by_hand: bool,
    w: usize,
    h: usize,
    row: usize,
    max_rows: usize,
    /// The rows at the bottom that stand still (a bar, a window's rounded corners): kept back
    /// and added once at the end. How high it is shows when the page first moves.
    bottom: usize,
    started: bool,
    out: Vec<u8>,
    prev: Vec<u8>,
    prev_bands: Vec<[u64; BANDS]>,
    /// How far the page moved last time: tried first.
    near: usize,
    back: bool,
    full: bool,
    lost: bool,
    // What stands still at the sides (a sidebar) is shown once, at the top, as in the
    // automatic capture. It is looked for across a good stretch of page (a third of the
    // area), never between two pictures a few rows apart, where a margin with little in it
    // would pass for one: the picture that stretch began with, and where its rows begin.
    gap: usize,
    side_from: Vec<u8>,
    side_at: usize,
    last_at: usize,
    sides: (usize, usize),
    steady: (usize, usize),
    seen: (HashMap<usize, u32>, HashMap<usize, u32>),
    still: (Option<Vec<u8>>, Option<Vec<u8>>),
}

impl Joiner {
    /// Begins with the first picture of the area (`w` by `h`, four bytes a pixel). `max_rows`:
    /// the tallest the joined picture may get.
    pub fn new(first: Vec<u8>, w: usize, h: usize, scale: f32, max_rows: usize, by_hand: bool) -> Joiner {
        let row = w * 4;
        let bottom = ((24.0 * scale) as usize).min(h / 4);
        let out = first[..(h - bottom) * row].to_vec();
        Joiner {
            by_hand,
            w,
            h,
            row,
            max_rows,
            bottom,
            started: false,
            prev_bands: row_bands(&first, w, h),
            side_from: first.clone(),
            side_at: out.len(),
            last_at: out.len(),
            out,
            prev: first,
            near: 0,
            back: false,
            full: false,
            lost: false,
            gap: (18.0 * scale) as usize,
            sides: (0, 0),
            steady: (0, 0),
            seen: Default::default(),
            still: (None, None),
        }
    }

    /// How tall the joined picture is now, with the bottom edge that is added at the end.
    pub fn height(&self) -> usize {
        self.out.len() / self.row + self.bottom
    }

    /// How many rows are joined so far, without the bottom edge, and how high that edge is.
    pub fn rows(&self) -> (usize, usize) {
        (self.out.len() / self.row, self.bottom)
    }

    /// How wide the still sides were in the last stretch, and the width they had most often.
    pub fn sides(&self) -> ((usize, usize), (usize, usize)) {
        (self.sides, self.steady)
    }

    /// Whether this picture is the one joined last, but for a few rows: the page did not move.
    pub fn same(&self, cur: &[u8]) -> bool {
        settled(cur, &self.prev, self.w)
    }

    /// Whether it stopped at the height limit.
    pub fn full(&self) -> bool {
        self.full
    }

    /// Whether the last picture could not be lined up (the picture ends where it last could).
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// One more picture of the area. `near`: how far the page was asked to move (by hand
    /// nobody asked: about as far as last time is tried first).
    pub fn push(&mut self, cur: Vec<u8>, near: Option<usize>) -> Step {
        if self.full {
            return Step::Full;
        }
        if cur.len() != self.prev.len() {
            return Step::Lost;
        }
        if self.same(&cur) {
            self.lost = false;
            return Step::Same;
        }
        let bands = row_bands(&cur, self.w, self.h);
        // (the first time the page moves shows how much of the bottom stands still)
        let bottom = if self.started { self.bottom } else { self.bottom.max(still_bottom(&self.prev_bands, &bands).min(self.h / 3)) };
        // (the way it went last time is tried first, about as far as it went then; scrolled
        // back up, the picture kept is the one that lies further down the page)
        // (the automatic capture only ever moves on)
        let tries = [(self.back, near.unwrap_or(self.near)), (!self.back, 0)];
        let moved = tries[..1 + self.by_hand as usize].iter().find_map(|&(back, near)| {
            let (a, b) = if back { (&bands, &self.prev_bands) } else { (&self.prev_bands, &bands) };
            shift_bands(a, b, bottom, near).map(|d| (d, back))
        });
        let Some((d, back)) = moved else {
            self.lost = true;
            return Step::Lost;
        };
        self.lost = false;
        (self.near, self.back) = (d, back);
        if back {
            // (rows that are there already: the place kept stays where the picture ends)
            return Step::Back;
        }
        if !self.started {
            self.started = true;
            self.bottom = bottom;
            self.out.truncate((self.h - bottom) * self.row);
            (self.side_at, self.last_at) = (self.out.len(), self.out.len());
        }
        // (room is kept for the bottom edge: the limit is the whole picture's)
        if self.out.len() / self.row + d + self.bottom > self.max_rows {
            self.full = true;
            return Step::Full;
        }
        // The last d rows of the new picture (above its bottom edge) are new.
        let content = self.h - self.bottom;
        self.out.extend_from_slice(&cur[(content - d) * self.row..content * self.row]);
        self.prev = cur;
        self.prev_bands = bands;
        // (by hand the page comes a few rows at a time: the sides are looked for across a
        // third of the area; the automatic capture moves that far every time)
        if !self.by_hand || (self.out.len() - self.side_at) / self.row >= content / 3 {
            self.seal();
        }
        Step::Added(d)
    }

    /// What stood still at the sides since `side_from` is left plain in the rows added since
    /// (it was shown at the top), as each step of the automatic capture does.
    fn seal(&mut self) {
        let (w, content, at) = (self.w, self.h - self.bottom, self.side_at);
        let d = (self.out.len() - at) / self.row;
        let cur = &self.prev;
        let (left, right) = still_sides(&self.side_from, cur, w, content, self.gap);
        paint_sides(cur, &mut self.out[at..], w, content, left, right);
        // A sidebar that only comes to rest after a while was caught on its way by the stretch
        // before, and would show a second time there.
        if left > self.sides.0 || right > self.sides.1 {
            paint_sides(cur, &mut self.out[self.last_at..at], w, content, left.max(self.sides.0), right.max(self.sides.1));
        }
        // And one that stood still and now leaves is not shown again on its way out.
        match &self.still.0 {
            Some(pic) if left + 2 < self.steady.0 => clear_leaving_side(pic, cur, &mut self.out[at..], w, content, d, left, self.steady.0),
            _ => {}
        }
        match &self.still.1 {
            Some(pic) if right + 2 < self.steady.1 => clear_leaving_side(pic, cur, &mut self.out[at..], w, content, d, w - self.steady.1, w - right),
            _ => {}
        }
        // (the width a side had most often)
        for (width, seen, usual) in [(left, &mut self.seen.0, &mut self.steady.0), (right, &mut self.seen.1, &mut self.steady.1)] {
            if width > 0 {
                *seen.entry(width / 4).or_insert(0u32) += 1;
                let most = seen.iter().max_by_key(|(k, n)| (**n, **k)).map(|(k, _)| *k).unwrap_or(0);
                if most == width / 4 {
                    *usual = width;
                }
            }
        }
        if left > 0 && left + 2 >= self.steady.0 {
            self.still.0 = Some(cur.clone());
        }
        if right > 0 && right + 2 >= self.steady.1 {
            self.still.1 = Some(cur.clone());
        }
        self.sides = (left, right);
        self.last_at = at;
        self.side_from = cur.clone();
        self.side_at = self.out.len();
    }

    /// The joined picture: its bytes and its height.
    pub fn finish(mut self) -> (Vec<u8>, usize) {
        let content = self.h - self.bottom;
        let tail = (self.out.len() - self.side_at) / self.row;
        if tail >= (content / 8).max(16) {
            self.seal();
        } else if tail > 0 {
            // (too short a stretch to look for sides in: those of the stretch before)
            paint_sides(&self.prev, &mut self.out[self.side_at..], self.w, content, self.sides.0, self.sides.1);
        }
        self.out.extend_from_slice(&self.prev[content * self.row..]);
        let h = self.out.len() / self.row;
        (self.out, h)
    }
}

/// How scrolling by hand ends.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum End {
    /// A click or Enter: the picture is joined and goes out as any whole page does.
    Done,
    /// Esc: nothing is kept.
    Cancel,
}

/// What becomes of something the mouse did while the page is scrolled by hand.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Pass {
    /// It is the page's.
    Through,
    /// The page never sees it.
    Swallow,
    /// It is the page's, and before it the button is pressed for the page where it really
    /// went down: what looked like a click became a drag (the scroll bar's thumb).
    Press(i32, i32),
    /// The page never sees it: it was the click that ends the capture.
    Finish,
}

/// The left button while the page is scrolled by hand. A click anywhere ends the capture and
/// never reaches the page; a drag is the page's (its scroll bar is dragged to scroll it). The
/// press is held back until it is known which of the two it is.
#[derive(Default)]
pub struct Clicks {
    held: Option<(i32, i32)>,
    dragging: bool,
}

impl Clicks {
    pub fn down(&mut self, x: i32, y: i32) -> Pass {
        self.held = Some((x, y));
        self.dragging = false;
        Pass::Swallow
    }

    /// The pointer moved; `far`: how far from the press (in pixels) makes it a drag.
    pub fn moved(&mut self, x: i32, y: i32, far: i32) -> Pass {
        match self.held {
            Some((px, py)) if (x - px).abs() > far || (y - py).abs() > far => {
                self.held = None;
                self.dragging = true;
                Pass::Press(px, py)
            }
            _ => Pass::Through,
        }
    }

    pub fn up(&mut self) -> Pass {
        if self.held.take().is_some() {
            Pass::Finish
        } else if std::mem::take(&mut self.dragging) {
            // (the end of a drag the page was given)
            Pass::Through
        } else {
            // (the end of a press from before it began, the click that chose "By hand")
            Pass::Through
        }
    }
}

/// Enter and Esc while the page is scrolled by hand: Enter ends it, Esc cancels it, and
/// neither reaches the page (Enter would follow a link there). A key that was already down
/// when it began (the Enter that chose "By hand") means nothing until it has been let go, and
/// with Ctrl, Alt or the system's key held both are the system's own shortcuts.
pub struct Keys {
    /// Enter and Esc: whether each may mean something (it has been seen up).
    armed: [bool; 2],
    /// The key whose press was taken: its release is taken too.
    took: [bool; 2],
}

impl Keys {
    /// `enter_down`, `esc_down`: whether they are held as it begins.
    pub fn new(enter_down: bool, esc_down: bool) -> Keys {
        Keys { armed: [!enter_down, !esc_down], took: [false; 2] }
    }

    /// A key went down or up (`esc`: Esc, else Enter); `mods`: with Ctrl, Alt or the system's
    /// key held. Whether the page is kept from seeing it, and what it ends.
    pub fn key(&mut self, esc: bool, down: bool, mods: bool) -> (bool, Option<End>) {
        let k = esc as usize;
        if !down {
            self.armed[k] = true;
            return (std::mem::take(&mut self.took[k]), None);
        }
        if !self.armed[k] || mods {
            return (false, None);
        }
        // (held down it repeats: taken every time, and it ended it the first time)
        let first = !std::mem::replace(&mut self.took[k], true);
        (true, first.then_some(if esc { End::Cancel } else { End::Done }))
    }
}

// The control, in design units: as high as the recording's, with the same shadow round it.
pub const PW: f32 = 214.0;
pub use crate::ui::recpill::{PH, PM};
/// The Done button: from where to where along the control, and how high.
const DONE: (f32, f32, f32) = (PW - 62.0, PW - 6.0, 28.0);
/// How long the control takes to come in (s); with less motion it is there at once.
pub const ARRIVE: f32 = 0.18;

/// Where the control stands against the area.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Spot {
    Below,
    Above,
    Inside,
}

/// The size of the control's window at this scaling (the capsule and its shadow).
pub fn size(s: f32) -> (i32, i32) {
    (((PW + 2.0 * PM) * s).round() as i32, ((PH + 2.0 * PM) * s).round() as i32)
}

/// Where the control's window (`ww` by `wh`) goes: just under the area (l, t, r, b), else
/// just above it, else inside it at its bottom edge; kept on the screen `m` sideways.
pub fn place(area: (i32, i32, i32, i32), m: (i32, i32, i32, i32), ww: i32, wh: i32) -> (i32, i32, Spot) {
    let (l, t, r, b) = area;
    let x = ((l + r) / 2 - ww / 2).min(m.2 - ww).max(m.0);
    if b + wh <= m.3 {
        (x, b, Spot::Below)
    } else if t - wh >= m.1 {
        (x, t - wh, Spot::Above)
    } else {
        (x, b - wh, Spot::Inside)
    }
}

/// Whether a point of the control's window (pixels) is on Done.
pub fn on_done(px: i32, py: i32, s: f32) -> bool {
    let o = (PM * s).round();
    let (x, y) = ((px as f32 - o) / s, (py as f32 - o) / s);
    x >= DONE.0 && x < DONE.1 && (y - PH / 2.0).abs() <= DONE.2 / 2.0
}

/// What the control says.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Says {
    /// How tall the joined picture is, in pixels.
    Height(usize),
    /// The page was scrolled too far at once to be lined up.
    Lost,
    /// The picture is as tall as it may be.
    Full,
    /// It is over: the picture is being put together.
    Saving,
}

/// The words of the control: "3 240 px".
pub fn words(says: Says) -> String {
    match says {
        // (the thousands set apart; it never reaches a million: the limit is far below)
        Says::Height(n) if n >= 1000 => format!("{} {:03} px", n / 1000, n % 1000),
        Says::Height(n) => format!("{n} px"),
        Says::Lost => "Scroll back a bit".into(),
        Says::Full => "Height limit".into(),
        Says::Saving => "Saving…".into(),
    }
}

/// The control: the arrow of Whole page, what it says, and Done (`hover`: pointed at).
pub fn render(buf: &mut [u8], lw: i32, lh: i32, s: f32, says: Says, hover: bool) {
    let label = words(says);
    let saving = says == Says::Saving;
    buf.fill(0);
    let o = (PM * s).round();
    let u = |v: f32| o + v * s;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        crate::ui::recpill::capsule(&mut pm, o, PW, s);
        if !saving {
            draw_icon(&mut pm, Icon::Scroll, u(22.0), u(PH / 2.0), 18.0 * s, ink());
            let (x, y, w, h) = (u(DONE.0), u((PH - DONE.2) / 2.0), (DONE.1 - DONE.0) * s, DONE.2 * s);
            fill_rrect(&mut pm, x, y, w, h, h / 2.0, layer(), la(32));
            if hover {
                hover_tile(&mut pm, x, y, w, h, h / 2.0, 1.0, false, true, s);
            }
        }
    }
    let (tw, th) = text::measure(&label, Font::Strong, s);
    let mid = (o + PH * s / 2.0).round() as i32 - th / 2;
    // ("Saving…" sits in the middle; the height beside the arrow)
    let tx = if saving { o + (PW * s - tw as f32) / 2.0 } else { u(38.0) };
    text::draw(buf, lw, lh, tx.round() as i32, mid, &label, Font::Strong, ink(), 255, s);
    if !saving {
        let (dw, dh) = text::measure("Done", Font::Strong, s);
        let dx = u((DONE.0 + DONE.1) / 2.0) - dw as f32 / 2.0;
        text::draw(buf, lw, lh, dx.round() as i32, (o + PH * s / 2.0).round() as i32 - dh / 2, "Done", Font::Strong, if hover { lit_ink(false) } else { ink() }, 255, s);
    }
}

/// How the control comes in, `t` seconds after it was shown: how much of it shows (0 to 255)
/// and how far below its place it still is (pixels). With less motion it is there at once.
pub fn arrive(t: f32, s: f32, reduced: bool) -> (u8, i32) {
    if reduced || t >= ARRIVE {
        return (255, 0);
    }
    let k = crate::ui::anim::ease_out((t / ARRIVE).clamp(0.0, 1.0));
    ((k * 255.0) as u8, ((1.0 - k) * 6.0 * s).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page `w` wide and `rows` high in which no two rows are alike, and no row is plain.
    fn page(w: usize, rows: usize) -> Vec<u8> {
        let mut px = Vec::with_capacity(w * rows * 4);
        for y in 0..rows {
            for x in 0..w {
                let v = (y as u32).wrapping_mul(2654435761).wrapping_add((x as u32 / 7).wrapping_mul(40503)) >> 8;
                px.extend_from_slice(&[v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]);
            }
        }
        px
    }

    /// What the area (`h` high) shows of the page scrolled to `at`.
    fn view(page: &[u8], w: usize, h: usize, at: usize) -> Vec<u8> {
        page[at * w * 4..(at + h) * w * 4].to_vec()
    }

    const W: usize = 320;
    const H: usize = 240;

    #[test]
    fn what_the_user_scrolls_past_is_joined_once() {
        let pg = page(W, 2000);
        let mut j = Joiner::new(view(&pg, W, H, 0), W, H, 1.0, 60_000, true);
        assert_eq!(j.height(), H);
        // (a pause before anything moved)
        assert_eq!(j.push(view(&pg, W, H, 0), None), Step::Same);
        assert_eq!(j.height(), H, "a pause adds nothing");
        let mut top = 0;
        // down in steps of every size, with pauses, and back up a little in between
        for (at, want) in [
            (60, Step::Added(60)),
            (60, Step::Same),
            (63, Step::Added(3)),
            (180, Step::Added(117)),
            (150, Step::Back),
            // (a pause up there: still rows that are already in the picture)
            (150, Step::Back),
            (120, Step::Back),
            (170, Step::Back),
            (180, Step::Same),
            (200, Step::Added(20)),
            (330, Step::Added(130)),
            (300, Step::Back),
            (420, Step::Added(90)),
            (420, Step::Same),
        ] {
            let before = j.height();
            assert_eq!(j.push(view(&pg, W, H, at), None), want, "scrolled to {at}");
            top = top.max(at);
            assert_eq!(j.height(), top + H, "at {at}: as tall as the page seen so far");
            if !matches!(want, Step::Added(_)) {
                assert_eq!(j.height(), before, "nothing is added by a pause or a scroll back up");
            }
        }
        assert!(!j.lost() && !j.full());
        let (px, h) = j.finish();
        assert_eq!(h, 420 + H);
        assert!(px == pg[..h * W * 4], "the joined picture is the page itself: no row twice, none missing");
    }

    #[test]
    fn scrolled_too_far_at_once_keeps_the_place_until_the_page_comes_back() {
        let pg = page(W, 3000);
        let mut j = Joiner::new(view(&pg, W, H, 0), W, H, 1.0, 60_000, true);
        assert_eq!(j.push(view(&pg, W, H, 100), None), Step::Added(100));
        // (a jump of more than the area: nothing in common with the picture before)
        assert_eq!(j.push(view(&pg, W, H, 900), None), Step::Lost);
        assert!(j.lost());
        assert_eq!(j.height(), 100 + H, "nothing is added from a picture that cannot be lined up");
        assert_eq!(j.push(view(&pg, W, H, 1500), None), Step::Lost);
        // back to where it can be lined up, and on from there
        assert_eq!(j.push(view(&pg, W, H, 160), None), Step::Added(60));
        assert!(!j.lost());
        let (px, h) = j.finish();
        assert!(h == 160 + H && px == pg[..h * W * 4]);
    }

    #[test]
    fn a_bar_at_the_bottom_shows_once_at_the_end() {
        let pg = page(W, 2000);
        // (a bar 30 rows high that stays in place: plain, with a line through it)
        let with_bar = |at: usize| {
            let mut v = view(&pg, W, H, at);
            for y in H - 30..H {
                for x in 0..W {
                    let c = if y == H - 15 { 40 } else { 200 };
                    v[(y * W + x) * 4..(y * W + x) * 4 + 3].copy_from_slice(&[c, c, c]);
                }
            }
            v
        };
        let mut j = Joiner::new(with_bar(0), W, H, 1.0, 60_000, true);
        for at in [50, 50, 120, 100, 200] {
            j.push(with_bar(at), None);
        }
        let (px, h) = j.finish();
        assert_eq!(h, 200 + H, "the page seen, and the bar once");
        let content = H - 30;
        assert!(px[..(200 + content) * W * 4] == pg[..(200 + content) * W * 4], "the page above the bar, whole");
        assert!(px[(200 + content) * W * 4..] == with_bar(200)[content * W * 4..], "then the bar");
    }

    #[test]
    fn it_stops_at_the_height_limit_and_says_so() {
        let pg = page(W, 2000);
        let mut j = Joiner::new(view(&pg, W, H, 0), W, H, 1.0, 500, true);
        assert_eq!(j.push(view(&pg, W, H, 150), None), Step::Added(150));
        assert_eq!(j.push(view(&pg, W, H, 300), None), Step::Full, "150 more would be past 500");
        assert!(j.full());
        assert_eq!(j.push(view(&pg, W, H, 310), None), Step::Full);
        let (px, h) = j.finish();
        assert!(h == 150 + H && h <= 500 && px == pg[..h * W * 4], "whole up to where it stopped");
    }

    /// The automatic capture joins with the same code: it is told how far the page was asked
    /// to move, looks for the sides at every step, and never looks for a scroll back up.
    #[test]
    fn the_automatic_capture_joins_its_steps_the_same_way() {
        let pg = page(W, 2000);
        let mut j = Joiner::new(view(&pg, W, H, 0), W, H, 1.0, 60_000, false);
        assert!(j.same(&view(&pg, W, H, 0)) && !j.same(&view(&pg, W, H, 100)));
        assert_eq!(j.push(view(&pg, W, H, 100), Some(100)), Step::Added(100));
        // (the page moved less than it was asked to, at its end: found all the same)
        assert_eq!(j.push(view(&pg, W, H, 240), Some(150)), Step::Added(140));
        assert_eq!(j.rows(), (240 + H - 24, 24));
        // a picture from further up is not lined up: the capture ends there, as it did
        assert_eq!(j.push(view(&pg, W, H, 200), Some(150)), Step::Lost);
        let (px, h) = j.finish();
        assert!(h == 240 + H && px == pg[..h * W * 4]);
    }

    #[test]
    fn a_click_ends_it_and_a_drag_is_the_pages() {
        // a click: the press and the release are both kept from the page
        let mut c = Clicks::default();
        assert_eq!(c.down(100, 100), Pass::Swallow);
        assert_eq!(c.moved(102, 101, 5), Pass::Through, "a hand that trembles is still a click");
        assert_eq!(c.up(), Pass::Finish);
        // a drag (the scroll bar's thumb): the page gets the press where it went down
        let mut c = Clicks::default();
        assert_eq!(c.down(300, 100), Pass::Swallow);
        assert_eq!(c.moved(300, 104, 5), Pass::Through);
        assert_eq!(c.moved(300, 112, 5), Pass::Press(300, 100));
        assert_eq!(c.moved(300, 160, 5), Pass::Through);
        assert_eq!(c.up(), Pass::Through, "the end of a drag ends nothing");
        // and the next click ends it
        assert_eq!(c.down(50, 50), Pass::Swallow);
        assert_eq!(c.up(), Pass::Finish);
        // (the release of the click that chose "By hand", should it come late)
        assert_eq!(Clicks::default().up(), Pass::Through);
    }

    #[test]
    fn enter_finishes_and_esc_cancels_and_neither_reaches_the_page() {
        let mut k = Keys::new(false, false);
        assert_eq!(k.key(false, true, false), (true, Some(End::Done)));
        assert_eq!(k.key(false, true, false), (true, None), "held down, it ended it once");
        assert_eq!(k.key(false, false, false), (true, None), "its release is taken too");
        let mut k = Keys::new(false, false);
        assert_eq!(k.key(true, true, false), (true, Some(End::Cancel)));
        assert_eq!(k.key(true, false, false), (true, None));
        // the Enter that chose "By hand" is still down: it means nothing until it was let go
        let mut k = Keys::new(true, false);
        assert_eq!(k.key(false, true, false), (false, None));
        assert_eq!(k.key(false, false, false), (false, None));
        assert_eq!(k.key(false, true, false), (true, Some(End::Done)));
        // Ctrl+Esc and Alt+Enter are the system's and the page's
        let mut k = Keys::new(false, false);
        assert_eq!(k.key(true, true, true), (false, None));
        assert_eq!(k.key(true, false, true), (false, None));
        assert_eq!(k.key(false, true, true), (false, None));
    }

    #[test]
    fn the_control_stands_below_the_area_else_above_else_inside() {
        let m = (0, 0, 1920, 1080);
        let (ww, wh) = size(1.0);
        assert_eq!((ww, wh), (242, 68));
        // room below: just under the area, centred on it
        assert_eq!(place((400, 200, 1000, 700), m, ww, wh), (700 - ww / 2, 700, Spot::Below));
        // the area reaches the bottom of the screen: above it
        assert_eq!(place((400, 200, 1000, 1060), m, ww, wh), (700 - ww / 2, 200 - wh, Spot::Above));
        // no room above either: inside, at its bottom edge
        assert_eq!(place((400, 20, 1000, 1070), m, ww, wh), (700 - ww / 2, 1070 - wh, Spot::Inside));
        // (never off the screen sideways)
        assert_eq!(place((0, 200, 100, 700), m, ww, wh).0, 0);
        assert_eq!(place((1850, 200, 1920, 700), m, ww, wh).0, 1920 - ww);
        // a second screen to the left, with its own edges
        assert_eq!(place((-1800, 100, -1000, 600), (-1920, 0, 0, 1080), ww, wh), (-1400 - ww / 2, 600, Spot::Below));
    }

    #[test]
    fn the_control_says_the_height_and_done_is_where_it_is_drawn() {
        assert_eq!(words(Says::Height(0)), "0 px");
        assert_eq!(words(Says::Height(980)), "980 px");
        assert_eq!(words(Says::Height(3240)), "3 240 px");
        assert_eq!(words(Says::Height(120_000)), "120 000 px");
        for s in [1.0f32, 1.25, 1.5, 2.0, 3.0] {
            let (lw, lh) = size(s);
            let o = (PM * s).round();
            // everything it can say fits between the arrow and Done
            for says in [Says::Height(120_000), Says::Lost, Says::Full] {
                let tw = text::measure(&words(says), Font::Strong, s).0 as f32;
                assert!(38.0 * s + tw <= (DONE.0 - 4.0) * s, "{says:?} at {s}: {tw}");
            }
            assert!(text::measure("Done", Font::Strong, s).0 as f32 <= (DONE.1 - DONE.0 - 12.0) * s);
            // Done is hit where it is, and nowhere else
            let mid = ((o + (DONE.0 + DONE.1) / 2.0 * s) as i32, (o + PH / 2.0 * s) as i32);
            assert!(on_done(mid.0, mid.1, s));
            assert!(!on_done((o + 30.0 * s) as i32, mid.1, s) && !on_done(mid.0, 2, s) && !on_done(lw - 2, mid.1, s));
            // pointed at, only Done changes; and a new height changes the picture
            let pic = |says: Says, hover: bool| {
                let mut buf = vec![0u8; (lw * lh * 4) as usize];
                render(&mut buf, lw, lh, s, says, hover);
                buf
            };
            let (a, b) = (pic(Says::Height(3240), false), pic(Says::Height(3240), true));
            assert!(a != b);
            for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
                if p != q {
                    let x = (i as i32 % lw) as f32;
                    assert!(x >= o + (DONE.0 - 14.0) * s, "the hover reached {x} at {s}");
                }
            }
            assert!(a != pic(Says::Height(3300), false));
            // (the capsule's own shadow stays inside its window: the edge is see-through)
            assert!(a[3] == 0 && a[a.len() - 1] == 0);
        }
    }

    #[test]
    fn the_control_comes_in_and_with_less_motion_it_is_there_at_once() {
        assert_eq!(arrive(0.0, 2.0, false), (0, 12));
        let (a, dy) = arrive(ARRIVE / 2.0, 2.0, false);
        assert!(a > 100 && a < 255 && dy > 0 && dy < 12);
        assert_eq!(arrive(ARRIVE, 2.0, false), (255, 0));
        assert_eq!(arrive(0.0, 2.0, true), (255, 0));
    }

    /// How long the control takes to draw at 200 % and 300 %, and how long one more picture of
    /// a 4K-wide area takes to join: for 120 frames a second the control must be under 8.3 ms.
    /// (`cargo test --release hand_frame_time -- --ignored --nocapture`)
    #[test]
    #[ignore]
    fn hand_frame_time() {
        for s in [2.0f32, 3.0] {
            let (lw, lh) = size(s);
            let mut buf = vec![0u8; (lw * lh * 4) as usize];
            let mut times = Vec::new();
            for k in 0..60 {
                let t0 = std::time::Instant::now();
                render(&mut buf, lw, lh, s, Says::Height(3000 + k * 37), k % 2 == 0);
                times.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(|a, b| a.total_cmp(b));
            eprintln!("the control at {s}: median {:.2} ms, worst {:.2} ms", times[times.len() / 2], times[times.len() - 1]);
        }
        let (w, h) = (3840usize, 1800usize);
        let pg = page(w, 6000);
        let mut j = Joiner::new(view(&pg, w, h, 0), w, h, 2.0, 120_000, true);
        let mut times = Vec::new();
        for at in [40, 80, 120, 400, 900, 880, 1500, 1500, 2300] {
            let v = view(&pg, w, h, at);
            let t0 = std::time::Instant::now();
            let step = j.push(v, None);
            times.push((t0.elapsed().as_secs_f64() * 1000.0, step));
        }
        eprintln!("joining 3840 x 1800: {times:.1?}");
    }
}
