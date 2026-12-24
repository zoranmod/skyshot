//! The window of the capture's thumbnail (how it is drawn: ui/thumb.rs). One at a time, in
//! the bottom right corner of the screen the mouse is on; it fades in, stays a few seconds
//! (for as long as the pointer is over it) and fades out. Swiped to the right with the mouse,
//! it slides off the screen and is gone. It never takes the keyboard and is never in a
//! screenshot or a recording: Windows keeps it out of captures, and where Windows refuses that,
//! it steps aside (hidden) while the screen is taken, and its picture does not fly.
//!
//! When the place the picture was taken from is known (`fly_from`), the card does not just
//! fade in: the picture flies from there into its place on the card, in a window of its own
//! (`Fly`) that is only ever as large as the picture is at that moment, and the card grows in
//! around it (ui/thumb.rs, "The way in").

use crate::glass::{self, Layer};
use crate::output::{self, Image};
use crate::ui::note;
use crate::ui::anim;
use crate::ui::thumb::{self, Gesture, Item, Kind, View, EDGE, H, M, W};
use crate::{capture, config, wide};
use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::Instant;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Thumb {
    hwnd: HWND,
    layer: Layer,
    bd: Option<Pixmap>,
    s: f32,
    pos: (i32, i32),
    /// The work area of the screen it is on (a pinned picture is placed within it).
    area: RECT,
    /// The picture as it was taken, for pinning, copying and saving. (Shared with whatever
    /// else still holds it, the clipboard history packing it: one picture in memory, not two.)
    img: Arc<Image>,
    /// A freeform area: its outside is see-through, on the card and wherever it goes from it.
    clear: bool,
    /// The picture as the card shows it.
    small: Pixmap,
    view: View,
    start: Instant,
    tracking: bool,
    /// The pointer is on the card (anywhere on it, also between its parts): it stays.
    inside: bool,
    /// What the card is of, and the file it tells of (a PDF, a recording).
    kind: Kind,
    file: Option<std::path::PathBuf>,
    /// The button went down here (on the screen), and whether on the picture: a move far
    /// enough from it is a swipe or a drag (`thumb::gesture`).
    press: Option<((i32, i32), bool)>,
    /// Its picture is being dragged out (`drag_out`): it stays, whatever its time says.
    dragging: bool,
    /// The card is being swiped to the right.
    swipe: Option<Swipe>,
    /// Let go after a swipe: when, from how far to the right (pixels), and whether it goes.
    settle: Option<(Instant, f32, bool)>,
    /// How far to the right of its place the window is now, in pixels.
    shown: i32,
    /// The way in with a flight: when it began, and the flying picture until the card has
    /// grown in around it.
    enter: Option<Instant>,
    fly: Option<Fly>,
    /// How much of the card has grown in (0 to 1; 1 once it is there).
    grown: f32,
    /// Windows keeps it out of captures (`kept_out`); else it steps aside while the screen is
    /// taken (`step_aside`).
    excluded: bool,
    /// Hidden for a moment: while the screen is taken, or while Mark up opens on its picture.
    hidden: bool,
    /// The sign of what was just done (ui/signal.rs): a pulse on that button, or with None on
    /// the whole card, and since when.
    pulse: Option<(Option<Item>, Instant)>,
    /// A picture that came from another computer: "From <its name>" on it (`show_from`)...
    from: Option<String>,
    /// ...and it slides in from the screen's right edge: since when, and from how far to the
    /// right of its place (pixels).
    slide: Option<(Instant, f32)>,
    /// How lit its buttons are, eased (a hover in and out, a button held down: ui/pin.rs
    /// `Lit`), and whether that was still on its way at the last drawing.
    lit: crate::ui::pin::Lit<Item>,
    easing: bool,
    /// How solid it was shown last (0 to 255): where a close by its × fades from.
    alpha: u8,
}

/// The picture on its way to the card: a window of its own, as large as the picture is at
/// this moment with room for its shadow, moved and drawn anew each frame. It takes no clicks,
/// never the keyboard, and is in no screenshot or recording.
struct Fly {
    hwnd: HWND,
    layer: Layer,
    sprite: thumb::Sprite,
    path: thumb::Flight,
    /// The room for the shadow, in pixels.
    m: i32,
    /// Asks for a frame each time the screen shows one.
    _pacer: Pacer,
}

impl Drop for Fly {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

impl Fly {
    /// Draws and places the picture as it is `e` milliseconds into the flight; once it has
    /// landed it is `small`, pixel for pixel what the card shows under it.
    fn frame(&mut self, e: f32, s: f32, small: &Pixmap) {
        let r = self.path.at(e);
        let landed = e >= thumb::FLY_MS as f32;
        let (w, h) = if landed { (small.width() as i32, small.height() as i32) } else { ((r[2].round() as i32).clamp(1, self.layer.w - 2 * self.m), (r[3].round() as i32).clamp(1, self.layer.h - 2 * self.m)) };
        let (x, y) = (r[0].round() as i32, r[1].round() as i32);
        let (m, bw) = (self.m, self.layer.w);
        let win = (w + 2 * m, h + 2 * m);
        let shadow = thumb::fly_shadow(e);
        if landed {
            thumb::paint(self.layer.bytes(), bw, win, [m, m, w, h], small, if self.sprite.shaped { 0.0 } else { shadow }, s);
        } else {
            self.sprite.draw(self.layer.bytes(), bw, win, [m, m, w, h], shadow, s);
        }
        self.layer.present_part(self.hwnd, x - m, y - m, win.0, win.1, (thumb::fly_alpha(e) * 255.0) as u8);
    }
}

const WM_FRAME: u32 = WM_APP + 3;

/// Posts `WM_FRAME` to the card each time the screen has shown a frame, for as long as it
/// lives (as the overlay's does: a timer is too coarse for a flight).
struct Pacer {
    stop: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
}

impl Pacer {
    fn start(hwnd: HWND) -> Pacer {
        let (stop, pending) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (s, p, h) = (stop.clone(), pending.clone(), hwnd as isize);
        std::thread::spawn(move || {
            let born = Instant::now();
            // (it ends with the flight; and by itself, should the card be gone without a word)
            while !s.load(Ordering::Acquire) && born.elapsed().as_secs() < 5 {
                let t = Instant::now();
                let ok = unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() } >= 0;
                if !ok || t.elapsed() < std::time::Duration::from_millis(2) {
                    std::thread::sleep(std::time::Duration::from_micros(4166));
                }
                if !s.load(Ordering::Acquire) {
                    crate::ui::anim::ask_once(&p, || unsafe { PostMessageW(h as HWND, WM_FRAME, 0, 0) != 0 });
                }
            }
        });
        Pacer { stop, pending }
    }
}

impl Drop for Pacer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

struct Swipe {
    /// Where on the screen the button went down (x).
    from: i32,
    /// How far to the right the card is, in pixels.
    dx: f32,
    /// The last move, and how fast the card went then (pixels a millisecond).
    at: Instant,
    speed: f32,
}

const WM_MOUSELEAVE: u32 = 0x02A3;

thread_local! {
    static THUMB: RefCell<Option<Thumb>> = const { RefCell::new(None) };
    /// Where on the screen the picture of the next card was taken, and when that was said.
    static FROM: Cell<Option<(Instant, [i32; 4])>> = const { Cell::new(None) };
    /// The area of the recording that is running or was just made.
    static FILM: Cell<Option<[i32; 4]>> = const { Cell::new(None) };
    /// The frames of the way in so far (the flying picture and the card growing in): how
    /// many, and how long they took to draw and show in all and at most, in milliseconds (for
    /// the tests).
    static FRAMES: Cell<(u32, f32, f32)> = const { Cell::new((0, 0.0, 0.0)) };
    /// A test: the card is shown at this scale, without looking at the screen behind it.
    static BLIND: Cell<Option<f32>> = const { Cell::new(None) };
}

/// Says where on the screen (x, y, w, h in pixels) the picture of the card that is shown next
/// was taken: it flies in from there. Said just before the card is shown; a card shown
/// without it, or later than a moment after, fades in where it stands.
pub fn fly_from(x: i32, y: i32, w: i32, h: i32) {
    FROM.with(|f| f.set(Some((Instant::now(), [x, y, w, h]))));
}

/// The area a recording that starts now is made of (left, top, right, bottom)...
pub fn film_area(l: i32, t: i32, r: i32, b: i32) {
    FILM.with(|f| f.set(Some([l, t, r - l, b - t])));
}

/// ...from which the card of that recording, shown next, flies in.
pub fn fly_from_film() {
    if let Some([x, y, w, h]) = FILM.with(|f| f.take()) {
        fly_from(x, y, w, h);
    }
}

