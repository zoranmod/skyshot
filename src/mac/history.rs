//! The clipboard history window on a Mac. What it shows is the shared ui/history.rs; the list
//! is src/history.rs. Here: the window, the mouse and keys, and putting an entry back on the
//! pasteboard.

use super::capture;
use super::surface::{Ev, Kind, Surface, LEVEL_FLOAT};
use crate::glass;
use crate::ui::history::{draw, follow, items, Item, View, H, HEAD, M, ROWS, W};
use objc2_foundation::NSPoint;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::cell::RefCell;
use tiny_skia::Pixmap;

struct Win {
    surface: Surface,
    bd: Option<Pixmap>,
    s: f32,
    view: View,
    /// The app that was in front, to hand the keyboard back to (where the text is pasted).
    before: Option<Retained<AnyObject>>,
    /// What the wheel has moved since the last row.
    wheel: f64,
    /// The history's change count when the list was last read (see `tick`).
    seen: u64,
    /// The window is being moved by its header: where the pointer and the window's corner
    /// were when the button went down (points; the pointer from the top of the screen).
    drag: Option<((f64, f64), NSPoint)>,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

impl Win {
    fn render(&mut self) {
        let (lw, lh) = (self.surface.w, self.surface.h);
        draw(&mut self.surface.buf, lw, lh, self.s, &self.view, self.bd.as_ref());
        self.surface.invalidate(None);
    }

    fn item_at(&self, mx: i32, my: i32) -> Option<Item> {
        let (x, y) = (mx as f32 / self.s - M, my as f32 / self.s - M);
        items(&self.view).into_iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| i)
    }

    fn scroll(&mut self, by: isize) {
        let max = self.view.entries.len().saturating_sub(ROWS) as isize;
        self.view.scroll = (self.view.scroll as isize + by).clamp(0, max) as usize;
        self.render();
    }
}

pub fn is_open() -> bool {
    WIN.with(|w| w.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// The shortcut: opens the window, or closes it when it is open.
pub fn toggle() {
    if is_open() {
        close(false);
    } else {
        open();
    }
}

/// Opens the window in the middle of the screen the pointer is on.
pub fn open() {
    if is_open() {
        return;
    }
    let (mx, my) = capture::mouse();
    let Some(screen) = capture::screen_at(mx, my) else { return };
    let (vx, vy, vw, vh) = screen.visible;
    let (x, y) = (vx + (vw - W as f64) / 2.0, vy + (vh - H as f64) / 2.0);
    let s = screen.scale as f32;
    let (pw, ph) = ((W * s) as i32, (H * s) as i32);
    let bd = capture::allowed()
        .then(|| capture::capture_points(x, y, W as f64, H as f64))
        .flatten()
        .and_then(|(bw, bh, px)| glass::backdrop(&px, bw as usize, bh as usize, 0, 0, pw, ph));
    let m = M as f64;
    let Some(surface) = Surface::new(Kind::History, x - m, y - m, W as f64 + 2.0 * m, H as f64 + 2.0 * m, screen.scale, LEVEL_FLOAT, true, false) else { return };
    let before: Option<Retained<AnyObject>> = unsafe {
        let ws: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![&*ws, frontmostApplication]
    };
    let seen = crate::history::changes();
    let view = View { entries: crate::history::entries(), scroll: 0, selected: 0, hover: None, this: "This Mac", pinned: false, flash: None };
    let mut w = Win { surface, bd, s, view, before, wheel: 0.0, seen, drag: None };
    w.render();
    WIN.with(|c| *c.borrow_mut() = Some(w));
    WIN.with(|c| {
        if let Some(w) = c.borrow().as_ref() {
            w.surface.appear(true);
        }
    });
    super::start_timer(super::Timer::History, 0.3);
}

/// While the window is open: what was copied meanwhile (here or on another computer) shows at
/// once. The entry the arrow keys were on stays chosen, found again by its text and its
/// picture (every picture has empty text: the picture's name tells them apart).
pub fn tick() {
    WIN.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return };
        let Some(w) = g.as_mut() else { return };
        let n = crate::history::changes();
        if n == w.seen {
            return;
        }
        w.seen = n;
        let chosen = w.view.entries.get(w.view.selected).map(|e| (e.text.clone(), e.image.clone()));
        w.view.entries = crate::history::entries();
        w.view.selected = chosen.and_then(|(t, i)| w.view.entries.iter().position(|e| e.text == t && e.image == i)).unwrap_or(0);
        follow(&mut w.view);
        w.render();
        super::log(&format!("history window: {} entries now", w.view.entries.len()));
    });
}

