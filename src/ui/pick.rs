//! A short list to pick one thing from, in Skyshot's glass: a title and a row for each choice
//! (the computers of the group a pinned picture can be pinned on). Here is how it is measured
//! and drawn; its window is each system's own, and closes on a pick, on Esc and on a click
//! anywhere else.

use crate::draw::*;
use crate::glass;
use crate::text::{self, Font};
use tiny_skia::{Pixmap, PixmapMut};

/// The list's width, in design units.
pub const W: f32 = 232.0;
/// Room around it for its shadow.
pub const M: f32 = 30.0;
const HEAD_H: f32 = 34.0;
const ROW_H: f32 = 36.0;
const PAD: f32 = 6.0;
/// The most rows it shows.
pub const MAX: usize = 8;

pub struct View {
    pub title: String,
    pub rows: Vec<String>,
    pub hover: Option<usize>,
}

impl View {
    pub fn new(title: &str, rows: &[String]) -> View {
        View { title: title.to_string(), rows: rows.iter().take(MAX).cloned().collect(), hover: None }
    }

    /// The list's height, in design units.
    pub fn height(&self) -> f32 {
        HEAD_H + self.rows.len() as f32 * ROW_H + PAD
    }

    /// The row at (x, y), in design units from the list's top left corner.
    pub fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        if !(PAD..W - PAD).contains(&x) || y < HEAD_H {
            return None;
        }
        let i = ((y - HEAD_H) / ROW_H) as usize;
        (i < self.rows.len()).then_some(i)
    }

    /// An arrow key: the row above or below the one lit (from none: the first, or the last).
    pub fn step(&mut self, down: bool) {
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        self.hover = Some(match (self.hover, down) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        });
    }
}

/// Draws the list into a premultiplied BGRA buffer of lw x lh pixels (the list and the room
/// for its shadow). `bd` is the blurred screen behind it.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>) {
    buf.fill(0);
    let o = (M * s).round();
    let u = |x: f32| o + x * s;
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        glass::panel(&mut pm, bd, o, o, W * s, (v.height() * s).round(), 12.0 * s, s * 0.8, 150);
        fill_rect(&mut pm, u(0.0) + 1.0, u(HEAD_H - 2.0).round(), W * s - 2.0, 1.0, layer(), la(18));
        for (i, _) in v.rows.iter().enumerate() {
            let y = HEAD_H + i as f32 * ROW_H;
            if v.hover == Some(i) {
                fill_rrect(&mut pm, u(PAD), u(y + 2.0), (W - 2.0 * PAD) * s, (ROW_H - 4.0) * s, 7.0 * s, layer(), la(30));
            }
            draw_icon(&mut pm, Icon::Monitor, u(PAD + 18.0), u(y + ROW_H / 2.0), 15.0 * s, if v.hover == Some(i) { ACCENT } else { soft() });
        }
    }
    let title = crate::ui::panel::fit_end(&v.title, W - 28.0, Font::Small, s);
    text::draw(buf, lw, lh, (o + 14.0 * s).round() as i32, (o + (HEAD_H - 2.0 - th(Font::Small)) / 2.0 * s).round() as i32, &title, Font::Small, muted(), 255, s);
    for (i, name) in v.rows.iter().enumerate() {
        let y = HEAD_H + i as f32 * ROW_H;
        let name = crate::ui::panel::fit_end(name, W - PAD - 36.0 - 14.0, Font::Body, s);
        text::draw(buf, lw, lh, (o + (PAD + 36.0) * s).round() as i32, (o + (y + (ROW_H - th(Font::Body)) / 2.0) * s).round() as i32, &name, Font::Body, if v.hover == Some(i) { ink() } else { soft() }, 255, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: usize) -> View {
        View::new("Pin on", &(0..n).map(|i| format!("Computer {i}")).collect::<Vec<_>>())
    }

    #[test]
    fn a_row_is_hit_where_it_is_drawn_and_nothing_else_is_one() {
        let v = view(3);
        assert_eq!(v.row_at(W / 2.0, HEAD_H + 1.0), Some(0));
        assert_eq!(v.row_at(W / 2.0, HEAD_H + ROW_H + ROW_H / 2.0), Some(1));
        assert_eq!(v.row_at(W / 2.0, HEAD_H + 3.0 * ROW_H - 1.0), Some(2));
        assert_eq!(v.row_at(W / 2.0, HEAD_H + 3.0 * ROW_H + 1.0), None);
        assert_eq!(v.row_at(W / 2.0, HEAD_H - 1.0), None);
        assert_eq!(v.row_at(2.0, HEAD_H + 10.0), None);
        assert_eq!(v.row_at(W + 5.0, HEAD_H + 10.0), None);
        assert!((v.height() - (HEAD_H + 3.0 * ROW_H + PAD)).abs() < 0.01);
    }

    #[test]
    fn no_more_rows_than_fit_are_shown() {
        assert_eq!(view(40).rows.len(), MAX);
        assert_eq!(view(0).row_at(W / 2.0, HEAD_H + 5.0), None);
    }

    #[test]
    fn the_arrow_keys_go_round_the_rows() {
        let mut v = view(3);
        v.step(true);
        assert_eq!(v.hover, Some(0));
        v.step(false);
        assert_eq!(v.hover, Some(2));
        v.step(true);
        assert_eq!(v.hover, Some(0));
        let mut v = view(3);
        v.step(false);
        assert_eq!(v.hover, Some(2));
        let mut none = view(0);
        none.step(true);
        assert_eq!(none.hover, None);
    }

    #[test]
    fn the_list_is_drawn_whole() {
        for s in [1.0f32, 1.5, 2.0] {
            let mut v = View::new("Pin on", &["Office PC".to_string(), "A MacBook with a very long name indeed, longer than the list".to_string()]);
            v.hover = Some(1);
            let (lw, lh) = (((W + 2.0 * M) * s).round() as i32, ((v.height() + 2.0 * M) * s).round() as i32);
            let mut buf = vec![0u8; (lw * lh * 4) as usize];
            draw(&mut buf, lw, lh, s, &v, None);
            let at = |x: f32, y: f32| buf[((((M + y) * s) as i32 * lw + ((M + x) * s) as i32) * 4 + 3) as usize];
            assert!(at(W / 2.0, HEAD_H + ROW_H / 2.0) > 150);
            assert!(at(W / 2.0, v.height() - 2.0) > 100);
            assert_eq!(buf[3], 0);
            // (nothing is drawn beyond the list's right edge, however long a name is)
            assert!(at(W + M - 2.0, HEAD_H + ROW_H * 1.5) < 60);
        }
    }
}
