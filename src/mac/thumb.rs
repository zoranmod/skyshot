//! The thumbnail of a capture on a Mac (how it is drawn: ui/thumb.rs): in the bottom right
//! corner of the screen the pointer is on, for a few seconds, in place of the text note. It
//! never takes the keyboard nor brings Skyshot forward, and never shows in a capture. A click
//! on the picture pins it; its buttons copy it again, save it, and close it. It stays while
//! the pointer is over it. The same card shows after a PDF (its buttons: the file in its
//! folder, Close) and after a recording (its first picture; Trim, the folder, Close; a click
//! on the picture trims it too).

use super::capture;
use super::surface::{Ev, Kind, Surface, LEVEL_FLOAT, NONACTIVATING};
use crate::output::{self, Image};
use crate::ui::note;
use crate::ui::thumb::{self, Item, Kind as Card, View, EDGE, H, M, W};
use std::path::{Path, PathBuf};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

struct Thumb {
    surface: Surface,
    img: Image,
    /// Pixels to the point of the screen the picture was taken on.
    k: f64,
    small: Pixmap,
    bd: Option<Pixmap>,
    view: View,
    s: f32,
    /// The card's top left corner on the screen (points), without the shadow's room.
    x: f64,
    y: f64,
    start: Instant,
    /// What the card is of, and the file it names (a PDF, a recording).
    card: Card,
    file: Option<PathBuf>,
}

thread_local! {
    static THUMB: RefCell<Option<Thumb>> = const { RefCell::new(None) };
    /// How many times a card was shown (for the tests).
    static SHOWN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Shows the card for a picture taken at `k` pixels to the point; `label` says what was done
/// with it ("Copied", "Saved"). A card already there gives way.
pub fn show(img: Image, k: f64, label: &str) {
    show_of(img, k, label, Card::Shot, None);
}

/// The card of a screenshot saved as a PDF at `path`.
pub fn show_pdf(img: Image, k: f64, path: &Path) {
    show_of(img, k, "Saved as PDF", Card::Pdf, Some(path.to_path_buf()));
}

/// The card of a recording at `path` ("Recording saved", "Trimmed recording saved"), with its
/// first picture. When that cannot be read: the note with the Trim button.
pub fn show_film(label: &str, path: &Path) {
    match super::trim::first_frame(path) {
        Some(img) => show_of(img, 1.0, label, Card::Film, Some(path.to_path_buf())),
        None => super::toast::show_trim(label, path),
    }
}

fn show_of(img: Image, k: f64, label: &str, card: Card, file: Option<PathBuf>) {
    close();
    super::toast::close();
    let (mx, my) = capture::mouse();
    let Some(screen) = capture::screen_at(mx, my) else { return };
    let s = screen.scale as f32;
    let Some(small) = thumb::small(&img, s) else { return };
    let (vx, vy, vw, vh) = screen.visible;
    let (x, y) = (vx + vw - W as f64 - EDGE as f64, vy + vh - H as f64 - EDGE as f64);
    let (pw, ph) = ((W * s).round() as i32, (H * s).round() as i32);
    let bd = capture::allowed()
        .then(|| capture::capture_points(x, y, W as f64, H as f64))
        .flatten()
        .and_then(|(bw, bh, px)| crate::glass::backdrop(&px, bw as usize, bh as usize, 0, 0, pw, ph));
    let m = M as f64;
    let Some(surface) = Surface::new_styled(Kind::Thumb, x - m, y - m, W as f64 + 2.0 * m, H as f64 + 2.0 * m, screen.scale, LEVEL_FLOAT, false, false, NONACTIVATING) else { return };
    surface.hide_from_capture();
    let mut t = Thumb { surface, img, k, small, bd, view: View { label: label.into(), hover: None }, s, x, y, start: Instant::now(), card, file };
    t.render();
    t.surface.set_alpha(0);
    t.surface.show(false);
    THUMB.with(|c| *c.borrow_mut() = Some(t));
    SHOWN.with(|n| n.set(n.get() + 1));
    super::start_timer(super::Timer::Thumb, 1.0 / 60.0);
}

pub fn is_open() -> bool {
    THUMB.with(|c| c.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn close() {
    if let Some(t) = THUMB.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        super::stop_timer(super::Timer::Thumb);
        t.surface.close();
    }
}

impl Thumb {
    fn render(&mut self) {
        let (lw, lh) = (self.surface.w, self.surface.h);
        thumb::draw_of(&mut self.surface.buf, lw, lh, self.s, &self.view, self.card, self.bd.as_ref(), &self.small);
        self.surface.invalidate(None);
    }

    fn pointer_over(&self) -> bool {
        let (mx, my) = capture::mouse();
        mx >= self.x && mx < self.x + W as f64 && my >= self.y && my < self.y + H as f64
    }

    fn item_at(&self, x: i32, y: i32) -> Option<Item> {
        thumb::item_at_of(self.card, x as f32 / self.s - M, y as f32 / self.s - M)
    }

    /// Shown fully again, for the whole time (after a click, or while the pointer is over it).
    fn hold(&mut self) {
        if self.start.elapsed().as_millis() > note::FADE_IN {
            self.start = Instant::now() - Duration::from_millis(note::FADE_IN as u64);
        }
    }
}

/// The timer of the fade.
pub fn tick() {
    let over = THUMB.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return false };
        let Some(t) = g.as_mut() else { return false };
        if t.pointer_over() {
            t.hold();
        }
        match note::alpha_at(t.start.elapsed().as_millis(), thumb::hold_ms(t.card)) {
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
    let act = THUMB.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return None };
        let t = g.as_mut()?;
        match ev {
            Ev::Draw(dirty) => {
                t.surface.blit(dirty);
                None
            }
            Ev::MouseMove(x, y) => {
                let h = t.item_at(x, y);
                if h != t.view.hover {
                    t.view.hover = h;
                    t.render();
                }
                None
            }
            Ev::Exited => {
                if t.view.hover.take().is_some() {
                    t.render();
                }
                None
            }
            Ev::MouseUp(x, y) => t.item_at(x, y),
            _ => None,
        }
    });
    if let Some(item) = act {
        perform(item);
    }
}