/// Closes the window; `back` hands the keyboard back to the app that had it, so that Cmd+V
/// pastes there at once.
fn close(back: bool) {
    super::stop_timer(super::Timer::History);
    if let Some(w) = WIN.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        w.surface.close();
        if back {
            if let Some(app) = &w.before {
                let _: bool = unsafe { msg_send![&**app, activateWithOptions: 0usize] };
            }
        }
    }
}

/// What a click or a key asks for; done after the window's state is let go.
enum Act {
    None,
    Close,
    Copy(String),
    /// A picture entry: copied back as a picture.
    CopyImage(crate::history::Entry),
}

fn click(w: &mut Win, item: Item) -> Act {
    match item {
        Item::Close => Act::Close,
        // TODO (Mac): the window's pin and the entries' pins (ui/history.rs `PINS` is off here)
        Item::Pin | Item::RowPin(_) => Act::None,
        Item::Clear => {
            crate::history::clear();
            w.view.entries.clear();
            w.view.scroll = 0;
            w.view.selected = 0;
            w.render();
            Act::None
        }
        Item::Row(i) => w.view.entries.get(i).map(|e| if e.is_image() { Act::CopyImage(e.clone()) } else { Act::Copy(e.text.clone()) }).unwrap_or(Act::None),
    }
}

pub fn event(ev: Ev) {
    let act = WIN.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return Act::None };
        let Some(w) = g.as_mut() else { return Act::None };
        match ev {
            Ev::Draw(dirty) => {
                w.surface.blit(dirty);
                Act::None
            }
            // The header moves the window (the × excepted), as a title bar would.
            Ev::MouseDown(x, y) => {
                let (dx, dy) = (x as f32 / w.s - M, y as f32 / w.s - M);
                if dy >= 0.0 && dy < HEAD && dx < W - 60.0 {
                    let frame: objc2_foundation::NSRect = unsafe { objc2::msg_send![&*w.surface.win, frame] };
                    let origin = frame.origin;
                    w.drag = Some((capture::mouse(), origin));
                }
                Act::None
            }
            Ev::MouseMove(_, _) if w.drag.is_some() => {
                if let Some(((mx, my), o)) = w.drag {
                    let (nx, ny) = capture::mouse();
                    // (AppKit counts upwards, the pointer downwards)
                    let to = NSPoint::new(o.x + (nx - mx), o.y - (ny - my));
                    unsafe {
                        let _: () = objc2::msg_send![&*w.surface.win, setFrameOrigin: to];
                    }
                }
                Act::None
            }
            Ev::MouseUp(_, _) if w.drag.is_some() => {
                w.drag = None;
                let f: objc2_foundation::NSRect = unsafe { objc2::msg_send![&*w.surface.win, frame] };
                super::log(&format!("history window moved to {:.0}, {:.0}", f.origin.x, f.origin.y));
                Act::None
            }
            Ev::MouseMove(x, y) => {
                let h = w.item_at(x, y);
                if h != w.view.hover {
                    w.view.hover = h;
                    w.render();
                }
                Act::None
            }
            Ev::Exited => {
                if w.view.hover.take().is_some() {
                    w.render();
                }
                Act::None
            }
            Ev::MouseUp(x, y) => w.item_at(x, y).map(|i| click(w, i)).unwrap_or(Act::None),
            Ev::Wheel(dy, precise) => {
                w.wheel += if precise { dy / 20.0 } else { dy.signum() };
                while w.wheel.abs() >= 1.0 {
                    let by = if w.wheel > 0.0 { -1 } else { 1 };
                    w.wheel -= w.wheel.signum();
                    w.scroll(by);
                }
                Act::None
            }
            // Up and Down choose, Return copies, Esc closes.
            Ev::Key(k) => match k.code {
                125 | 126 if !w.view.entries.is_empty() => {
                    let n = w.view.entries.len();
                    w.view.selected = if k.code == 125 { (w.view.selected + 1).min(n - 1) } else { w.view.selected.saturating_sub(1) };
                    w.view.hover = None;
                    follow(&mut w.view);
                    w.render();
                    Act::None
                }
                36 | 76 => click(w, Item::Row(w.view.selected)),
                53 => Act::Close,
                _ => Act::None,
            },
            // (clicked somewhere else: the window goes, as a menu would)
            Ev::ResignKey => Act::Close,
            _ => Act::None,
        }
    });
    match act {
        Act::None => {}
        Act::Close => close(true),
        Act::Copy(text) => {
            // (the list stays open when the pasteboard would not take it)
            if !super::clip::copy_again(&text) {
                crate::notify("Skyshot", "That could not be copied. Try again.");
                return;
            }
            close(true);
            if crate::config::get().toasts {
                crate::notify("Copied to the clipboard", "");
            }
        }
        Act::CopyImage(e) => {
            close(true);
            if super::clip::copy_image_again(&e) {
                if crate::config::get().toasts {
                    crate::notify("Copied to the clipboard", "");
                }
            } else {
                crate::notify("Skyshot", "That screenshot could not be copied.");
            }
        }
    }
}