impl Thumb {
    fn render(&mut self) {
        let (lw, lh) = (self.layer.w, self.layer.h);
        self.easing = self.lit.step(true, self.view.hover);
        thumb::draw_lit(self.layer.bytes(), lw, lh, self.s, &self.view, self.kind, self.bd.as_ref(), &self.small, &self.lit);
        if let Some(words) = &self.from {
            thumb::draw_from(self.layer.bytes(), lw, lh, self.s, words);
        }
        if let Some((on, at)) = self.pulse {
            thumb::draw_signal(self.layer.bytes(), lw, lh, self.s, self.kind, on, anim::since(at).as_secs_f32());
        }
        // (on its way in, only what has grown in around the picture so far)
        if self.grown < 1.0 {
            let (x, y) = thumb::slot(self.small.width(), self.small.height(), self.s);
            let feather = 12.0 * self.s;
            let r = thumb::reveal(self.grown, lw, lh, [x as f32, y as f32, self.small.width() as f32, self.small.height() as f32], feather);
            thumb::mask(self.layer.bytes(), lw, lh, r, feather);
        }
    }

    /// A frame of the way in; false once the card is there.
    fn arrive(&mut self) -> bool {
        let Some(t0) = self.enter else { return false };
        let began = Instant::now();
        let e = anim::since(t0).as_secs_f32() * 1000.0;
        if e >= thumb::ENTER_MS as f32 {
            // (there: the flying picture goes, the card under it shows the same pixels)
            self.enter = None;
            self.grown = 1.0;
            self.render();
            self.layer.present(self.hwnd, self.pos.0, self.pos.1, 255);
            self.alpha = 255;
            self.fly = None;
            self.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
            return false;
        }
        if let Some(f) = self.fly.as_mut() {
            f.frame(e, self.s, &self.small);
        }
        let k = thumb::grown(e);
        if k > 0.0 {
            self.grown = k;
            self.render();
            self.alpha = ((k * 2.0).min(1.0) * 255.0) as u8;
            self.layer.present(self.hwnd, self.pos.0, self.pos.1, self.alpha);
        }
        let ms = began.elapsed().as_secs_f32() * 1000.0;
        FRAMES.with(|f| {
            let (n, sum, max) = f.get();
            f.set((n + 1, sum + ms, max.max(ms)));
        });
        true
    }

    fn item_at(&self, mx: i32, my: i32) -> Option<Item> {
        thumb::item_at_of(self.kind, mx as f32 / self.s - M, my as f32 / self.s - M)
    }

    /// The pointer at (mx, my) in the window, on the screen.
    fn on_screen(&self, mx: i32, my: i32) -> (i32, i32) {
        (mx + self.pos.0 + self.shown, my + self.pos.1)
    }

    /// Shows the card where it is now and as see-through as it is now; false once it is over
    /// (faded out, or swiped off the screen).
    fn place(&mut self) -> bool {
        if self.enter.is_some() {
            self.arrive();
            return true;
        }
        // (under the pointer, while it is swiped, or while its picture is dragged out, it
        // stays: its time starts again later)
        if (self.inside || self.dragging || self.swipe.is_some() || self.settle.is_some()) && self.start.elapsed().as_millis() > note::FADE_IN {
            self.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
        }
        let mut off = self.swipe.as_ref().map(|w| w.dx).unwrap_or(0.0);
        if let Some((at, from, gone)) = self.settle {
            match thumb::settle_at(from / self.s, gone, at.elapsed().as_millis()) {
                Some(d) => off = d * self.s,
                None if gone => return false,
                None => {
                    self.settle = None;
                    off = 0.0;
                }
            }
        }
        // (a card from another computer slides in from the screen's edge, and pulses once in)
        let mut slid = 1.0;
        if let Some((at, dist)) = self.slide {
            let ms = anim::since(at).as_secs_f32() * 1000.0;
            match thumb::slide_at(ms, dist, anim::reduced()) {
                Some(d) => {
                    off += d;
                    slid = thumb::slide_alpha(ms);
                }
                None => {
                    self.slide = None;
                    // (not while a capture or a recording began meanwhile: it would be in it)
                    self.pulse = super::signal::may_show().then(|| (None, anim::now()));
                }
            }
        }
        // (the frames of the pulse; once over, drawn without it)
        if let Some((_, at)) = self.pulse {
            if anim::since(at).as_secs_f32() >= crate::ui::signal::PULSE_S || anim::reduced() {
                self.pulse = None;
            }
            self.render();
        } else if self.easing {
            // (a button's hover or press still easing)
            self.render();
        }
        let Some(a) = note::alpha_at(self.start.elapsed().as_millis(), thumb::hold_ms(self.kind)) else { return false };
        let a = (a as f32 * thumb::swipe_alpha(off / self.s) * slid).round() as u8;
        self.alpha = a;
        self.shown = off.round() as i32;
        self.layer.present(self.hwnd, self.pos.0 + self.shown, self.pos.1, a);
        true
    }
}

/// Shows the thumbnail of a capture that was just made; `label` says what was done with it
/// ("Copied", "Saved").
pub fn show(label: &str, img: impl Into<Arc<Image>>) {
    show_of(label, img.into(), Kind::Shot, None, false)
}

/// The same for a freeform area, whose outside stays see-through.
pub fn show_clear(label: &str, img: Image) {
    show_of(label, img.into(), Kind::Shot, None, true)
}

/// The card of a screenshot saved as a PDF: its buttons show the file in its folder.
pub fn show_pdf(img: Image, file: &std::path::Path) {
    show_of("Saved as PDF", img.into(), Kind::Pdf, Some(file.to_path_buf()), false)
}

/// The card of a recording that was saved (`img` is its first picture): Trim, and the file in
/// its folder.
pub fn show_film(label: &str, img: Image, file: &std::path::Path) {
    show_of(label, img.into(), Kind::Film, Some(file.to_path_buf()), false)
}

/// The card of a screenshot that came from another computer of the group and is on the
/// clipboard now: it slides in from the screen's right edge, says where it is from, and
/// pulses once it is in. (With less motion it is simply there.)
pub fn show_from(img: Image, from: &str) {
    // (it flies from nowhere: a capture made a moment ago is not where it comes from)
    FROM.with(|f| f.set(None));
    show_of("Received", img.into(), Kind::Shot, None, false);
    THUMB.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return };
        let Some(t) = g.as_mut() else { return };
        t.from = Some(thumb::from_words(from));
        // (from just past the edge of its screen: its window's left side on that edge)
        let dist = (t.area.right - t.pos.0).max(0) as f32;
        t.slide = (!anim::reduced()).then(|| (anim::now(), dist));
        t.render();
    });
}

fn show_of(label: &str, img: Arc<Image>, kind: Kind, file: Option<std::path::PathBuf>, clear: bool) {
    close();
    unsafe {
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let blind = BLIND.with(|b| b.get());
        let s = blind.unwrap_or_else(|| crate::scale_at(at.x, at.y));
        let from = FROM.with(|f| f.take()).filter(|(said, _)| said.elapsed().as_secs() < 3).map(|(_, r)| r.map(|v| v as f32));
        let Some(full) = (if clear { crate::ui::pin::prepare_clear(&img) } else { crate::ui::pin::prepare(&img) }) else { return };
        let Some(small) = thumb::small_from(&full, s) else { return };
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((W * s).round() as i32, (H * s).round() as i32, (M * s).round() as i32);

        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let edge = (EDGE * s).round() as i32;
        let (px, py) = (wa.right - edge - pw, wa.bottom - edge - ph);
        let (x, y) = (px - m, py - m);

        let bd = blind.is_none().then(|| capture::capture_rect(px, py, pw, ph, false)).flatten().and_then(|shot| glass::backdrop(&shot.px, shot.w as usize, shot.h as usize, 0, 0, pw, ph));

        let hinst = GetModuleHandleW(null_mut());
        let class = wide("SkyshotThumb");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassW(&wc);
        });
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), std::ptr::null(), WS_POPUP, x, y, ww, wh, null_mut(), null_mut(), hinst, null_mut());
        if hwnd.is_null() {
            return;
        }
        // The thumbnail is never in a screenshot or a recording: the next capture, taken while
        // it still shows, is of the screen without it. Where Windows refuses to keep it out,
        // it steps aside while the screen is taken (`step_aside`), and its picture does not fly.
        let excluded = kept_out(hwnd);
        let Some(layer) = Layer::new(ww, wh) else {
            DestroyWindow(hwnd);
            return;
        };
        // The way in: the picture flies from where it was taken, when that is known and
        // motion is not turned down; else the card fades in, as it always did.
        super::fade::sample_motion();
        let (sx, sy) = thumb::slot(small.width(), small.height(), s);
        let to = [(x + sx) as f32, (y + sy) as f32, small.width() as f32, small.height() as f32];
        // (a large area's picture sets off small, from the pointer: `thumb::FROM_POINTER`)
        let path = thumb::flight_at(from, (img.w, img.h), to, anim::reduced() || crate::test_env("SKYSHOT_FLIGHT_REDUCED").is_some(), Some(([at.x as f32, at.y as f32], s)));
        let fly = path.filter(|_| excluded).and_then(|path| fly_window(hinst, hwnd, path, thumb::Sprite::new(full, small.width(), clear), s));
        let flies = fly.is_some();
        let mut t = Thumb { hwnd, layer, bd, s, pos: (x, y), area: wa, img, clear, small, view: View { label: label.to_string(), hover: None }, start: Instant::now(), tracking: false, inside: false, kind, file, press: None, dragging: false, swipe: None, settle: None, shown: 0, enter: None, fly, grown: if flies { 0.0 } else { 1.0 }, excluded, hidden: false, pulse: None, from: None, slide: None, lit: crate::ui::pin::Lit::still(true, None), easing: false, alpha: 0 };
        t.render();
        t.layer.present(hwnd, x, y, 0);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if let Some(f) = t.fly.as_mut() {
            // (its first frame lies exactly on what it is a picture of; then it sets off)
            f.frame(0.0, s, &t.small);
            ShowWindow(f.hwnd, SW_SHOWNOACTIVATE);
            FRAMES.with(|f| f.set((0, 0.0, 0.0)));
            t.enter = Some(anim::now());
        }
        THUMB.with(|c| *c.borrow_mut() = Some(t));
        SetTimer(hwnd, 1, 16, None);
    }
}

