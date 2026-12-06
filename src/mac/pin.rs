//! The windows of pinned screenshots on a Mac (how one is drawn: ui/pin.rs). A pinned picture
//! stays above the other windows, where it was taken, and never takes the keyboard nor brings
//! Skyshot forward. Dragged, it moves; the wheel makes it larger or smaller about the pointer; a
//! double click or the middle button closes it; its buttons copy it, save it and close it.

use super::capture;
use super::surface::{Ev, Kind, Surface, LEVEL_FLOAT, NONACTIVATING};
use crate::config;
use crate::output::{self, Image};
use crate::ui::pin::{self, Item, View, M};
use std::cell::{Cell, RefCell};
use std::time::Instant;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use tiny_skia::Pixmap;

struct Pin {
    id: u32,
    surface: Surface,
    img: Image,
    pm: Pixmap,
    zoom: f32,
    /// The picture's top-left corner on the screen (points, from the top-left of the main one).
    x: f64,
    y: f64,
    /// Pixels to the point of the screen it is on.
    k: f64,
    /// A freeform area: what lies outside its shape is see-through, on the screen and when it
    /// is copied, saved or sent (`ui::pin::prepare_clear`).
    clear: bool,
    /// Pixels to the point of the screen it was taken on: what a copy or a file of it says
    /// (a later capture on another screen does not change it).
    density: f64,
    over: bool,
    hover: Option<Item>,
    /// The button the mouse went down on.
    press: Option<Item>,
    /// Being dragged: where the pointer holds the picture (points from its corner), and whether
    /// it has moved yet.
    drag: Option<((f64, f64), bool)>,
    /// When and where the last click was let go (a second one soon after closes the picture).
    last_up: Option<(Instant, i32, i32)>,
    /// The wheel's fine movement not yet a whole step.
    wheel: f64,
    /// Being made larger or smaller by a corner: which one, and where the picture stood and how
    /// large it was (points; pixels) when the button went down, and how far from that corner
    /// the pointer took hold of it (points).
    resize: Option<(pin::Corner, f64, f64, i32, i32, (f64, f64))>,
    /// Another computer of the group can show it: the button that pins it there shows.
    send: bool,
    /// The computers it was sent to be pinned on (as `sync::pin_targets` names them).
    sent: Vec<String>,
}

enum Act {
    None,
    Copy,
    Save,
    Close,
    /// Pinned on another computer of the group too.
    Send,
    /// Skyshot's print window opens on it; it stays pinned.
    Print,
}

/// Where the pointer is (points); a test puts it somewhere of its own instead.
fn pointer() -> (f64, f64) {
    TEST_POINTER.with(|t| t.get()).unwrap_or_else(capture::mouse)
}