/// For the tests: `SKYSHOT_HISTORY_TEST=folder` opens the window, saves a picture of the
/// screen, goes one entry down (`SKYSHOT_HISTORY_PICK=n`: to entry n) and copies it.
/// `SKYSHOT_HISTORY_IMAGE=file.png` first adds that PNG as a copied screenshot; a picture copied
/// back is written as `pasted.png` from the (test) pasteboard.
pub fn test_drive(dir: std::path::PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    if let Some(png) = super::test_env("SKYSHOT_HISTORY_IMAGE").and_then(|p| std::fs::read(p).ok()) {
        if let Some(img) = crate::output::decode_png(&png) {
            crate::history::add_image(&img, &png, None);
            super::log(&format!("history test: added a {} x {} screenshot", img.w, img.h));
        }
    }
    open();
    super::later(1.0, move || {
        if let Some(s) = capture::screens().first() {
            if let Some((w, h, px)) = capture::capture_points(s.x, s.y, s.w, s.h) {
                let img = crate::output::Image { w: w as u32, h: h as u32, px };
                let _ = std::fs::write(dir.join("history.png"), crate::output::encode_png(&img).unwrap_or_default());
            }
        }
        // (`SKYSHOT_HISTORY_CLEAR=1`: Clear all is clicked, and the window stays)
        if super::test_env("SKYSHOT_HISTORY_CLEAR").is_some() {
            WIN.with(|c| {
                if let Some(w) = c.borrow_mut().as_mut() {
                    click(w, Item::Clear);
                }
            });
            super::log(&format!("history test: cleared; entries now {}", crate::history::entries().len()));
            return;
        }
        if super::test_env("SKYSHOT_HISTORY_STAY").is_some() {
            return;
        }
        let act = WIN.with(|c| {
            let mut g = c.borrow_mut();
            let w = g.as_mut()?;
            let pick = super::test_env("SKYSHOT_HISTORY_PICK").and_then(|n| n.parse().ok()).unwrap_or(1);
            w.view.selected = pick.min(w.view.entries.len().saturating_sub(1));
            Some(click(w, Item::Row(w.view.selected)))
        });
        if let Some(Act::Copy(t)) = &act {
            close(true);
            let ok = super::clip::copy_again(&t);
            super::log(&format!("history test: copied again {t:?}: {ok}"));
        }
        if let Some(Act::CopyImage(e)) = act {
            close(true);
            let ok = super::clip::copy_image_again(&e);
            let back = super::clip::test_png();
            let first = crate::history::entries().first().map(|f| f.image == e.image).unwrap_or(false);
            super::log(&format!("history test: picture copied again: {ok}; on the pasteboard: {} bytes; at the top: {first}", back.as_ref().map(|b| b.len()).unwrap_or(0)));
            if let Some(b) = back {
                let _ = std::fs::write(dir.join("pasted.png"), b);
            }
        }
    });
}