/// The window of the flying picture, over the card `card`, as large as it is at the start.
unsafe fn fly_window(hinst: HINSTANCE, card: HWND, path: thumb::Flight, sprite: thumb::Sprite, s: f32) -> Option<Fly> {
    let m = (thumb::FLY_M * s).ceil() as i32;
    let layer = Layer::new(path.from[2].ceil() as i32 + 1 + 2 * m, path.from[3].ceil() as i32 + 1 + 2 * m)?;
    let class = wide("SkyshotThumbFly");
    static REG: Once = Once::new();
    REG.call_once(|| {
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
    });
    // (WS_EX_TRANSPARENT: clicks go through it to whatever it flies over)
    let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, class.as_ptr(), std::ptr::null(), WS_POPUP, path.from[0] as i32 - m, path.from[1] as i32 - m, 1, 1, null_mut(), null_mut(), hinst, null_mut());
    if hwnd.is_null() {
        return None;
    }
    // (a picture that could fly into a capture does not fly: the card fades in)
    if !kept_out(hwnd) {
        DestroyWindow(hwnd);
        return None;
    }
    Some(Fly { hwnd, layer, sprite, path, m, _pacer: Pacer::start(card) })
}

/// Asks Windows to keep a window out of every capture and recording; false when it refused (as
/// it may: an old Windows, a remote session). The test switch `SKYSHOT_SELFTEST_TOAST` lets a
/// screen grab see it, to check its look; `SKYSHOT_SELFTEST_NO_EXCLUDE` has Windows refuse.
unsafe fn kept_out(hwnd: HWND) -> bool {
    if std::env::var_os("SKYSHOT_SELFTEST_TOAST").is_some() {
        return true;
    }
    if crate::test_env("SKYSHOT_SELFTEST_NO_EXCLUDE").is_some() {
        return false;
    }
    SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0
}

/// Before the screen is taken: a card that Windows would not keep out of captures is hidden
/// (and its picture, should it still fly, goes). True when it was: `step_back` shows it again
/// once the screen is taken.
pub fn step_aside() -> bool {
    let hid = THUMB.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return false };
        let Some(t) = g.as_mut().filter(|t| !t.excluded && !t.hidden) else { return false };
        t.hide();
        true
    });
    if hid {
        // (off the screen before it is taken)
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
        }
    }
    hid
}

/// The card hidden by `step_aside` shows again, as it was.
pub fn step_back() {
    THUMB.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(t) = g.as_mut() {
                t.unhide();
            }
        }
    });
}

impl Thumb {
    /// Hidden for a moment; a picture still flying in goes, the card is all there for when it
    /// is back.
    fn hide(&mut self) {
        self.fly = None;
        if self.enter.take().is_some() {
            self.grown = 1.0;
            self.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
            self.render();
        }
        self.hidden = true;
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// A button held down is let go of without a click (a swipe, a drag, the button up
    /// elsewhere): it eases back.
    fn let_go(&mut self) {
        if self.lit.press.held().is_some() {
            self.lit.press.release();
            self.render();
        }
    }

    /// Back after `hide`, as see-through as it is now.
    fn unhide(&mut self) {
        if !self.hidden {
            return;
        }
        self.hidden = false;
        if self.place() {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }
}

/// For the measuring test (repeat.rs): the frames of the last way in, how many, and how long
/// they took to draw and show in all and at most (ms).
#[cfg(feature = "measure")]
pub fn test_frames() -> (u32, f32, f32) {
    FRAMES.with(|f| f.get())
}

/// For a test elsewhere: the card is shown at this scale, without looking at the screen.
#[cfg(test)]
pub(super) fn test_blind(scale: Option<f32>) {
    BLIND.set(scale);
}

/// For a test elsewhere: what the card says, and the picture it keeps.
#[cfg(test)]
pub(super) fn test_card() -> Option<(String, Arc<Image>)> {
    THUMB.with(|t| t.borrow().as_ref().map(|t| (t.view.label.clone(), t.img.clone())))
}

pub fn is_open() -> bool {
    THUMB.with(|t| t.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn close() {
    if let Some(t) = THUMB.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        unsafe {
            KillTimer(t.hwnd, 1);
            DestroyWindow(t.hwnd);
        }
    }
}

/// The user closed the card with its ×: it takes no clicks from now on and fades from as it
/// shows now to nothing in 110 ms (win/fade.rs `fade_out`: taken away before any screenshot,
/// at once with less motion), as an idle card fades and a swiped one slides away (audit C03).
/// A card that is replaced, or hidden for a capture, still goes at once (`close`).
fn close_by_user() {
    let Some(mut t) = THUMB.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
    // (a picture still flying in goes with its card)
    t.fly = None;
    unsafe {
        KillTimer(t.hwnd, 1);
    }
    let (x, y, a) = (t.pos.0 + t.shown, t.pos.1, if t.hidden { 0 } else { t.alpha });
    super::fade::fade_out(t.hwnd, t.layer, x, y, a);
}

/// What a click asks for; done after the window's state is let go.
enum Act {
    Pin,
    Copy,
    Save,
    Close,
    Trim,
    Folder,
    Print,
    MarkUp,
}

fn perform(act: Act) {
    match act {
        Act::Close => close_by_user(),
        Act::MarkUp => {
            // The overlay opens on the picture, as "Mark up" in the history does (history.rs),
            // and the card goes; or it stays, as it was, with one note why.
            if let Err(why) = mark_up(super::overlay::can_open(), super::overlay::try_open_picture) {
                crate::notify("Skyshot", why.words());
            }
        }
        Act::Print => {
            // (the card goes; Skyshot's print window opens on the picture)
            let Some(mut t) = THUMB.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
            // (a picture still flying in goes with its card)
            t.fly = None;
            unsafe {
                KillTimer(t.hwnd, 1);
                DestroyWindow(t.hwnd);
            }
            let img = if t.clear { output::on_white(&t.img) } else { Arc::unwrap_or_clone(t.img) };
            if !super::print::open(img) {
                crate::notify("Skyshot", "The print window could not be opened.");
            }
        }
        Act::Trim | Act::Folder => {
            let file = THUMB.with(|t| t.borrow().as_ref().and_then(|t| t.file.clone()));
            close();
            let Some(f) = file else { return };
            if matches!(act, Act::Trim) {
                if !super::trim::open(&f) {
                    crate::notify("Skyshot", "That recording could not be opened to trim.");
                }
            } else {
                // Explorer opens the folder with the file selected.
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new(output::windows_dir().join("explorer.exe")).raw_arg(format!("/select,\"{}\"", f.display())).spawn();
            }
        }
        Act::Pin => {
            // The picture at its own size, its bottom right corner where the thumbnail's was,
            // kept on the screen.
            let Some(mut t) = THUMB.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
            // (a picture still flying in goes with its card)
            t.fly = None;
            unsafe {
                KillTimer(t.hwnd, 1);
                DestroyWindow(t.hwnd);
            }
            let edge = (EDGE * t.s).round() as i32;
            let x = (t.area.right - edge - t.img.w as i32).max(t.area.left + edge);
            let y = (t.area.bottom - edge - t.img.h as i32).max(t.area.top + edge);
            if super::pin::open_with(Arc::unwrap_or_clone(t.img), x, y, t.clear) {
                // (the card is gone: the picture it became says so)
                super::pin::sign_newest("Pinned", true, true);
            } else {
                crate::notify("Skyshot", "Pin limit reached. Close a pinned picture and try again.");
            }
        }
        Act::Copy => {
            let Some((img, clear)) = THUMB.with(|t| t.borrow().as_ref().map(|t| (t.img.clone(), t.clear))) else { return };
            let ok = if clear { super::overlay::copy_clear(&img) } else { super::overlay::copy_out(img) };
            said_on(if ok { "Copied" } else { thumb::NOT_COPIED }, ok.then_some(Item::Copy));
        }
        Act::Save => {
            let Some((img, clear)) = THUMB.with(|t| t.borrow().as_ref().map(|t| (t.img.clone(), t.clear))) else { return };
            // Straight into the screenshots folder under the next free number (or where the
            // save dialog says, when Skyshot is set to ask); written whole or not at all.
            let (ext, data) = output::encode_for_file(&img, clear);
            let Some(path) = output::target(false, "Screenshot", ext, 0) else { return };
            let ok = data.map(|d| config::write_safely(&path, &d)).unwrap_or(false);
            if !ok && std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(false) {
                let _ = std::fs::remove_file(&path);
            }
            said_on(if ok { "Saved" } else { thumb::NOT_SAVED }, ok.then_some(Item::Save));
        }
    }
}

/// Mark up from the card: `open` opens the overlay on its picture (`overlay::try_open_picture`)
/// while the card is hidden, out of the screen that is taken; once it is open the card goes.
/// When it does not open (or cannot now: `can`), the card is back as it was, with its picture,
/// for another try, and what is to be said comes back (said once, by the caller).
fn mark_up(can: bool, open: impl FnOnce(Image) -> Result<(), (super::overlay::Refused, Image)>) -> Result<(), super::overlay::Refused> {
    use super::overlay::Refused;
    if !can {
        return Err(Refused::Busy);
    }
    let img = THUMB.with(|c| {
        let mut g = c.try_borrow_mut().ok()?;
        let t = g.as_mut()?;
        t.hide();
        Some(std::mem::replace(&mut t.img, Arc::new(Image { w: 0, h: 0, px: Vec::new() })))
    });
    let Some(img) = img else { return Err(Refused::Empty) };
    // (off the screen before the screen is taken)
    unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
    }
    let began = Instant::now();
    match open(Arc::unwrap_or_clone(img)) {
        Ok(()) => {
            close();
            Ok(())
        }
        Err((why, img)) => {
            THUMB.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(t) = g.as_mut() {
                        if img.w > 0 && img.h > 0 {
                            t.img = Arc::new(img);
                        }
                        // (the time it was away is not counted from what it had left)
                        t.start += began.elapsed();
                        t.unhide();
                    }
                }
            });
            Err(why)
        }
    }
}