fn perform(item: Item) {
    let (card, file) = THUMB.with(|c| c.borrow().as_ref().map(|t| (t.card, t.file.clone()))).unwrap_or((Card::Shot, None));
    match item {
        Item::Close => close(),
        // (a recording's picture trims it, as its Trim button does)
        Item::Picture | Item::Trim if card == Card::Film => {
            close();
            if let Some(f) = file {
                super::trim::open(&f);
            }
        }
        Item::Trim => {}
        Item::Print => {
            // (the card goes; Skyshot's print window opens on the picture)
            let Some(img) = THUMB.with(|c| c.borrow().as_ref().map(|t| t.img.clone())) else { return };
            close();
            if !super::print::open(img) {
                crate::notify("Skyshot", "The print window could not be opened.");
            }
        }
        Item::Folder => {
            close();
            if let Some(f) = file {
                super::files::reveal(&f);
            }
        }
        Item::Picture => {
            // Pinned where the card is: its bottom right corner at the card's, on the screen.
            let Some((img, x, y, k)) = THUMB.with(|c| {
                let g = c.borrow();
                let t = g.as_ref()?;
                let (w, h) = (t.img.w as f64 / t.k, t.img.h as f64 / t.k);
                let (sx, sy) = (t.x + W as f64, t.y + H as f64);
                let screen = capture::screen_at(t.x + 1.0, t.y + 1.0)?;
                let (vx, vy, _, _) = screen.visible;
                Some((t.img.clone(), (sx - w).max(vx), (sy - h).max(vy), t.k))
            }) else {
                return;
            };
            close();
            if super::pin::count() >= crate::ui::pin::MAX {
                crate::notify("Skyshot", "Pin limit reached. Close a pinned picture and try again.");
            } else if !super::pin::open(img, x, y, k) {
                crate::notify("Skyshot", "The picture could not be pinned.");
            }
        }
        Item::Copy | Item::Save => {
            let Some((img, k)) = THUMB.with(|c| c.borrow().as_ref().map(|t| (t.img.clone(), t.k))) else { return };
            // (the PNG says the density the picture was taken at)
            let said = if item == Item::Copy {
                if super::overlay::copy_out(img, k) {
                    "Copied"
                } else {
                    "Could not copy"
                }
            } else {
                // (as any save: into the folder chosen in Settings, or where the save dialog
                // says when "Ask where to save each file" is on; cancelled there, nothing)
                let Some(path) = output::target(false, "Screenshot", "png", 0) else { return };
                let ok = output::encode_png_at(&img, (k * 100.0).round() as u32).map(|d| super::overlay::write_beside(&path, &d)).unwrap_or(false);
                if ok {
                    crate::config::count(crate::config::Counted::Shot);
                    "Saved"
                } else {
                    if std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(false) {
                        let _ = std::fs::remove_file(&path);
                    }
                    "Could not save"
                }
            };
            THUMB.with(|c| {
                if let Some(t) = c.borrow_mut().as_mut() {
                    t.view.label = said.into();
                    // (what was done shows, until the pointer moves)
                    t.view.hover = None;
                    t.hold();
                    t.render();
                }
            });
        }
    }
}

/// For the tests: what kind of card shows, and the file it names.
pub fn test_card() -> Option<(Card, Option<PathBuf>)> {
    THUMB.with(|c| c.borrow().as_ref().map(|t| (t.card, t.file.clone())))
}

/// For the tests: how many cards were shown, whether one is open, and what it says.
pub fn test_state() -> (u32, bool, String) {
    (SHOWN.with(|n| n.get()), is_open(), THUMB.with(|c| c.borrow().as_ref().map(|t| t.view.label.clone()).unwrap_or_default()))
}

/// For the tests: as if that part of the card was clicked.
pub fn test_click(item: Item) {
    perform(item);
}

/// For the tests: the card as drawn (with its shadow's room), as a PNG at `path`.
pub fn test_save(path: &std::path::Path) {
    THUMB.with(|c| {
        if let Some(t) = c.borrow().as_ref() {
            // (premultiplied BGRA into a plain picture over white, to be looked at)
            let mut px = t.surface.buf.clone();
            for p in px.chunks_exact_mut(4) {
                let a = p[3] as u32;
                for ch in &mut p[..3] {
                    *ch = (*ch as u32 + (255 - a)).min(255) as u8;
                }
                p[3] = 255;
            }
            let img = Image { w: t.surface.w as u32, h: t.surface.h as u32, px };
            let _ = std::fs::write(path, output::encode_png(&img).unwrap_or_default());
        }
    });
}

/// For the tests: where the card is on the screen (points, without the shadow's room).
pub fn test_rect() -> Option<(f64, f64, f64, f64)> {
    THUMB.with(|c| c.borrow().as_ref().map(|t| (t.x, t.y, W as f64, H as f64)))
}

/// For the tests: the picture the card shows.
pub fn test_image() -> Option<Image> {
    THUMB.with(|c| c.borrow().as_ref().map(|t| t.img.clone()))
}