thread_local! {
    static TEST_POINTER: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
    static PINS: RefCell<Vec<Pin>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

impl Pin {
    /// The picture's size on the screen, in pixels.
    fn size(&self) -> (i32, i32) {
        pin::size(self.img.w, self.img.h, self.zoom)
    }

    /// The room around the picture, in pixels.
    fn m(&self) -> i32 {
        (M * self.k as f32).round() as i32
    }

    /// Draws the picture and puts the window where it stands, at its size.
    fn show(&mut self) {
        let (pw, ph) = self.size();
        let m = self.m();
        let (lw, lh) = (pw + 2 * m, ph + 2 * m);
        let k = self.k;
        self.surface.resize(self.x - m as f64 / k, self.y - m as f64 / k, lw as f64 / k, lh as f64 / k);
        let v = View { pm: &self.pm, zoom: self.zoom, over: self.over, hover: self.hover, send: self.send };
        let (bw, bh) = (self.surface.w, self.surface.h);
        pin::draw_with(&mut self.surface.buf, bw, bh, k as f32, pw, ph, &v, self.clear);
        self.surface.invalidate(None);
    }

    /// Only puts the window where the picture stands, as it is drawn: while it is dragged the
    /// picture is not drawn again, so it keeps up with the mouse.
    fn place(&mut self) {
        let (pw, ph) = self.size();
        let m = self.m();
        let k = self.k;
        self.surface.resize(self.x - m as f64 / k, self.y - m as f64 / k, (pw + 2 * m) as f64 / k, (ph + 2 * m) as f64 / k);
    }

    /// The button at a point of the window (pixels of its buffer).
    fn item_at(&self, cx: i32, cy: i32) -> Option<Item> {
        let (pw, ph) = self.size();
        let (x, y) = ((cx - self.m()) as f32, (cy - self.m()) as f32);
        pin::items_with(pw, ph, self.k as f32, self.send).into_iter().find(|(_, [bx, by, bw, bh])| x >= *bx && x < bx + bw && y >= *by && y < by + bh).map(|(it, _)| it)
    }

    /// The corner under a point of the window, where no button is.
    fn corner_at(&self, cx: i32, cy: i32) -> Option<pin::Corner> {
        if self.item_at(cx, cy).is_some() {
            return None;
        }
        let (pw, ph) = self.size();
        pin::corner_at((cx - self.m()) as f32, (cy - self.m()) as f32, pw, ph, self.k as f32)
    }

    /// The pointer for what is under it: the diagonal arrows over a corner.
    fn set_cursor(&self, corner: Option<pin::Corner>) {
        unsafe {
            let cur: Retained<AnyObject> = match corner {
                // (from a corner of a frame, both ways)
                Some(pin::Corner::TopLeft | pin::Corner::BottomRight) => msg_send![class!(NSCursor), frameResizeCursorFromPosition: 3usize, inDirections: 3usize],
                Some(_) => msg_send![class!(NSCursor), frameResizeCursorFromPosition: 9usize, inDirections: 3usize],
                None => msg_send![class!(NSCursor), arrowCursor],
            };
            let _: () = msg_send![&*cur, set];
        }
    }

    /// Whether a point of the window is on the picture itself (not its shadow).
    fn on_picture(&self, cx: i32, cy: i32) -> bool {
        let (pw, ph) = self.size();
        let m = self.m();
        cx >= m && cx < m + pw && cy >= m && cy < m + ph
    }
}

/// How many pictures are pinned.
pub fn count() -> usize {
    PINS.with(|p| p.try_borrow().map(|p| p.len()).unwrap_or(0))
}

/// (main thread) Pins a picture (pixels of the screen it was taken on, `k` to the point) with
/// its top-left corner at (x, y) in points. False when it could not be (too many are pinned
/// already, or no window could be made).
pub fn open(img: Image, x: f64, y: f64, k: f64) -> bool {
    open_with(img, x, y, k, false)
}

/// The same; `clear` for a freeform area, whose outside stays see-through.
pub fn open_with(img: Image, x: f64, y: f64, k: f64, clear: bool) -> bool {
    if count() >= pin::MAX {
        return false;
    }
    let Some(pm) = (if clear { pin::prepare_clear(&img) } else { pin::prepare(&img) }) else { return false };
    let id = NEXT.with(|n| n.replace(n.get() + 1));
    let m = (M as f64 * k).round() / k;
    let (w, h) = (img.w as f64 / k, img.h as f64 / k);
    // (a panel that never takes the keyboard nor brings Skyshot forward)
    let Some(surface) = Surface::new_styled(Kind::Pinned(id), x - m, y - m, w + 2.0 * m, h + 2.0 * m, k, LEVEL_FLOAT, false, false, NONACTIVATING) else { return false };
    let mut p = Pin { id, surface, img, pm, zoom: 1.0, x, y, k, density: k, over: false, hover: None, press: None, drag: None, last_up: None, wheel: 0.0, resize: None, send: false, sent: Vec::new(), clear };
    p.show();
    p.surface.show(false);
    PINS.with(|pins| pins.borrow_mut().push(p));
    super::log(&format!("pin: a picture pinned at {x:.0}, {y:.0} ({} now)", count()));
    true
}

/// Sends the picture to be pinned on every computer it can be pinned on, and says how it went.
fn send_all(pin: u32, img: Image, k: f64, clear: bool, targets: Vec<(String, String)>) {
    let Some(png) = output::encode_cut_at(&img, "png", clear, (k * 100.0).round() as u32) else { return };
    let went: Vec<String> = targets.iter().filter(|(id, _)| crate::sync::send_pin(id, png.clone())).map(|(id, _)| id.clone()).collect();
    PINS.with(|p| {
        if let Ok(mut p) = p.try_borrow_mut() {
            if let Some(x) = p.iter_mut().find(|x| x.id == pin) {
                for id in &went {
                    if !x.sent.contains(id) {
                        x.sent.push(id.clone());
                    }
                }
            }
        }
    });
    match went.len() {
        0 => crate::notify("Skyshot", "The picture could not be sent. Are the other computers still connected?"),
        n if n == targets.len() => crate::notify(&format!("Pinned on {n} computers"), ""),
        n => crate::notify(&format!("Pinned on {n} of {} computers", targets.len()), "Not every computer could be reached."),
    }
}

/// Sends the picture to be pinned on that computer (with the density it was taken at), and
/// says how it went. (Sent there a second time it is not pinned twice: that computer keeps
/// the one it has, see `arrived`.)
fn send_to(pin: u32, img: Image, k: f64, clear: bool, (id, name): (String, String)) {
    let sent = output::encode_cut_at(&img, "png", clear, (k * 100.0).round() as u32).map(|png| crate::sync::send_pin(&id, png)).unwrap_or(false);
    if sent {
        // (remembered: the list shows a tick beside this computer from now on)
        PINS.with(|p| {
            if let Ok(mut p) = p.try_borrow_mut() {
                if let Some(x) = p.iter_mut().find(|x| x.id == pin) {
                    if !x.sent.contains(&id) {
                        x.sent.push(id.clone());
                    }
                }
            }
        });
        crate::notify(&format!("Pinned on {name}"), "");
    } else {
        crate::notify("Skyshot", "The picture could not be sent. Is that computer still connected?");
    }
}

/// The pictures other computers of the group asked this one to pin, on their way to the main
/// thread.
static ARRIVED: std::sync::Mutex<Vec<(Vec<u8>, String)>> = std::sync::Mutex::new(Vec::new());

/// (a connection's thread) A picture to pin came: it is handed to the main thread.
pub fn arrived_elsewhere(png: Vec<u8>, from: String) {
    let first = ARRIVED.lock().map(|mut a| {
        a.push((png, from));
        a.len() == 1
    });
    if first.unwrap_or(false) {
        super::pin_arrived(0);
    }
}

/// (main thread) The pictures that came to be pinned: each at its own size (a pixel of it to a
/// pixel of the screen) in the middle of the screen the pointer is on, with a note that says
/// where it is from. Never into the clipboard nor the history.
pub fn arrived(_ptr: usize) {
    let came: Vec<(Vec<u8>, String)> = ARRIVED.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
    for (png, from) in came {
        // (the switch may have been turned off while it was on its way)
        // (also when "Show pictures pinned from my other computers" was turned off meanwhile)
        if !config::get().share_pins || !crate::sync::active() {
            continue;
        }
        // (a freeform area keeps its see-through outside here too)
        let Some((img, clear)) = output::decode_png_clear(&png) else { continue };
        let (mx, my) = capture::mouse();
        let Some(screen) = capture::screen_at(mx, my) else { continue };
        let k = screen.scale;
        let (vx, vy, vw, vh) = screen.visible;
        let (w, h) = (img.w as f64 / k, img.h as f64 / k);
        let x = (vx + (vw - w) / 2.0).max(vx + 20.0);
        let y = (vy + (vh - h) / 2.0).max(vy + 20.0);
        let name = if from.is_empty() { "another computer".to_string() } else { from };
        // (the very picture is pinned here already: it is not pinned a second time)
        let here = PINS.with(|p| p.try_borrow().map(|p| p.iter().any(|x| x.img.w == img.w && x.img.h == img.h && x.img.px == img.px)).unwrap_or(false));
        if here {
            super::log(&format!("pin: the picture from {name} is pinned here already"));
            crate::notify(&format!("Already pinned here, from {name}"), "");
            continue;
        }
        super::log(&format!("pin: a picture of {} x {} px came from {name} to be pinned", img.w, img.h));
        if open_with(img, x, y, k, clear) {
            crate::notify(&format!("Pinned from {name}"), "");
        } else {
            crate::notify("Skyshot", &format!("A picture came from {name} to be pinned, but too many are pinned here already."));
        }
    }
}

fn close(id: u32) {
    let gone = PINS.with(|p| {
        let mut p = p.try_borrow_mut().ok()?;
        let i = p.iter().position(|x| x.id == id)?;
        Some(p.remove(i))
    });
    if let Some(p) = gone {
        p.surface.close();
    }
}

fn perform(id: u32, act: Act) {
    // (with the density it was taken at: the PNG says it, whatever the last capture was)
    let copy = || {
        PINS.with(|p| {
            let p = p.try_borrow().ok()?;
            let x = p.iter().find(|x| x.id == id)?;
            Some((Image { w: x.img.w, h: x.img.h, px: x.img.px.clone() }, x.density))
        })
    };
    let clear = PINS.with(|p| p.try_borrow().ok().and_then(|p| p.iter().find(|x| x.id == id).map(|x| x.clear))).unwrap_or(false);
    match act {
        Act::None => {}
        Act::Close => close(id),
        Act::Print => {
            let Some((img, _)) = copy() else { return };
            // (a freeform area on white)
            let img = if clear { output::on_white(&img) } else { img };
            if !super::print::open(img) {
                crate::notify("Skyshot", "The print window could not be opened.");
            }
        }
        Act::Send => {
            let Some((img, k)) = copy() else { return };
            let targets = crate::sync::pin_targets();
            let sent = PINS.with(|p| p.try_borrow().ok().and_then(|p| p.iter().find(|x| x.id == id).map(|x| x.sent.clone()))).unwrap_or_default();
            match targets.len() {
                0 => crate::notify("No computer to pin on", "Another computer of your group has to be connected, with a Skyshot that knows this."),
                1 => send_to(id, img, k, clear, targets[0].clone()),
                _ => {
                    // (more than one: a short list at the pointer, to pick the computer from;
                    // a tick stands beside each one the picture went to already; "All
                    // computers" first: one click pins it on every one)
                    let names: Vec<String> = std::iter::once("All computers".to_string()).chain(targets.iter().map(|t| t.1.clone())).collect();
                    let all = targets.iter().all(|t| sent.contains(&t.0));
                    let marks: Vec<bool> = std::iter::once(all).chain(targets.iter().map(|t| sent.contains(&t.0))).collect();
                    super::pick::open("Pin on", &names, &marks, move |i| {
                        if i == 0 {
                            send_all(id, img, k, clear, targets);
                        } else if let Some(t) = targets.get(i - 1) {
                            send_to(id, img, k, clear, t.clone());
                        }
                    });
                }
            }
        }
        Act::Copy => {
            let Some((img, k)) = copy() else { return };
            let copied = if clear { super::overlay::copy_clear(&img, k) } else { super::overlay::copy_out(img, k) };
            if copied {
                if config::get().toasts {
                    crate::notify("Copied to the clipboard", "");
                }
            } else {
                crate::notify("Skyshot", "The picture could not be copied. It is still pinned: try again.");
            }
        }
        Act::Save => {
            let Some((img, k)) = copy() else { return };
            let Some(path) = output::target(false, "Screenshot", "png", 0) else { return };
            let ok = output::encode_cut_at(&img, "png", clear, (k * 100.0).round() as u32).map(|d| super::overlay::write_beside(&path, &d)).unwrap_or(false);
            if !ok {
                if std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(false) {
                    let _ = std::fs::remove_file(&path);
                }
                crate::notify("Skyshot", "The picture could not be saved. It is still pinned: try again, or copy it.");
                return;
            }
            config::count(config::Counted::Shot);
            if config::get().toasts {
                crate::notify("Screenshot saved", &path.to_string_lossy());
            }
        }
    }
}

pub fn event(id: u32, ev: Ev) {
    let act = PINS.with(|pins| {
        let Ok(mut pins) = pins.try_borrow_mut() else { return Act::None };
        let Some(p) = pins.iter_mut().find(|p| p.id == id) else { return Act::None };
        match ev {
            Ev::Draw(dirty) => {
                p.surface.blit(dirty);
                Act::None
            }
            Ev::MouseMove(cx, cy) => {
                // Resizing: the box from the corner across to the pointer, the shape kept, that
                // corner staying where it is.
                if let Some((corner, x0, y0, pw0, ph0, hold)) = p.resize {
                    let k = p.k;
                    let (ax, ay) = match corner {
                        pin::Corner::BottomRight => (x0, y0),
                        pin::Corner::BottomLeft => (x0 + pw0 as f64 / k, y0),
                        pin::Corner::TopRight => (x0, y0 + ph0 as f64 / k),
                        pin::Corner::TopLeft => (x0 + pw0 as f64 / k, y0 + ph0 as f64 / k),
                    };
                    // (the corner follows the pointer from where it was taken hold of: taken a
                    // little inside, the picture does not jump smaller at the first move)
                    let (mx, my) = pointer();
                    let (mx, my) = (mx - hold.0, my - hold.1);
                    let zoom = pin::zoom_for(((mx - ax).abs() * k) as f32, ((my - ay).abs() * k) as f32, p.img.w, p.img.h);
                    if zoom != p.zoom {
                        p.zoom = zoom;
                        let (nw, nh) = p.size();
                        let (nx, ny) = pin::anchored(corner, (x0 * k).round() as i32, (y0 * k).round() as i32, pw0, ph0, nw, nh);
                        (p.x, p.y) = (nx as f64 / k, ny as f64 / k);
                        p.show();
                    }
                    return Act::None;
                }
                if let Some(((dx, dy), _)) = p.drag {
                    let (mx, my) = pointer();
                    (p.x, p.y) = (mx - dx, my - dy);
                    p.drag = Some(((dx, dy), true));
                    p.place();
                    return Act::None;
                }
                let over = p.on_picture(cx, cy);
                // (the pointer came onto the picture: whether another computer can show it)
                if over && !p.over {
                    p.send = !crate::sync::pin_targets().is_empty();
                }
                let hover = if over { p.item_at(cx, cy) } else { None };
                p.set_cursor(if over { p.corner_at(cx, cy) } else { None });
                if over != p.over || hover != p.hover {
                    p.over = over;
                    p.hover = hover;
                    p.show();
                }
                Act::None
            }
            Ev::Exited => {
                if p.drag.is_none() && (p.over || p.hover.is_some()) {
                    p.over = false;
                    p.hover = None;
                    p.press = None;
                    p.show();
                }
                Act::None
            }
            Ev::MouseDown(cx, cy) => {
                if !p.on_picture(cx, cy) {
                    return Act::None;
                }
                p.press = p.item_at(cx, cy);
                if let (None, Some(corner)) = (p.press, p.corner_at(cx, cy)) {
                    let (pw, ph) = p.size();
                    let (w, h) = (pw as f64 / p.k, ph as f64 / p.k);
                    let (gx, gy) = match corner {
                        pin::Corner::BottomRight => (p.x + w, p.y + h),
                        pin::Corner::BottomLeft => (p.x, p.y + h),
                        pin::Corner::TopRight => (p.x + w, p.y),
                        pin::Corner::TopLeft => (p.x, p.y),
                    };
                    let (mx, my) = pointer();
                    p.resize = Some((corner, p.x, p.y, pw, ph, (mx - gx, my - gy)));
                    return Act::None;
                }
                if p.press.is_none() {
                    let (mx, my) = pointer();
                    p.drag = Some(((mx - p.x, my - p.y), false));
                }
                Act::None
            }
            Ev::MouseUp(cx, cy) => {
                // (the end of a resize: never the first click of a double click that closes)
                if p.resize.take().is_some() {
                    p.last_up = None;
                    return Act::None;
                }
                if let Some((_, moved)) = p.drag.take() {
                    if moved {
                        // (it may have been dropped on a screen with another scaling)
                        let (pw, ph) = p.size();
                        if let Some(sc) = capture::screen_at(p.x + pw as f64 / p.k / 2.0, p.y + ph as f64 / p.k / 2.0) {
                            if (sc.scale - p.k).abs() > 0.01 {
                                p.zoom *= (sc.scale / p.k) as f32;
                                p.k = sc.scale;
                                p.surface.set_scale(sc.scale);
                            }
                        }
                        p.show();
                        p.last_up = None;
                        return Act::None;
                    }
                    // A second click soon after the first one, about where it was: closed.
                    let twice = p.last_up.map(|(t, x, y)| t.elapsed().as_millis() < 450 && (x - cx).abs() < 8 && (y - cy).abs() < 8).unwrap_or(false);
                    p.last_up = Some((Instant::now(), cx, cy));
                    return if twice { Act::Close } else { Act::None };
                }
                match p.press.take().filter(|it| p.item_at(cx, cy) == Some(*it)) {
                    Some(Item::Copy) => Act::Copy,
                    Some(Item::Save) => Act::Save,
                    Some(Item::Close) => Act::Close,
                    Some(Item::Send) => Act::Send,
                    Some(Item::Print) => Act::Print,
                    None => Act::None,
                }
            }
            Ev::MiddleUp(..) => Act::Close,
            Ev::Wheel(dy, precise) => {
                // Larger or smaller, about the point under the pointer.
                p.wheel += if precise { dy / 10.0 } else { dy.signum() };
                while p.wheel.abs() >= 1.0 {
                    let up = p.wheel > 0.0;
                    p.wheel -= p.wheel.signum();
                    let (pw, ph) = p.size();
                    let zoom = pin::zoomed(p.zoom, up, p.img.w, p.img.h);
                    if zoom == p.zoom {
                        continue;
                    }
                    let (mx, my) = pointer();
                    let (fx, fy) = ((mx - p.x) * p.k / pw as f64, (my - p.y) * p.k / ph as f64);
                    p.zoom = zoom;
                    let (nw, nh) = p.size();
                    p.x = mx - fx * nw as f64 / p.k;
                    p.y = my - fy * nh as f64 / p.k;
                    p.show();
                }
                Act::None
            }
            _ => Act::None,
        }
    });
    perform(id, act);
}

/// For the tests (`SKYSHOT_PIN_SEND_TEST=file.png`): that picture pinned, the pointer as if on
/// it (whether the button to pin it elsewhere shows), and its button pressed.
pub fn test_send() {
    let Some(img) = super::test_env("SKYSHOT_PIN_SEND_TEST").and_then(|p| std::fs::read(p).ok()).and_then(|d| output::decode_png(&d)) else { return };
    let k = capture::screen_at(200.0, 200.0).map(|s| s.scale).unwrap_or(2.0);
    open(img, 200.0, 200.0, k);
    let Some(id) = PINS.with(|p| p.borrow().last().map(|p| p.id)) else { return };
    let shows = PINS.with(|p| {
        let mut p = p.borrow_mut();
        let p = p.iter_mut().find(|p| p.id == id)?;
        p.send = !crate::sync::pin_targets().is_empty();
        p.over = true;
        p.show();
        let (pw, ph) = p.size();
        Some((p.send, pin::items_with(pw, ph, p.k as f32, p.send).iter().any(|(it, _)| *it == Item::Send)))
    });
    super::log(&format!("pin send test: computers to pin on {:?}; the button shows {shows:?}", crate::sync::pin_targets().iter().map(|t| t.1.clone()).collect::<Vec<_>>()));
    perform(id, Act::Send);
}

/// For the tests: `SKYSHOT_PIN_TEST=file.png` pins that picture at (200, 200) points, makes it
/// larger by three turns of the wheel, and writes how it stands into the log.
pub fn test_drive() {
    let Some(img) = super::test_env("SKYSHOT_PIN_TEST").and_then(|p| std::fs::read(p).ok()).and_then(|d| output::decode_png(&d)) else { return };
    let k = capture::screen_at(200.0, 200.0).map(|s| s.scale).unwrap_or(2.0);
    let ok = open(img, 200.0, 200.0, k);
    let key = PINS.with(|p| p.borrow().last().map(|p| unsafe { objc2::msg_send![&*p.surface.win, isKeyWindow] }).unwrap_or(false));
    super::log(&format!("pin test: pinned {ok}; it has the keyboard: {key}"));
    super::later(1.5, || {
        let id = PINS.with(|p| p.borrow().last().map(|p| p.id));
        if let Some(id) = id {
            for _ in 0..3 {
                event(id, Ev::Wheel(1.0, false));
            }
            PINS.with(|p| {
                if let Some(p) = p.borrow_mut().iter_mut().find(|p| p.id == id) {
                    super::log(&format!("pin test: zoom {:.2}, window {} x {} px", p.zoom, p.surface.w, p.surface.h));
                    // (what a step of dragging costs: drawn again before, only moved now)
                    let t0 = Instant::now();
                    p.show();
                    let drawn = t0.elapsed().as_secs_f64() * 1000.0;
                    let (x0, y0) = (p.x, p.y);
                    let t0 = Instant::now();
                    for i in 0..10 {
                        p.x = x0 + i as f64 * 3.0;
                        p.y = y0 + i as f64 * 2.0;
                        p.place();
                    }
                    let moved = t0.elapsed().as_secs_f64() * 1000.0 / 10.0;
                    let f: objc2_foundation::NSRect = unsafe { objc2::msg_send![&*p.surface.win, frame] };
                    super::log(&format!("pin test: a step of dragging: drawing again {drawn:.1} ms, only moving {moved:.2} ms; window now at x {:.0} (moved {:.0} points)", f.origin.x, p.x - x0));
                }
            });
        }
    });
    // (its bottom right corner taken and pulled 120 points right and down, then its top left
    // corner pulled back in: the corner across stays where it is, the shape stays)
    super::later(3.0, || {
        let Some(id) = PINS.with(|p| p.borrow().last().map(|p| p.id)) else { return };
        let at = |id: u32| PINS.with(|p| p.borrow().iter().find(|p| p.id == id).map(|p| (p.x, p.y, p.size(), p.m(), p.k)));
        let Some((x, y, (pw, ph), m, k)) = at(id) else { return };
        // (the pointer is where the press is, 3 pixels inside the corner, and is then moved by
        // that much: the corner follows it from where it was taken hold of)
        TEST_POINTER.with(|t| t.set(Some((x + (pw - 3) as f64 / k, y + (ph - 3) as f64 / k))));
        event(id, Ev::MouseDown(m + pw - 3, m + ph - 3));
        TEST_POINTER.with(|t| t.set(Some((x + (pw - 3) as f64 / k + 120.0, y + (ph - 3) as f64 / k + 120.0))));
        event(id, Ev::MouseMove(0, 0));
        event(id, Ev::MouseUp(0, 0));
        let Some((x1, y1, (pw1, ph1), m1, _)) = at(id) else { return };
        super::log(&format!("pin test: bottom right pulled: {pw} x {ph} -> {pw1} x {ph1} px; top left stayed {}; shape kept {}; the corner under the pointer {}", (x1 - x).abs() < 0.6 && (y1 - y).abs() < 0.6, ((pw1 as f64 / ph1 as f64) - (pw as f64 / ph as f64)).abs() < 0.02, ((x1 + (pw1 - 3) as f64 / k) - (x + (pw - 3) as f64 / k + 120.0)).abs() < 2.0 || ((y1 + (ph1 - 3) as f64 / k) - (y + (ph - 3) as f64 / k + 120.0)).abs() < 2.0));
        let (right, bottom) = (x1 + pw1 as f64 / k, y1 + ph1 as f64 / k);
        TEST_POINTER.with(|t| t.set(Some((x1 + 2.0 / k, y1 + 2.0 / k))));
        event(id, Ev::MouseDown(m1 + 2, m1 + 2));
        TEST_POINTER.with(|t| t.set(Some((x1 + 2.0 / k + 150.0, y1 + 2.0 / k + 150.0))));
        event(id, Ev::MouseMove(0, 0));
        event(id, Ev::MouseUp(0, 0));
        TEST_POINTER.with(|t| t.set(None));
        if let Some((x2, y2, (pw2, ph2), _, _)) = at(id) {
            super::log(&format!("pin test: top left pulled in: {pw1} x {ph1} -> {pw2} x {ph2} px; bottom right stayed {}; still pinned {}", ((x2 + pw2 as f64 / k) - right).abs() < 0.6 && ((y2 + ph2 as f64 / k) - bottom).abs() < 0.6, count()));
        }
    });
    super::later(4.0, || {
        let id = PINS.with(|p| p.borrow().last().map(|p| p.id));
        if let Some(id) = id {
            event(id, Ev::MiddleUp(0, 0));
        }
        super::log(&format!("pin test: after the middle button, pinned {}", count()));
    });
}

/// For the tests: the last picture pinned: whether it is a freeform one, where it stands
/// (points), and its size (pixels); `save` gets the window as drawn, over white.
pub fn test_last(save: Option<&std::path::Path>) -> Option<(bool, f64, f64, u32, u32)> {
    PINS.with(|p| {
        let p = p.borrow();
        let x = p.last()?;
        if let Some(path) = save {
            let mut px = x.surface.buf.clone();
            for q in px.chunks_exact_mut(4) {
                let a = q[3] as u32;
                for ch in &mut q[..3] {
                    *ch = (*ch as u32 + (255 - a)).min(255) as u8;
                }
                q[3] = 255;
            }
            let img = Image { w: x.surface.w as u32, h: x.surface.h as u32, px };
            let _ = std::fs::write(path, output::encode_png(&img).unwrap_or_default());
        }
        Some((x.clear, x.x, x.y, x.img.w, x.img.h))
    })
}

/// For the tests: the last pinned picture copied (`true`) or saved, as its buttons do.
pub fn test_copy_save(copy: bool) {
    if let Some(id) = PINS.with(|p| p.borrow().last().map(|x| x.id)) {
        perform(id, if copy { Act::Copy } else { Act::Save });
    }
}