/// Drags the card's picture out into another program: a recording or a PDF as its own file;
/// a screenshot as a PNG written for it into Skyshot's own temporary folder and as the
/// picture itself (`drag_data`), so that what takes only pictures (a chat's box, a document,
/// an image editor) takes it as well as what takes files. `grab`: where on the card's picture
/// it was taken hold of (it hangs from the pointer there, `drag_image`).
///
/// Windows runs the drag (`SHDoDragDrop`) until the button is let go or Escape is pressed,
/// as `Source` reads them from the mouse and the keyboard themselves: the card never has the
/// keyboard and its thread is never the one in front, so the button let go over another
/// program and Escape never reach its messages, and the drag Windows runs on them alone stuck
/// (the owner, 19 Dec 2026: let go over a text field that took nothing, it would not end).
/// The card stays all the while, and its time starts again after.
fn drag_out(hwnd: HWND, grab: (i32, i32)) {
    let Some((file, img, clear, small)) = THUMB.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|t| (t.file.clone(), t.img.clone(), t.clear, t.small.clone())))) else { return };
    let (path, png) = match file {
        Some(f) if f.exists() => (f, None),
        _ => match drag_file(&img, clear) {
            Some((p, png)) => (p, Some(png)),
            None => {
                // (the card stays, and can still be copied, saved or pinned)
                said("Could not drag");
                return;
            }
        },
    };
    drag_begins(hwnd);
    let ran = unsafe { run_drag(hwnd, &path, png.as_deref().map(|p| (&*img, p, clear)), &small, grab) };
    drag_ends(hwnd, unsafe { under_pointer(hwnd) });
    if !ran {
        said("Could not drag");
    }
}

/// The card's picture is being dragged out: it stays, whatever its time says (`place`).
fn drag_begins(hwnd: HWND) {
    THUMB.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) {
                t.dragging = true;
            }
        }
    });
}

/// The drag is over (dropped, refused or given up): the card is where it was, its time starts
/// again, and it knows afresh whether the pointer is on it (`inside`: its leaving may have
/// gone unsaid while Windows had the mouse).
fn drag_ends(hwnd: HWND, inside: bool) {
    THUMB.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) {
                t.dragging = false;
                t.inside = inside;
                t.tracking = false;
                t.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
            }
        }
    });
}

/// Whether the pointer is on this window now.
unsafe fn under_pointer(hwnd: HWND) -> bool {
    let mut at: POINT = zeroed();
    GetCursorPos(&mut at) != 0 && WindowFromPoint(at) == hwnd
}

/// Runs the drag of `path` (with the picture: `drag_data`) from the card `hwnd` until it is
/// over; false when it could not begin.
unsafe fn run_drag(hwnd: HWND, path: &std::path::Path, picture: Option<(&Image, &[u8], bool)>, small: &Pixmap, grab: (i32, i32)) -> bool {
    use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY};
    use windows::Win32::UI::Shell::SHDoDragDrop;
    if !ole_ready() {
        return false;
    }
    let Some(data) = drag_data(path, picture) else { return false };
    drag_image(&data, small, grab);
    // (the drag's own loop wakes on this thread's messages: with this it wakes at least every
    // 50 ms, so that a button let go or Escape pressed elsewhere is seen at once, even after
    // the card has gone)
    let tick = SetTimer(null_mut(), 0, 50, Some(drag_tick));
    let source: IDropSource = Source { felt: button_down(true) }.into();
    let _ = SHDoDragDrop(windows::Win32::Foundation::HWND(hwnd as *mut _), &data, &source, DROPEFFECT_COPY);
    if tick != 0 {
        KillTimer(null_mut(), tick);
    }
    true
}

unsafe extern "system" fn drag_tick(_: HWND, _: u32, _: usize, _: u32) {}

/// OLE on this thread (a drag and its data need it), once.
fn ole_ready() -> bool {
    thread_local! {
        static OLE: Cell<bool> = const { Cell::new(false) };
    }
    OLE.with(|o| {
        if !o.get() {
            o.set(unsafe { windows::Win32::System::Ole::OleInitialize(None) }.is_ok());
        }
        o.get()
    })
}

/// What a drag of the card does next.
#[derive(Clone, Copy, PartialEq, Debug)]
enum DragNext {
    /// It goes on.
    Go,
    /// It ends where the pointer is: dropped, or given up if what is under it takes nothing.
    Drop,
    /// It is given up.
    Cancel,
}

/// What a drag does next from what is held now: `escape`, Escape pressed (as the drag's own
/// loop saw it, or held now); `seen`, the button that drags still down as the drag's loop saw
/// it; `felt`, as the mouse itself says it is now (None when that cannot be read); `other`,
/// the other button pressed as well. Escape or the other button gives it up; the button let
/// go, whichever saw it first, ends it.
fn drag_next(escape: bool, seen: bool, felt: Option<bool>, other: bool) -> DragNext {
    if escape || other {
        DragNext::Cancel
    } else if !seen || felt == Some(false) {
        DragNext::Drop
    } else {
        DragNext::Go
    }
}

/// Whether the left (`left`) or the right mouse button is down now, as the mouse itself says
/// (with the buttons swapped in Windows' settings, the other one of the mouse).
fn button_down(left: bool) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    unsafe {
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let vk = if left != swapped { VK_LBUTTON } else { VK_RBUTTON };
        GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0
    }
}

/// What tells Windows whether a drag of the card goes on (`drag_next`), from what the drag's
/// own loop saw and from the mouse and the keyboard themselves.
#[windows::core::implement(windows::Win32::System::Ole::IDropSource)]
struct Source {
    /// The mouse itself said the button was down as the drag began: what it says can be gone by.
    felt: bool,
}

impl windows::Win32::System::Ole::IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: windows::Win32::Foundation::BOOL, keys: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, S_OK};
        use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_RBUTTON};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
        let esc = escape.as_bool() || unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } as u16 & 0x8000 != 0;
        let other = keys.0 & MK_RBUTTON.0 != 0 || (self.felt && button_down(false));
        match drag_next(esc, keys.0 & MK_LBUTTON.0 != 0, self.felt.then(|| button_down(true)), other) {
            DragNext::Go => S_OK,
            DragNext::Drop => DRAGDROP_S_DROP,
            DragNext::Cancel => DRAGDROP_S_CANCEL,
        }
    }

    fn GiveFeedback(&self, _effect: windows::Win32::System::Ole::DROPEFFECT) -> windows::core::HRESULT {
        windows::Win32::Foundation::DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// The clipboard's number for a PNG ("PNG", as the clipboard has it after Copy).
fn png_format() -> u16 {
    let name = wide("PNG");
    unsafe { windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW(name.as_ptr()) as u16 }
}

const CF_HDROP: u16 = 15;
const CF_DIB: u16 = 8;

fn format_of(cf: u16) -> windows::Win32::System::Com::FORMATETC {
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    FORMATETC { cfFormat: cf, ptd: null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// What a drag of the card carries: the file as Explorer's own drag of it does (the shell's
/// item and the dropped file, CF_HDROP: whatever takes files takes it); and with a picture
/// (`picture`: it, its PNG, and whether it has see-through parts) the picture itself as Copy
/// puts it on the clipboard: a bitmap (CF_DIB; laid on white when it has see-through parts)
/// and the PNG ("PNG", with them). None when the file cannot be carried.
unsafe fn drag_data(path: &std::path::Path, picture: Option<(&Image, &[u8], bool)>) -> Option<windows::Win32::System::Com::IDataObject> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
    let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).ok()?;
    if let Some((img, png, clear)) = picture {
        let flat;
        let img = if clear {
            flat = output::on_white(img);
            &flat
        } else {
            img
        };
        put(&data, CF_DIB, super::files::dib(img));
        put(&data, png_format(), super::files::global(png));
    }
    Some(data)
}

/// Hands a block of memory to the data as the format `cf`; it is the data's from then on (or
/// freed, when it would not take it).
unsafe fn put(data: &windows::Win32::System::Com::IDataObject, cf: u16, mem: windows_sys::Win32::Foundation::HGLOBAL) -> bool {
    use windows::Win32::System::Com::{STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
    if mem.is_null() {
        return false;
    }
    let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: windows::Win32::Foundation::HGLOBAL(mem) }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
    if data.SetData(&format_of(cf), &medium, true).is_ok() {
        true
    } else {
        GlobalFree(mem);
        false
    }
}

/// How solid the picture that hangs from the pointer is.
const DRAG_SOLID: f32 = 0.8;

/// The card's picture as the drag shows it under the pointer: Windows' order of colours
/// (blue, green, red, alpha, premultiplied, as the card's own), a little see-through.
fn drag_pixels(small: &Pixmap) -> Vec<u8> {
    let k = DRAG_SOLID;
    small.data().as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]].map(|v| (v as f32 * k).round() as u8)).collect()
}

