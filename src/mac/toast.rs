//! The window of Skyshot's own small notes (how one is drawn: ui/note.rs). One at a time,
//! bottom centre of the screen the mouse is on; it fades in, stays a few seconds and fades
//! out. A click shows the file it names in the Finder.

use super::capture;
use super::surface::{Ev, Kind, Surface, LEVEL_OVERLAY};
use crate::glass;
use crate::ui::note::{self, H, M};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;

struct Toast {
    surface: Surface,
    start: Instant,
    hold: u128,
    file: Option<PathBuf>,
}

thread_local! {
    static TOAST: RefCell<Option<Toast>> = const { RefCell::new(None) };
}

/// Shows a note. When `detail` is the path of a file, a click on the note shows that file in
/// its folder.
pub fn show(title: &str, detail: &str) {
    close();
    let (mx, my) = capture::mouse();
    let Some(screen) = capture::screen_at(mx, my) else { return };
    let s = screen.scale as f32;
    let file = Some(PathBuf::from(detail)).filter(|p| p.is_absolute() && p.exists());
    let (detail, w) = note::measure(title, detail, s);
    // (in points: the window; in pixels: the note inside it)
    let (ww, wh) = ((w + 2.0 * M) as f64, (H + 2.0 * M) as f64);
    let (pw, ph, m) = ((w * s).round() as i32, (H * s).round() as i32, (M * s).round() as i32);
    let (vx, vy, vw, vh) = screen.visible;
    let px = vx + vw / 2.0 - w as f64 / 2.0;
    let py = vy + vh - H as f64 - 26.0;

    // What is behind the note, for the glass (only when Skyshot may see the screen).
    let bd = capture::allowed()
        .then(|| capture::capture_points(px, py, w as f64, H as f64))
        .flatten()
        .and_then(|(bw, bh, bpx)| glass::backdrop(&bpx, bw as usize, bh as usize, 0, 0, pw, ph));

    // (above the overlay too: a note such as "No text found" is said while it stays open)
    let Some(mut surface) = Surface::new(Kind::Note, px - M as f64, py - M as f64, ww, wh, screen.scale, LEVEL_OVERLAY + 1, false, false) else { return };
    // A note never shows up in a screenshot or a recording.
    surface.hide_from_capture();
    let good = file.is_some() || title.starts_with("Copied");
    let (lw, lh) = (surface.w, surface.h);
    let _ = m;
    note::render(&mut surface.buf, lw, lh, s, title, &detail, bd.as_ref(), pw, ph, good);
    surface.set_alpha(0);
    surface.show(false);
    let hold = note::hold_ms(&detail);
    TOAST.with(|t| *t.borrow_mut() = Some(Toast { surface, start: Instant::now(), hold, file }));
    super::start_timer(super::Timer::Note, 1.0 / 60.0);
}

pub fn is_open() -> bool {
    TOAST.with(|t| t.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn close() {
    if let Some(t) = TOAST.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        super::stop_timer(super::Timer::Note);
        t.surface.close();
    }
}

/// The timer of the fade.
pub fn tick() {
    let over = TOAST.with(|t| {
        let Ok(g) = t.try_borrow() else { return false };
        let Some(t) = g.as_ref() else { return false };
        match note::alpha_at(t.start.elapsed().as_millis(), t.hold) {
            Some(a) => {
                t.surface.set_alpha(a);
                false
            }
            None => true,
        }
    });
    if over {
        close();
    }
}

pub fn event(ev: Ev) {
    match ev {
        Ev::Draw(dirty) => TOAST.with(|t| {
            if let Ok(g) = t.try_borrow() {
                if let Some(t) = g.as_ref() {
                    t.surface.blit(dirty);
                }
            }
        }),
        Ev::MouseUp(..) => {
            let file = TOAST.with(|t| t.try_borrow().ok().and_then(|g| g.as_ref().and_then(|t| t.file.clone())));
            close();
            if let Some(f) = file {
                super::files::reveal(&f);
            }
        }
        _ => {}
    }
}
