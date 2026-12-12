//! A picture marked up again: one that was captured earlier (an entry of the clipboard
//! history) is laid over the screen and opens selected in the capture overlay, where every
//! tool works on it and Copy and Save give it back with the new marks.
//!
//! The picture lies in the middle of the screen the pointer is on, pixel for pixel whenever it
//! fits there. One larger than that screen is shown smaller; what is copied and saved is still
//! the whole picture, with the marks made as much larger as the picture was shown smaller
//! (`Overlay::picture`). That holds while the selection is the picture: moved or resized, the
//! selection is an area of the screen as in any capture, the picture lying on it.
//!
//! What the screen is now has no part in it, so the commands that take the screen again
//! (Whole page, Delay capture, Record, GIF) are not offered (`Overlay::live_ok`).
//!
//! This is a part of the overlay (a child module: it reaches the overlay's own fields).

use super::*;
use crate::output::Image;

/// The picture being marked up: all of it, and where it lies in the overlay's picture.
pub struct Laid {
    pub full: Image,
    pub rect: R,
}

/// Where a picture of w x h lies in `area` (the part of a screen that is free): in its middle,
/// at its own size when it fits, else as large as fits with its proportions kept.
pub fn place(w: u32, h: u32, area: R) -> R {
    let (aw, ah) = (area.w().max(1), area.h().max(1));
    let (w, h) = (w.max(1), h.max(1));
    let (pw, ph) = if w as i64 <= aw as i64 && h as i64 <= ah as i64 {
        (w as i32, h as i32)
    } else {
        // (as `output::shrink` sizes it: the picture shown is made by it)
        let k = (aw as f64 / w as f64).min(ah as f64 / h as f64);
        (((w as f64 * k).round() as i32).clamp(1, aw), ((h as f64 * k).round() as i32).clamp(1, ah))
    };
    let (l, t) = (area.l + (aw - pw) / 2, area.t + (ah - ph) / 2);
    R { l, t, r: l + pw, b: t + ph }
}

/// Lays the picture over the shot, in the middle of `area` (in the shot's coordinates; kept to
/// the shot), and says where it lies. A see-through picture (a freeform area) lies on white.
pub fn lay(shot: &mut Shot, img: &Image, area: R) -> R {
    let whole = R { l: 0, t: 0, r: shot.w, b: shot.h };
    let area = R { l: area.l.max(0), t: area.t.max(0), r: area.r.min(shot.w), b: area.b.min(shot.h) };
    let area = if area.w() > 0 && area.h() > 0 { area } else { whole };
    let rect = place(img.w, img.h, area);
    let small;
    let src = if rect.w() as u32 == img.w && rect.h() as u32 == img.h {
        img
    } else {
        small = crate::output::shrink(img, rect.w() as u32, rect.h() as u32);
        &small
    };
    let (sw, w) = (shot.w as usize, (rect.w() as usize).min(src.w as usize));
    for y in 0..(rect.h() as usize).min(src.h as usize) {
        let (d, s) = (((rect.t as usize + y) * sw + rect.l as usize) * 4, y * src.w as usize * 4);
        shot.px[d..d + w * 4].copy_from_slice(&src.px[s..s + w * 4]);
        for p in shot.px[d..d + w * 4].chunks_exact_mut(4) {
            p[3] = 255;
        }
    }
    rect
}

impl Overlay {
    /// An overlay over `shot` with the picture `img` laid on it, in the free part `area` of
    /// the screen the pointer is on: the picture is the selection, and the menu is open on it.
    pub fn with_picture(mut shot: Shot, img: Image, area: R, scale: f32, wins: Vec<R>, monitors: Vec<R>, color: u32, width: f32) -> Overlay {
        let img = crate::output::on_white(&img);
        let rect = lay(&mut shot, &img, area);
        let mut o = Overlay::bare(shot, scale, false, Some(rect), wins, monitors, color, width);
        // ("Copy text" or "Freeform area" asked for the next capture are not for this one)
        (o.text, o.free) = (false, false);
        o.laid = Some(Laid { full: img, rect });
        o.open_ring((rect.l + rect.r) / 2, (rect.t + rect.b) / 2);
        o
    }