/// The card's picture hangs from the pointer as it is dragged, held where it was taken hold
/// of (`grab`, in its pixels), in every program it passes over. False when Windows would not
/// show it (the drag goes on with the usual pointer).
unsafe fn drag_image(data: &windows::Win32::System::Com::IDataObject, small: &Pixmap, grab: (i32, i32)) -> bool {
    use windows::Win32::Foundation::{COLORREF, POINT as WPOINT, SIZE as WSIZE};
    use windows::Win32::Graphics::Gdi::HBITMAP as WBITMAP;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{CLSID_DragDropHelper, IDragSourceHelper, SHDRAGIMAGE};
    let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) else { return false };
    let (w, h) = (small.width() as i32, small.height() as i32);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    // (top-down, as the pixels are)
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let hbm = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if hbm.is_null() || bits.is_null() {
        return false;
    }
    let px = drag_pixels(small);
    std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
    let image = SHDRAGIMAGE { sizeDragImage: WSIZE { cx: w, cy: h }, ptOffset: WPOINT { x: grab.0.clamp(0, w - 1), y: grab.1.clamp(0, h - 1) }, hbmpDragImage: WBITMAP(hbm), crColorKey: COLORREF(0xFFFF_FFFF) };
    // (taken, the bitmap is Windows' own; refused, it is still this one's)
    if helper.InitializeFromBitmap(&image, data).is_err() {
        DeleteObject(hbm);
        return false;
    }
    true
}

/// For the tests (`--selftest-drag picture.png out.txt`): what a drag of a card with this
/// picture would carry, read back from the data made for it, with no drag made.
pub fn selftest_drag(picture: &str, out: &str) {
    let Some(img) = std::fs::read(picture).ok().and_then(|d| output::decode_png(&d)) else { return };
    let said = (|| unsafe {
        if !ole_ready() {
            return None;
        }
        let (path, png) = drag_file(&img, false)?;
        let data = drag_data(&path, Some((&img, &png, false)))?;
        let has = |cf: u16| data.QueryGetData(&format_of(cf)).is_ok();
        // (the file as a dropped file, CF_HDROP, which every program that takes files takes;
        // the picture as a bitmap and a PNG, which programs that take pictures take)
        Some(format!("{}\ncarries a dropped file: {}\ncarries a bitmap: {}\ncarries a PNG: {}\n{} bytes", path.display(), has(CF_HDROP), has(CF_DIB), has(png_format()), std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)))
    })();
    let _ = std::fs::write(out, said.unwrap_or_else(|| "(none)".into()));
}

/// For the tests (`--selftest-swipe out.txt`): a card of a made-up picture is shown and
/// swiped with mouse messages sent to its own window (the pointer itself does not move): a
/// short slow move to the right, then up, then far to the right. Writes what became of it.
pub fn selftest_swipe(out: &str) {
    let img = Image { w: 320, h: 200, px: [0x60, 0x90, 0xd0, 0xff].repeat(320 * 200) };
    let mut said = Vec::new();
    unsafe {
        let pump = |ms: u64| {
            let end = Instant::now() + std::time::Duration::from_millis(ms);
            while Instant::now() < end {
                let mut m: MSG = zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let at = |x: i32, y: i32| ((y as u32 as isize) << 16 | (x as u16 as isize)) as LPARAM;
        // (from (x, y) in design units on the card: the picture, or the strip left of its buttons)
        let gesture = |hwnd: HWND, from: (f32, f32), moves: &[(i32, i32)], wait: u64| {
            let k = THUMB.with(|c| c.borrow().as_ref().map(|t| t.s).unwrap_or(1.0));
            let (x0, y0) = (((M + from.0) * k) as i32, ((M + from.1) * k) as i32);
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, at(x0, y0));
            for (dx, dy) in moves {
                // (the window moves with the swipe: the place is told in its own pixels)
                let shown = THUMB.with(|c| c.borrow().as_ref().map(|t| t.shown).unwrap_or(0));
                SendMessageW(hwnd, WM_MOUSEMOVE, 1, at(x0 + dx - shown, y0 + dy));
                std::thread::sleep(std::time::Duration::from_millis(wait));
            }
            let shown = THUMB.with(|c| c.borrow().as_ref().map(|t| t.shown).unwrap_or(0));
            let (dx, dy) = moves.last().copied().unwrap_or((0, 0));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, at(x0 + dx - shown, y0 + dy));
        };
        let hwnd_now = || THUMB.with(|c| c.borrow().as_ref().map(|t| t.hwnd));
        show_of("Saved", img.into(), Kind::Shot, None, false);
        pump(200);
        let Some(h) = hwnd_now() else {
            let _ = std::fs::write(out, "no card");
            return;
        };
        let s = THUMB.with(|c| c.borrow().as_ref().map(|t| t.s).unwrap_or(1.0));
        let (strip, picture) = ((30.0, thumb::PIC_H + thumb::BAR_H / 2.0), (60.0, thumb::PIC_H / 2.0));
        let px = |d: f32| (d * s) as i32;
        // a short, slow move to the right: the card follows, then goes back
        let steps: Vec<(i32, i32)> = (1..=6).map(|i| (px(5.0 * i as f32), 0)).collect();
        gesture(h, strip, &steps, 40);
        let followed = THUMB.with(|c| c.borrow().as_ref().map(|t| t.shown).unwrap_or(0));
        said.push(format!("short slow swipe: card followed {followed} px"));
        pump(thumb::SETTLE_MS as u64 + 120);
        let back = THUMB.with(|c| c.borrow().as_ref().map(|t| t.shown));
        said.push(format!("short slow swipe: open {}, back in place {}", is_open() && hwnd_now() == Some(h), back == Some(0)));
        // to the left along the strip: not a swipe, and the card stays where it is
        let left: Vec<(i32, i32)> = vec![(-px(14.0), 0)];
        gesture(h, strip, &left, 10);
        pump(60);
        let still = THUMB.with(|c| c.borrow().as_ref().map(|t| t.shown));
        said.push(format!("move to the left: open {}, in place {}", is_open(), still == Some(0)));
        // far to the right, from the picture: the card slides off and is gone (no pin)
        let far: Vec<(i32, i32)> = (1..=8).map(|i| (px(12.0 * i as f32), px(2.0))).collect();
        gesture(h, picture, &far, 15);
        let moved = THUMB.with(|c| c.borrow().as_ref().map(|t| t.shown).unwrap_or(0));
        said.push(format!("far swipe: card followed {} px", moved));
        pump(thumb::SETTLE_MS as u64 + 150);
        said.push(format!("far swipe: gone {}, nothing pinned {}", !is_open(), super::pin::count() == 0));
        close();
    }
    let _ = std::fs::write(out, said.join("\n"));
}

/// For the tests (`--selftest-flight out.txt`): a card of a made-up picture
/// (`SKYSHOT_FLIGHT_SIZE=WxH`, else 1600x1000) flies in from a made-up area. Nothing of the
/// screen is looked at (the card's glass has nothing behind it) and the clipboard is not
/// touched; `SKYSHOT_FLIGHT_SCALE=2` draws it as at 200 %. Writes where the flying picture started and ended, what its window is, and how
/// long its frames took to draw and show.
pub fn selftest_flight(out: &str) {
    let size = std::env::var("SKYSHOT_FLIGHT_SIZE").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))));
    let (w, h) = size.filter(|(w, h)| *w > 0 && *h > 0 && *w <= 8192 && *h <= 8192).unwrap_or((1600, 1000));
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, ((x / 32 + y / 32) % 2 * 120 + 60) as u8, 255]);
        }
    }
    let img = Image { w, h, px };
    let mut said = Vec::new();
    unsafe {
        let pump = |ms: u64| {
            let end = Instant::now() + std::time::Duration::from_millis(ms);
            while Instant::now() < end {
                let mut m: MSG = zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let front = GetForegroundWindow();
        let area = [60, 40, w as i32, h as i32];
        let scale = std::env::var("SKYSHOT_FLIGHT_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).filter(|v| (1.0..=4.0).contains(v));
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        BLIND.with(|b| b.set(Some(scale.unwrap_or_else(|| crate::scale_at(at.x, at.y)))));
        fly_from(area[0], area[1], area[2], area[3]);
        let t = Instant::now();
        let clear = crate::test_env("SKYSHOT_FLIGHT_CLEAR").is_some();
        show_of("Copied", img.into(), Kind::Shot, None, clear);
        said.push(format!("picture {w} x {h} (see-through {clear}), from {area:?}; shown in {:.1} ms", t.elapsed().as_secs_f32() * 1000.0));
        // where a window's picture lies on the screen (inside its room for the shadow)
        let lies = |f: &Fly| {
            let mut rc: RECT = zeroed();
            GetWindowRect(f.hwnd, &mut rc);
            [rc.left + f.m, rc.top + f.m, rc.right - rc.left - 2 * f.m, rc.bottom - rc.top - 2 * f.m]
        };
        let first = THUMB.with(|c| {
            c.borrow().as_ref().map(|t| {
                let Some(f) = t.fly.as_ref() else { return "no flight: the card fades in".to_string() };
                let ex = GetWindowLongW(f.hwnd, GWL_EXSTYLE) as u32;
                let mut aff = 0u32;
                GetWindowDisplayAffinity(f.hwnd, &mut aff);
                format!("first frame: the picture lies at {:?} (the path starts at {:?}); kept out of captures {}; takes no focus {}; lets clicks through {}", lies(f), f.path.from, aff == WDA_EXCLUDEFROMCAPTURE, ex & WS_EX_NOACTIVATE != 0, ex & WS_EX_TRANSPARENT != 0)
            })
        });
        said.push(first.unwrap_or_else(|| "no card".into()));
        // (just landed, before the card has grown in: the picture lies on its place on the card)
        pump(thumb::FLY_MS as u64 + 30);
        let landed = THUMB.with(|c| {
            c.borrow().as_ref().and_then(|t| {
                let (x, y) = thumb::slot(t.small.width(), t.small.height(), t.s);
                let slot = [t.pos.0 + x, t.pos.1 + y, t.small.width() as i32, t.small.height() as i32];
                t.fly.as_ref().map(|f| format!("landed: the picture lies at {:?}, its place on the card is {:?}: {}", lies(f), slot, lies(f) == slot))
            })
        });
        said.push(landed.unwrap_or_else(|| "landed: (no flying picture)".into()));
        pump(thumb::ENTER_MS as u64 - thumb::FLY_MS as u64 + 200);
        let (n, sum, max) = FRAMES.with(|f| f.get());
        let end = THUMB.with(|c| c.borrow().as_ref().map(|t| (t.fly.is_none(), t.enter.is_none(), t.grown)));
        said.push(format!("after the way in: card open {}, (flying picture gone, arrived, grown) {end:?}", is_open()));
        said.push(format!("frames of the way in: {n}, mean {:.2} ms, longest {:.2} ms", if n > 0 { sum / n as f32 } else { 0.0 }, max));
        said.push(format!("the window in front is the same: {}", GetForegroundWindow() == front));
        close();
        BLIND.with(|b| b.set(None));
    }
    let _ = std::fs::write(out, said.join("\n"));
}

/// Where the PNGs for drags are written: in a portable copy, "Drag" in its "Skyshot data"
/// (nothing of it is left on the computer it runs on); else "Skyshot drag" in the temporary
/// folder.
fn drag_dir() -> std::path::PathBuf {
    match crate::config::portable() {
        Some(d) => d.join("Drag"),
        None => std::env::temp_dir().join("Skyshot drag"),
    }
}

/// Whether a file of that name is one Skyshot wrote for a drag ("Screenshot", the moment in
/// milliseconds, ".png"): only those are ever taken away.
fn drag_owned(name: &str) -> bool {
    name.strip_prefix("Screenshot ").and_then(|n| n.strip_suffix(".png")).is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Takes away the PNGs of earlier drags in `dir` older than `age` seconds (what took them has
/// long read them), and nothing else that is there.
fn drag_sweep(dir: &std::path::Path, age: u64) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for e in list.flatten() {
        let ours = e.file_name().to_str().is_some_and(drag_owned) && e.file_type().is_ok_and(|t| t.is_file());
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > age);
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// A PNG of the picture for a drag, named as a screenshot is, in `drag_dir`, and its bytes; the
/// ones of earlier drags older than a day are taken away first. None when it cannot be written
/// (the card stays as it is).
fn drag_file(img: &Image, clear: bool) -> Option<(std::path::PathBuf, Vec<u8>)> {
    drag_file_in(&drag_dir(), img, clear)
}

fn drag_file_in(dir: &std::path::Path, img: &Image, clear: bool) -> Option<(std::path::PathBuf, Vec<u8>)> {
    std::fs::create_dir_all(dir).ok()?;
    drag_sweep(dir, 86_400);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("Screenshot {stamp}.png"));
    let png = output::encode_cut(img, "png", clear)?;
    crate::config::write_safely(&path, &png).then_some((path, png))
}

/// The card says what was just done, and stays a few seconds more.
fn said(what: &str) {
    said_on(what, None)
}

/// The same; when it was done (`on`: the button pressed), that button pulses and the quiet
/// click is heard (ui/signal.rs).
fn said_on(what: &str, on: Option<Item>) {
    let done = THUMB.with(|c| {
        let mut g = c.borrow_mut();
        let Some(t) = g.as_mut() else { return false };
        t.view.label = what.to_string();
        t.view.hover = None;
        t.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
        if on.is_some() && super::signal::may_show() {
            t.pulse = Some((on, anim::now()));
        }
        t.render();
        true
    });
    if done && on.is_some() {
        crate::sound::play(crate::sound::Sound::TextCopied);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (mx, my) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
        WM_FRAME => {
            // The screen has shown a frame: the next one of the way in.
            THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return };
                if let Some(f) = t.fly.as_ref() {
                    f._pacer.pending.store(false, Ordering::Release);
                }
                t.arrive();
            });
            return 0;
        }
        WM_TIMER => {
            // How see-through the card is at this moment; over once that says None.
            let over = THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return false };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return false };
                !t.place()
            });
            if over {
                close();
            }
            return 0;
        }
        WM_LBUTTONDOWN => {
            THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return };
                if t.settle.is_some() {
                    return;
                }
                let on = t.item_at(mx, my);
                t.press = Some((t.on_screen(mx, my), on == Some(Item::Picture)));
                // (a button held down shows it at once, firmer than its hover)
                if let Some(b) = on.filter(|i| *i != Item::Picture) {
                    t.lit.press.down(Some(b));
                    t.render();
                }
                // (moves off the card still reach it while the button is down)
                SetCapture(hwnd);
            });
            return 0;
        }
        WM_MOUSEMOVE => {
            // The button is down and the pointer has moved off: to the right the card follows
            // it (a swipe); any other way from the picture, the picture is dragged out of the
            // card, as a file, into whatever takes it.
            let (dragging, swiping) = THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return (None, false) };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return (None, false) };
                let (sx, sy) = t.on_screen(mx, my);
                if let Some(w) = t.swipe.as_mut() {
                    let dx = (sx - w.from).max(0) as f32;
                    let ms = w.at.elapsed().as_secs_f32() * 1000.0;
                    if ms >= 1.0 {
                        w.speed = 0.5 * w.speed + 0.5 * (dx - w.dx) / ms;
                        w.at = Instant::now();
                    }
                    w.dx = dx;
                    t.place();
                    return (None, true);
                }
                let Some(((px, py), pic)) = t.press else { return (None, false) };
                if wp & 0x0001 == 0 {
                    t.press = None;
                    t.let_go();
                    return (None, false);
                }
                match thumb::gesture((sx - px) as f32 / t.s, (sy - py) as f32 / t.s, pic) {
                    None => (None, false),
                    Some(Gesture::Swipe) => {
                        t.press = None;
                        t.let_go();
                        t.swipe = Some(Swipe { from: px, dx: (sx - px).max(0) as f32, at: Instant::now(), speed: 0.0 });
                        if t.view.hover.take().is_some() {
                            t.render();
                        }
                        t.place();
                        (None, true)
                    }
                    Some(Gesture::Drag) => {
                        t.press = None;
                        t.let_go();
                        // (where on the picture it was taken hold of: it hangs from the
                        // pointer there)
                        let (sx, sy) = thumb::slot(t.small.width(), t.small.height(), t.s);
                        (Some((px - (t.pos.0 + t.shown + sx), py - (t.pos.1 + sy))), false)
                    }
                    Some(Gesture::Nothing) => {
                        t.press = None;
                        t.let_go();
                        (None, false)
                    }
                }
            });
            if let Some(grab) = dragging {
                ReleaseCapture();
                drag_out(hwnd, grab);
                return 0;
            }
            if swiping {
                return 0;
            }
            THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return };
                if !t.tracking {
                    let mut e: TRACKMOUSEEVENT = zeroed();
                    e.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
                    e.dwFlags = TME_LEAVE;
                    e.hwndTrack = hwnd;
                    TrackMouseEvent(&mut e);
                    t.tracking = true;
                }
                t.inside = true;
                let h = t.item_at(mx, my);
                if h != t.view.hover {
                    t.view.hover = h;
                    t.render();
                }
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return };
                t.tracking = false;
                t.inside = false;
                if t.view.hover.take().is_some() {
                    t.render();
                }
            });
            return 0;
        }
        WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
            let hot = THUMB.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|t| t.view.hover.is_some())).unwrap_or(false));
            SetCursor(LoadCursorW(null_mut(), if hot { IDC_HAND } else { IDC_ARROW }));
            return 1;
        }
        WM_LBUTTONUP => {
            let act = THUMB.with(|c| {
                let mut g = c.try_borrow_mut().ok()?;
                let t = g.as_mut().filter(|t| t.hwnd == hwnd)?;
                t.press = None;
                if t.lit.press.held().is_some() {
                    t.lit.press.release();
                    t.render();
                }
                // Let go after a swipe: far or fast enough, the card slides off the screen and
                // is gone; else it slides back. (no click)
                if let Some(w) = t.swipe.take() {
                    let speed = if w.at.elapsed().as_millis() > 80 { 0.0 } else { w.speed };
                    t.settle = Some((Instant::now(), w.dx, thumb::swipe_away(w.dx / t.s, speed / t.s)));
                    return None;
                }
                if t.settle.is_some() {
                    return None;
                }
                let film = t.kind == Kind::Film;
                Some(match t.item_at(mx, my)? {
                    Item::Picture if film => Act::Trim,
                    Item::Picture => Act::Pin,
                    Item::Copy => Act::Copy,
                    Item::Save => Act::Save,
                    Item::Close => Act::Close,
                    Item::Trim => Act::Trim,
                    Item::Folder => Act::Folder,
                    Item::Print => Act::Print,
                    Item::MarkUp => Act::MarkUp,
                })
            });
            ReleaseCapture();
            if let Some(a) = act {
                perform(a);
            }
            return 0;
        }
        WM_CAPTURECHANGED => {
            // (the mouse was taken away mid-swipe: the card goes back to its place)
            THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return };
                t.press = None;
                if t.lit.press.held().is_some() {
                    t.lit.press.release();
                    t.render();
                }
                if let Some(w) = t.swipe.take() {
                    t.settle = Some((Instant::now(), w.dx, false));
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Renders the card for a picture to a PNG without showing it (`skyshot --selftest-thumb
/// picture.png out.png`); `SKYSHOT_THUMB_HOVER` (0 picture, 1 copy, 2 save, 3 close, 7 mark up) puts the
/// pointer on a part, `SKYSHOT_THUMB_LABEL` sets what it says.
pub fn selftest(picture: &str, out: &str) {
    let Some(img) = std::fs::read(picture).ok().and_then(|d| output::decode_png(&d)) else { return };
    let s = crate::selftest_scale();
    let Some(small) = thumb::small(&img, s) else { return };
    let (lw, lh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
    let Some(mut layer) = Layer::new(lw, lh) else { return };
    let hover = match std::env::var("SKYSHOT_THUMB_HOVER").ok().as_deref() {
        Some("0") => Some(Item::Picture),
        Some("1") => Some(Item::Copy),
        Some("2") => Some(Item::Save),
        Some("3") => Some(Item::Close),
        Some("4") => Some(Item::Trim),
        Some("5") => Some(Item::Folder),
        Some("6") => Some(Item::Print),
        Some("7") => Some(Item::MarkUp),
        _ => None,
    };
    // (`SKYSHOT_THUMB_KIND`: pdf or film; a screenshot's card otherwise)
    let kind = match std::env::var("SKYSHOT_THUMB_KIND").ok().as_deref() {
        Some("pdf") => Kind::Pdf,
        Some("film") => Kind::Film,
        _ => Kind::Shot,
    };
    let label = std::env::var("SKYSHOT_THUMB_LABEL").unwrap_or_else(|_| "Copied".to_string());
    thumb::draw_of(layer.bytes(), lw, lh, s, &View { label, hover }, kind, None, &small);
    let behind: Vec<u8> = [0x3a, 0x34, 0x2e, 0xff].repeat((lw * lh) as usize);
    crate::selftest_save(out, &behind, layer.bytes(), lw, lh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::overlay::Refused;

    fn pic() -> Image {
        Image { w: 64, h: 40, px: (0..64 * 40).flat_map(|i| [(i % 251) as u8, 90, 200, 255]).collect() }
    }

    /// A card with no window on the screen (its window handle is none: nothing is shown).
    fn card(excluded: bool) {
        let t = Thumb { hwnd: null_mut(), layer: Layer::new(20, 20).unwrap(), bd: None, s: 1.0, pos: (0, 0), area: unsafe { zeroed() }, img: pic().into(), clear: false, small: Pixmap::new(8, 5).unwrap(), view: View { label: "Copied".into(), hover: None }, start: Instant::now(), tracking: false, inside: false, kind: Kind::Shot, file: None, press: None, dragging: false, swipe: None, settle: None, shown: 0, enter: None, fly: None, grown: 1.0, excluded, hidden: false, pulse: None, from: None, slide: None, lit: crate::ui::pin::Lit::still(true, None), easing: false, alpha: 0 };
        THUMB.with(|c| *c.borrow_mut() = Some(t));
    }

    fn state() -> Option<(bool, Vec<u8>)> {
        THUMB.with(|c| c.borrow().as_ref().map(|t| (t.hidden, t.img.px.clone())))
    }

    /// Mark up that does not open leaves the card as it was, with its picture, for another
    /// try; one that opens takes the card away; and while something else is being captured it
    /// is not even tried.
    #[test]
    fn a_failed_mark_up_keeps_the_card() {
        let was = pic().px;
        card(true);
        let mut asked = false;
        assert_eq!(mark_up(true, |img| {
            asked = true;
            assert!(state().is_some_and(|(hidden, _)| hidden), "the card is not out of the way");
            Err((Refused::Screen, img))
        }), Err(Refused::Screen));
        assert!(asked);
        assert_eq!(state(), Some((false, was.clone())), "the card or its picture is gone");
        // (busy: nothing is tried, and the card does not even blink)
        assert_eq!(mark_up(false, |_| panic!("tried while busy")), Err(Refused::Busy));
        assert_eq!(state(), Some((false, was.clone())));
        assert!(!Refused::Busy.words().is_empty() && Refused::Screen.words().contains("Try again"));
        // (opened: the card goes, its picture with the overlay)
        assert_eq!(mark_up(true, |img| {
            assert!(img.px == was);
            Ok(())
        }), Ok(()));
        assert!(state().is_none());
        // (no card: nothing)
        assert_eq!(mark_up(true, |_| panic!("no card")), Err(Refused::Empty));
    }

    /// A card that Windows would not keep out of captures steps aside while the screen is
    /// taken, and comes back; one that is kept out stays where it is.
    #[test]
    fn a_card_not_kept_out_of_captures_steps_aside() {
        card(true);
        assert!(!step_aside());
        assert_eq!(state().map(|s| s.0), Some(false));
        card(false);
        assert!(step_aside());
        assert_eq!(state().map(|s| s.0), Some(true));
        assert!(!step_aside(), "hidden twice");
        step_back();
        assert_eq!(state().map(|s| s.0), Some(false));
        close();
        assert!(!step_aside());
    }

    /// Every still picture of the screen (`capture::still`, through which `capture` takes each:
    /// the overlay, Capture again, a window, Shift+PrtSc) is taken with a card that Windows
    /// would not keep out of captures off the screen, and the card is back after, also when no
    /// picture came; a card kept out stays. Inside the overlay's own step aside (its retake) it
    /// comes back only at the outer end (C05).
    #[test]
    fn every_still_is_taken_with_a_card_in_captures_aside() {
        use super::super::capture::still;
        let hidden = || state().map(|s| s.0);
        card(false);
        let got = still(|| {
            assert_eq!(hidden(), Some(true), "the card is on the screen as it is taken");
            None::<u8>
        });
        assert!(got.is_none());
        assert_eq!(hidden(), Some(false), "back after a look that found nothing");
        card(true);
        still(|| assert_eq!(hidden(), Some(false), "a card kept out stays"));
        assert_eq!(hidden(), Some(false));
        card(false);
        assert!(step_aside());
        still(|| assert_eq!(hidden(), Some(true)));
        assert_eq!(hidden(), Some(true), "the outer step aside still holds it");
        step_back();
        assert_eq!(hidden(), Some(false));
        close();
    }

    /// A drag's PNG of a portable copy is written in its "Skyshot data", never in the
    /// computer's temporary folder; only Skyshot's own old drag files are ever taken away.
    #[test]
    fn a_portable_drag_stays_in_skyshot_data() {
        let root = std::env::temp_dir().join(format!("skyshot-drag-test-{}", std::process::id()));
        let data = root.join("Skyshot data");
        std::fs::create_dir_all(&data).unwrap();
        crate::config::PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = Some(data.clone()));
        assert_eq!(drag_dir(), data.join("Drag"));
        let (path, _) = drag_file(&pic(), false).expect("a drag file");
        assert!(path.starts_with(data.join("Drag")) && drag_owned(path.file_name().unwrap().to_str().unwrap()));
        assert!(output::decode_png(&std::fs::read(&path).unwrap()).is_some_and(|i| (i.w, i.h) == (64, 40)));
        crate::config::PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = None);
        // (the sweep: Skyshot's old drag files go; somebody else's, and new ones, stay)
        let dir = root.join("sweep");
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
        for name in ["Screenshot 1700000000000.png", "Screenshot of mine.png", "notes.txt", "Screenshot 1700000000001.png.bak"] {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            f.set_modified(old).unwrap();
        }
        std::fs::write(dir.join("Screenshot 1800000000000.png"), b"new").unwrap();
        drag_sweep(&dir, 86_400);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["Screenshot 1700000000001.png.bak", "Screenshot 1800000000000.png", "Screenshot of mine.png", "notes.txt"]);
        // (a folder it cannot write: no file, and no panic; the card stays as it is)
        let blocked = root.join("blocked");
        std::fs::write(&blocked, b"a file where the folder would be").unwrap();
        assert!(drag_file_in(&blocked.join("Drag"), &pic(), false).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A drag of the card goes on while the button is held, and ends the moment it is let go,
    /// whether the drag's own loop saw that or only the mouse itself did (the button let go over
    /// another program, which the card's thread never hears of: the drag the owner could not
    /// end, 19 Dec 2026); Escape or the other button gives it up at once, also with the button
    /// let go at the same moment. Where the mouse cannot be read, what the loop saw decides.
    #[test]
    fn a_drag_ends_when_let_go_and_gives_up_on_escape() {
        use DragNext::*;
        assert_eq!(drag_next(false, true, Some(true), false), Go);
        assert_eq!(drag_next(false, false, Some(false), false), Drop);
        assert_eq!(drag_next(false, true, Some(false), false), Drop, "let go over another program");
        assert_eq!(drag_next(false, false, Some(true), false), Drop);
        assert_eq!(drag_next(false, true, None, false), Go);
        assert_eq!(drag_next(false, false, None, false), Drop);
        assert_eq!(drag_next(true, true, Some(true), false), Cancel);
        assert_eq!(drag_next(true, false, Some(false), false), Cancel, "Escape with the button let go");
        assert_eq!(drag_next(true, true, None, false), Cancel);
        assert_eq!(drag_next(false, true, Some(true), true), Cancel, "the other button");
    }

    /// While its picture is dragged out the card stays, however long the drag takes; after it,
    /// its time starts again from the start and it goes as it would have.
    #[test]
    fn the_card_stays_while_its_picture_is_dragged() {
        let long_ago = || Instant::now() - std::time::Duration::from_secs(120);
        let place = || THUMB.with(|c| c.borrow_mut().as_mut().map(|t| t.place()));
        card(true);
        drag_begins(null_mut());
        THUMB.with(|c| c.borrow_mut().as_mut().unwrap().start = long_ago());
        assert_eq!(place(), Some(true), "the card went in the middle of a drag");
        assert!(THUMB.with(|c| c.borrow().as_ref().unwrap().start.elapsed().as_secs() < 5), "its time did not start again");
        THUMB.with(|c| c.borrow_mut().as_mut().unwrap().start = long_ago());
        drag_ends(null_mut(), false);
        assert!(THUMB.with(|c| c.borrow().as_ref().is_some_and(|t| !t.dragging && !t.inside)));
        assert_eq!(place(), Some(true), "after the drag its time starts again");
        THUMB.with(|c| c.borrow_mut().as_mut().unwrap().start = long_ago());
        assert_eq!(place(), Some(false), "after the drag it still goes in time");
        // (let go on the card: it knows the pointer is there and stays)
        drag_ends(null_mut(), true);
        THUMB.with(|c| c.borrow_mut().as_mut().unwrap().start = long_ago());
        assert_eq!(place(), Some(true));
        close();
    }

    /// The bytes of one format the data offers; None when it does not offer it.
    unsafe fn offered(data: &windows::Win32::System::Com::IDataObject, cf: u16) -> Option<Vec<u8>> {
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        data.QueryGetData(&format_of(cf)).ok().ok()?;
        let mut m = data.GetData(&format_of(cf)).ok()?;
        let h = m.u.hGlobal.0;
        let p = GlobalLock(h) as *const u8;
        let bytes = (!p.is_null()).then(|| std::slice::from_raw_parts(p, GlobalSize(h)).to_vec());
        GlobalUnlock(h);
        windows::Win32::System::Ole::ReleaseStgMedium(&mut m);
        bytes
    }

    /// Every format the data lists.
    unsafe fn listed(data: &windows::Win32::System::Com::IDataObject) -> Vec<u16> {
        let list = data.EnumFormatEtc(windows::Win32::System::Com::DATADIR_GET.0 as u32).unwrap();
        let mut out = Vec::new();
        let mut one = [format_of(0)];
        while list.Next(&mut one, None).0 == 0 {
            out.push(one[0].cfFormat);
        }
        out
    }

    /// A screenshot's drag carries its PNG file as a dropped file and the picture itself as a
    /// bitmap and a PNG, so that what takes only pictures (a chat's box, a document) takes it
    /// too; a freeform area's bitmap is laid on white, its PNG keeps what is see-through; a
    /// recording's or a PDF's drag carries only its file. The picture hangs from the pointer.
    #[test]
    fn a_drag_carries_the_file_and_the_picture() {
        let dir = std::env::temp_dir().join(format!("skyshot-drag-data-{}", std::process::id()));
        assert!(ole_ready());
        unsafe {
            let img = pic();
            let (path, png) = drag_file_in(&dir, &img, false).expect("a drag file");
            let data = drag_data(&path, Some((&img, &png, false))).expect("the drag's data");
            // (the file: what Explorer, a mail or a chat that takes files takes)
            assert!(offered(&data, CF_HDROP).is_some(), "no dropped file");
            let mut name = [0u16; 1024];
            let m = data.GetData(&format_of(CF_HDROP)).unwrap();
            let n = windows_sys::Win32::UI::Shell::DragQueryFileW(m.u.hGlobal.0, 0, name.as_mut_ptr(), name.len() as u32);
            // (the same file, compared by its full name: a TEMP of the 8.3 short form, as on CI
            // runners, "C:\Users\RUNNER~1", names it otherwise than the drag's long one)
            let dropped = std::path::PathBuf::from(String::from_utf16_lossy(&name[..n as usize]));
            assert_eq!(std::fs::canonicalize(&dropped).unwrap(), std::fs::canonicalize(&path).unwrap());
            let mut m = m;
            windows::Win32::System::Ole::ReleaseStgMedium(&mut m);
            // (the bitmap, as Copy puts it on the clipboard: 64 x 40, bottom row first)
            let dib = offered(&data, CF_DIB).expect("no bitmap");
            let head = |at: usize| i32::from_le_bytes(dib[at..at + 4].try_into().unwrap());
            assert_eq!((head(4), head(8), u16::from_le_bytes([dib[14], dib[15]])), (64, 40, 24));
            let last_row = &img.px[39 * 64 * 4..];
            assert_eq!(&dib[40..43], &last_row[..3]);
            // (the PNG, byte for byte the file's)
            assert_eq!(offered(&data, png_format()).expect("no PNG"), png);
            let all = listed(&data);
            assert!([CF_HDROP, CF_DIB, png_format()].iter().all(|f| all.contains(f)), "not all listed: {all:?}");
            // (the picture under the pointer, held where it was taken hold of)
            let small = Pixmap::new(8, 5).unwrap();
            assert!(drag_image(&data, &small, (3, 2)));
            let bits = wide("DragImageBits");
            assert!(offered(&data, windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW(bits.as_ptr()) as u16).is_some());

            // A freeform area: the bitmap on white, the PNG as it is.
            let mut cut = pic();
            cut.px[39 * 64 * 4 + 3] = 0;
            let (path, png) = drag_file_in(&dir, &cut, true).expect("a drag file");
            let data = drag_data(&path, Some((&cut, &png, true))).unwrap();
            let dib = offered(&data, CF_DIB).unwrap();
            assert_eq!(&dib[40..43], &output::on_white(&cut).px[39 * 64 * 4..39 * 64 * 4 + 3]);
            assert_eq!(offered(&data, png_format()).unwrap(), png);

            // A recording's (or a PDF's) own file: only the file.
            let film = dir.join("Recording 1.mp4");
            std::fs::write(&film, b"not really a film").unwrap();
            let data = drag_data(&film, None).unwrap();
            assert!(offered(&data, CF_HDROP).is_some());
            assert!(offered(&data, CF_DIB).is_none() && offered(&data, png_format()).is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The picture under the pointer is the card's, in Windows' order of colours and a little
    /// see-through.
    #[test]
    fn the_dragged_picture_is_the_cards_a_little_see_through() {
        let mut small = Pixmap::new(2, 1).unwrap();
        small.data_mut().copy_from_slice(&[200, 100, 50, 255, 0, 0, 0, 0]);
        let k = |v: u8| (v as f32 * DRAG_SOLID).round() as u8;
        assert_eq!(drag_pixels(&small), [k(50), k(100), k(200), k(255), 0, 0, 0, 0]);
        const { assert!(DRAG_SOLID > 0.5 && DRAG_SOLID < 1.0) };
    }

}