    /// Whether what takes the screen again can be asked for: not over a picture that is
    /// marked up again, where the screen as it is now has no part.
    pub fn live_ok(&self) -> bool {
        self.laid.is_none()
    }

    /// The picture being marked up, whole, when it was shown smaller and the selection is
    /// still all of it: (the picture, how much larger it is than shown, across and down).
    fn laid_whole(&self) -> Option<(&Laid, f32, f32)> {
        let p = self.laid.as_ref()?;
        let whole = self.sel == Some(p.rect) && self.shape.is_none();
        let smaller = p.rect.w() as u32 != p.full.w || p.rect.h() as u32 != p.full.h;
        (whole && smaller).then(|| (p, p.full.w as f32 / p.rect.w() as f32, p.full.h as f32 / p.rect.h() as f32))
    }

    /// The size of what is copied when that is not the selection's: a picture marked up again
    /// that is shown smaller.
    pub(super) fn out_size(&self) -> Option<(i32, i32)> {
        self.laid_whole().map(|(p, _, _)| (p.full.w as i32, p.full.h as i32))
    }

    /// The whole of a picture that was shown smaller, with the marks at its own size; None
    /// when the selection is an area of the overlay's picture as in any capture.
    pub(super) fn laid_picture(&self, marks: bool) -> Option<Image> {
        let (p, kx, ky) = self.laid_whole()?;
        let mut img = p.full.clone();
        if marks && !self.marks.is_empty() {
            let on: Vec<Mark> = self.marks.iter().map(|m| m.scaled(p.rect.l as f32, p.rect.t as f32, kx, ky)).collect();
            let mut pm = tiny_skia::PixmapMut::from_bytes(&mut img.px, p.full.w, p.full.h)?;
            crate::draw::draw_spots(&mut pm, &on, (0.0, 0.0, p.full.w as f32, p.full.h as f32), 0.0, 0.0, 1.0);
            for m in &on {
                crate::draw::draw_mark_in(&mut pm, m, 0.0, 0.0, 1.0, None);
            }
        }
        Some(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: R = R { l: 0, t: 0, r: 1600, b: 1000 };
    /// The free part of the screen: all of it but a taskbar.
    const AREA: R = R { l: 0, t: 0, r: 1600, b: 952 };

    fn shot() -> Shot {
        Shot { x: 0, y: 0, w: 1600, h: 1000, px: (0..1600 * 1000).flat_map(|i| [(i % 251) as u8, (i / 1600 % 241) as u8, ((i * 7) % 239) as u8, 255]).collect() }
    }

    /// A picture with something different in every pixel (and unlike the screen's).
    fn pic(w: u32, h: u32) -> Image {
        Image { w, h, px: (0..w * h).flat_map(|i| [(i % 199) as u8, 255 - (i / w % 211) as u8, ((i * 3) % 233) as u8, 255]).collect() }
    }

    fn open(img: &Image) -> Overlay {
        Overlay::with_picture(shot(), img.clone(), AREA, 1.0, Vec::new(), vec![SCREEN], COLORS[0], 5.0)
    }

    #[test]
    fn a_picture_that_fits_lies_in_the_middle_pixel_for_pixel() {
        for (w, h) in [(640, 400), (1, 1), (1600, 952), (333, 951)] {
            let r = place(w, h, AREA);
            assert_eq!((r.w() as u32, r.h() as u32), (w, h), "{w} x {h} was scaled");
            assert!(((r.l - AREA.l) - (AREA.r - r.r)).abs() <= 1 && ((r.t - AREA.t) - (AREA.b - r.b)).abs() <= 1, "{w} x {h} is not in the middle: {r:?}");
        }
        // (on the screen the pointer is on, wherever that screen lies)
        let second = R { l: 1600, t: -200, r: 3520, b: 880 };
        let r = place(800, 600, second);
        assert_eq!((r.l, r.t, r.w(), r.h()), (1600 + 560, -200 + 240, 800, 600));
    }

    #[test]
    fn the_picture_is_the_selection_and_the_screen_shows_it_as_it_is() {
        let img = pic(640, 400);
        let o = open(&img);
        let rect = place(640, 400, AREA);
        assert_eq!(o.sel, Some(rect));
        assert_eq!(o.laid.as_ref().map(|p| p.rect), Some(rect));
        // (every pixel of it, and the screen around it untouched)
        let was = shot();
        for (x, y) in [(rect.l, rect.t), (rect.r - 1, rect.b - 1), (rect.l + 311, rect.t + 207)] {
            let (i, j) = (((y * 1600 + x) * 4) as usize, (((y - rect.t) * 640 + x - rect.l) * 4) as usize);
            assert_eq!(o.shot.px[i..i + 4], img.px[j..j + 4]);
        }
        for (x, y) in [(rect.l - 1, rect.t), (rect.r, rect.b - 1), (0, 0), (1599, 999)] {
            let i = ((y * 1600 + x) * 4) as usize;
            assert_eq!(o.shot.px[i..i + 4], was.px[i..i + 4]);
        }
        // (with nothing drawn, what is copied is the picture itself)
        let out = o.picture(true).expect("a picture");
        assert_eq!((out.w, out.h), (640, 400));
        assert!(out.px == img.px);
    }

    #[test]
    fn the_menu_opens_on_the_picture_as_the_user_chose_it() {
        let img = pic(640, 400);
        let o = open(&img);
        // (the toolbar or the ring, by the setting: one of the two is there to be used)
        if o.ring_mode() {
            assert!(o.ring.is_some(), "the ring did not open on the picture");
        } else {
            assert!(o.layout().is_some(), "no toolbar on the picture");
        }
    }

    #[test]
    fn copy_gives_the_picture_with_the_new_marks() {
        let img = pic(640, 400);
        let mut o = open(&img);
        let r = o.sel.unwrap();
        o.marks.push(Mark::Rect { l: (r.l + 100) as f32, t: (r.t + 80) as f32, r: (r.l + 300) as f32, b: (r.t + 200) as f32, color: 0xff0000, width: 6.0 });
        let out = o.picture(true).expect("a picture");
        assert_eq!((out.w, out.h), (640, 400));
        let at = |x: usize, y: usize| &out.px[(y * 640 + x) * 4..(y * 640 + x) * 4 + 3];
        // (the mark where it was drawn, the picture everywhere else)
        assert_eq!(at(200, 80), [0, 0, 255], "no mark in what is copied");
        assert_eq!(at(100, 140), [0, 0, 255]);
        for (x, y) in [(10, 10), (200, 140), (500, 300), (639, 399)] {
            assert_eq!(at(x, y), &img.px[(y * 640 + x) * 4..(y * 640 + x) * 4 + 3], "the picture changed at {x}, {y}");
        }
        // (and without the marks, the picture as it came)
        assert!(o.picture(false).unwrap().px == img.px);
    }

    #[test]
    fn a_picture_larger_than_the_screen_is_shown_smaller_and_copied_whole() {
        let img = pic(3200, 1904);
        let mut o = open(&img);
        let r = o.sel.unwrap();
        // (shown as large as fits, its proportions kept, in the middle)
        assert_eq!((r.w(), r.h()), (1600, 952));
        assert_eq!((r.l, r.t), (0, 0));
        // (a mark drawn on what is shown...)
        o.marks.push(Mark::Rect { l: (r.l + 100) as f32, t: (r.t + 80) as f32, r: (r.l + 300) as f32, b: (r.t + 200) as f32, color: 0xff0000, width: 6.0 });
        let out = o.picture(true).expect("a picture");
        // (...is on the whole picture, twice as far in and twice as thick)
        assert_eq!((out.w, out.h), (3200, 1904));
        let at = |x: usize, y: usize| &out.px[(y * 3200 + x) * 4..(y * 3200 + x) * 4 + 3];
        assert_eq!(at(400, 160), [0, 0, 255]);
        assert_eq!(at(200, 280), [0, 0, 255]);
        // (twice as thick as it was drawn: 7.2 pixels where it showed as 3.6)
        assert_eq!(at(400, 162), [0, 0, 255]);
        assert_eq!(at(400, 157), [0, 0, 255]);
        assert_ne!(at(400, 165), [0, 0, 255]);
        let shown = crate::output::crop(&o.shot, r.l, r.t, r.r, r.b, &o.marks).unwrap();
        assert_eq!(shown.px[(80 * 1600 + 200) * 4..(80 * 1600 + 200) * 4 + 3], [0, 0, 255]);
        assert_ne!(shown.px[(83 * 1600 + 200) * 4..(83 * 1600 + 200) * 4 + 3], [0, 0, 255]);
        for (x, y) in [(20, 20), (400, 280), (3199, 1903)] {
            assert_eq!(at(x, y), &img.px[(y * 3200 + x) * 4..(y * 3200 + x) * 4 + 3], "the picture changed at {x}, {y}");
        }
        assert!(o.picture(false).unwrap().px == img.px, "the picture lost quality");
        // (the size shown is the size copied)
        assert_eq!(o.out_size(), Some((3200, 1904)));
        assert_eq!(open(&pic(640, 400)).out_size(), None);
        // (a tall one: as high as the free part of the screen)
        let tall = open(&pic(500, 4000));
        let r = tall.sel.unwrap();
        assert_eq!((r.w(), r.h()), (119, 952));
        assert_eq!(tall.picture(true).map(|i| (i.w, i.h)), Some((500, 4000)));
    }

    #[test]
    fn a_selection_changed_by_hand_is_an_area_of_the_screen_again() {
        let mut o = open(&pic(3200, 1904));
        o.sel = Some(R { l: 100, t: 100, r: 500, b: 400 });
        assert_eq!(o.picture(true).map(|i| (i.w, i.h)), Some((400, 300)));
    }

    #[test]
    fn what_takes_the_screen_again_is_not_offered_over_a_picture() {
        let mut o = open(&pic(640, 400));
        let live = [Btn::Scroll, Btn::Delay, Btn::Record, Btn::Gif];
        assert!(o.groups_all().iter().flatten().all(|b| !live.contains(b)), "the toolbar offers a live command");
        for kind in [radial::Kind::One, radial::Kind::Two] {
            assert!(o.ring_acts(kind).iter().all(|b| !live.contains(b)), "the ring offers a live command");
            assert!(o.ring_acts(kind).contains(&Btn::Copy) && o.ring_acts(kind).contains(&Btn::Save));
        }
        for m in [Mi::Scroll, Mi::Record, Mi::Gif] {
            assert!(!o.menu_enabled(m));
        }
        for c in [b'R', b'L', b'G', b'D'] {
            assert!(o.key_down(Key::Letter(c), true, false) == Action::None, "Ctrl+{} did something", c as char);
        }
        // (an ordinary capture offers them as ever)
        let plain = Overlay::new(shot(), 1.0, false, Some(R { l: 200, t: 150, r: 1200, b: 650 }), Vec::new(), vec![SCREEN], COLORS[0], 5.0);
        assert!(plain.groups_all().iter().flatten().any(|b| *b == Btn::Record));
        assert!(plain.menu_enabled(Mi::Record));
    }

    #[test]
    fn marks_grow_with_the_picture() {
        let a = Mark::Arrow(Arrow::new(110.0, 120.0, 210.0, 220.0, 0xff0000, 5.0)).scaled(100.0, 100.0, 2.0, 2.0);
        assert!(a == Mark::Arrow(Arrow::new(20.0, 40.0, 220.0, 240.0, 0xff0000, 10.0)));
        let t = Mark::Text { x: 150.0, y: 130.0, text: "a".into(), color: 1, px: 18.0 }.scaled(100.0, 100.0, 3.0, 3.0);
        assert!(t == Mark::Text { x: 150.0, y: 90.0, text: "a".into(), color: 1, px: 54.0 });
        let b = Mark::Blur { l: 100.0, t: 100.0, r: 200.0, b: 150.0, k: 1.0 }.scaled(100.0, 100.0, 2.0, 2.0);
        assert!(b == Mark::Blur { l: 0.0, t: 0.0, r: 200.0, b: 100.0, k: 2.0 });
        // (a pen's line comes out as much thicker as the picture is larger)
        for marker in [false, true] {
            let Mark::Pen { width, .. } = (Mark::Pen { pts: vec![(0.0, 0.0), (9.0, 9.0)], color: 1, width: 5.0, marker }).scaled(0.0, 0.0, 2.0, 2.0) else { panic!() };
            assert!((crate::draw::pen_width(width, marker) - 2.0 * crate::draw::pen_width(5.0, marker)).abs() < 0.01);
        }
    }
}
