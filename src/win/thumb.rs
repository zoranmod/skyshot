//! The window of the capture's thumbnail (how it is drawn: ui/thumb.rs). One at a time, in
//! the bottom right corner of the screen the mouse is on; it fades in, stays a few seconds
//! (for as long as the pointer is over it) and fades out. Swiped to the right with the mouse,
//! it slides off the screen and is gone. It never takes the keyboard and is never in a
//! screenshot or a recording.

use crate::glass::{self, Layer};
use crate::output::{self, Image};
use crate::ui::note;
use crate::ui::thumb::{self, Gesture, Item, Kind, View, EDGE, H, M, W};
use crate::{capture, config, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::Once;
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
    /// The picture as it was taken, for pinning, copying and saving.
    img: Image,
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
    /// The card is being swiped to the right.
    swipe: Option<Swipe>,
    /// Let go after a swipe: when, from how far to the right (pixels), and whether it goes.
    settle: Option<(Instant, f32, bool)>,
    /// How far to the right of its place the window is now, in pixels.
    shown: i32,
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
}

impl Thumb {
    fn render(&mut self) {
        let (lw, lh) = (self.layer.w, self.layer.h);
        thumb::draw_of(self.layer.bytes(), lw, lh, self.s, &self.view, self.kind, self.bd.as_ref(), &self.small);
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
        // (under the pointer, or while it is swiped, it stays: its time starts again later)
        if (self.inside || self.swipe.is_some() || self.settle.is_some()) && self.start.elapsed().as_millis() > note::FADE_IN {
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
        let Some(a) = note::alpha_at(self.start.elapsed().as_millis(), thumb::hold_ms(self.kind)) else { return false };
        let a = (a as f32 * thumb::swipe_alpha(off / self.s)).round() as u8;
        self.shown = off.round() as i32;
        self.layer.present(self.hwnd, self.pos.0 + self.shown, self.pos.1, a);
        true
    }
}

/// Shows the thumbnail of a capture that was just made; `label` says what was done with it
/// ("Copied", "Saved").
pub fn show(label: &str, img: Image) {
    show_of(label, img, Kind::Shot, None, false)
}

/// The same for a freeform area, whose outside stays see-through.
pub fn show_clear(label: &str, img: Image) {
    show_of(label, img, Kind::Shot, None, true)
}

/// The card of a screenshot saved as a PDF: its buttons show the file in its folder.
pub fn show_pdf(img: Image, file: &std::path::Path) {
    show_of("Saved as PDF", img, Kind::Pdf, Some(file.to_path_buf()), false)
}

/// The card of a recording that was saved (`img` is its first picture): Trim, and the file in
/// its folder.
pub fn show_film(label: &str, img: Image, file: &std::path::Path) {
    show_of(label, img, Kind::Film, Some(file.to_path_buf()), false)
}

fn show_of(label: &str, img: Image, kind: Kind, file: Option<std::path::PathBuf>, clear: bool) {
    close();
    unsafe {
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let s = crate::scale_at(at.x, at.y);
        let Some(small) = thumb::small_of(&img, s, clear) else { return };
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((W * s).round() as i32, (H * s).round() as i32, (M * s).round() as i32);

        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let edge = (EDGE * s).round() as i32;
        let (px, py) = (wa.right - edge - pw, wa.bottom - edge - ph);
        let (x, y) = (px - m, py - m);

        let bd = capture::capture_rect(px, py, pw, ph, false).and_then(|shot| glass::backdrop(&shot.px, shot.w as usize, shot.h as usize, 0, 0, pw, ph));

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
        // it still shows, is of the screen without it. (The test switch lets a screen grab
        // see it, to check its look.)
        if std::env::var_os("SKYSHOT_SELFTEST_TOAST").is_none() {
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
        let Some(layer) = Layer::new(ww, wh) else {
            DestroyWindow(hwnd);
            return;
        };
        let mut t = Thumb { hwnd, layer, bd, s, pos: (x, y), area: wa, img, clear, small, view: View { label: label.to_string(), hover: None }, start: Instant::now(), tracking: false, inside: false, kind, file, press: None, swipe: None, settle: None, shown: 0 };
        t.render();
        t.layer.present(hwnd, x, y, 0);
        THUMB.with(|c| *c.borrow_mut() = Some(t));
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, 1, 16, None);
    }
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

/// What a click asks for; done after the window's state is let go.
enum Act {
    Pin,
    Copy,
    Save,
    Close,
    Trim,
    Folder,
    Print,
}

fn perform(act: Act) {
    match act {
        Act::Close => close(),
        Act::Print => {
            // (the card goes; Skyshot's print window opens on the picture)
            let Some(t) = THUMB.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
            unsafe {
                KillTimer(t.hwnd, 1);
                DestroyWindow(t.hwnd);
            }
            let img = if t.clear { output::on_white(&t.img) } else { t.img };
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
            let Some(t) = THUMB.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
            unsafe {
                KillTimer(t.hwnd, 1);
                DestroyWindow(t.hwnd);
            }
            let edge = (EDGE * t.s).round() as i32;
            let x = (t.area.right - edge - t.img.w as i32).max(t.area.left + edge);
            let y = (t.area.bottom - edge - t.img.h as i32).max(t.area.top + edge);
            if !super::pin::open_with(t.img, x, y, t.clear) {
                crate::notify("Skyshot", "Pin limit reached. Close a pinned picture and try again.");
            }
        }
        Act::Copy => {
            let Some((img, clear)) = THUMB.with(|t| t.borrow().as_ref().map(|t| (t.img.clone(), t.clear))) else { return };
            let ok = if clear { super::overlay::copy_clear(&img) } else { super::overlay::copy_out(img) };
            said(if ok { "Copied" } else { "Could not copy" });
        }
        Act::Save => {
            let Some((img, clear)) = THUMB.with(|t| t.borrow().as_ref().map(|t| (t.img.clone(), t.clear))) else { return };
            // Straight into the screenshots folder under the next free number (or where the
            // save dialog says, when Skyshot is set to ask); written whole or not at all.
            let Some(path) = output::target(false, "Screenshot", "png", 0) else { return };
            let ok = output::encode_cut(&img, "png", clear).map(|d| config::write_safely(&path, &d)).unwrap_or(false);
            if !ok && std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(false) {
                let _ = std::fs::remove_file(&path);
            }
            said(if ok { "Saved" } else { "Could not save" });
        }
    }
}

/// Drags the card's picture out into another program, as a file: the recording or the PDF it
/// tells of, or, for a screenshot, a PNG written for it into Skyshot's own temporary folder.
/// Windows runs the drag (`SHDoDragDrop`) until the button is let go; the card stays.
fn drag_out(hwnd: HWND) {
    let Some((file, img, clear)) = THUMB.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|t| (t.file.clone(), t.img.clone(), t.clear)))) else { return };
    let path = match file {
        Some(f) if f.exists() => f,
        _ => {
            let Some(p) = drag_file(&img, clear) else { return };
            p
        }
    };
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::System::Com::IDataObject;
        use windows::Win32::System::Ole::{OleInitialize, DROPEFFECT_COPY};
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SHDoDragDrop, BHID_DataObject};
        let _ = OleInitialize(None);
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path.as_os_str()), None) else { return };
        let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return };
        // (the card stays while it is dragged: its time starts again afterwards)
        let _ = SHDoDragDrop(windows::Win32::Foundation::HWND(hwnd as *mut _), &data, None, DROPEFFECT_COPY);
    }
    THUMB.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(t) = g.as_mut() {
                t.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
            }
        }
    });
}

/// For the tests (`--selftest-drag picture.png out.txt`): what a drag of a card with this
/// picture would carry, read back from the data Windows makes of it (the file dropped), with
/// no drag made.
pub fn selftest_drag(picture: &str, out: &str) {
    let Some(img) = std::fs::read(picture).ok().and_then(|d| output::decode_png(&d)) else { return };
    let said = (|| unsafe {
        use windows::core::HSTRING;
        use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
        use windows::Win32::System::Ole::OleInitialize;
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, BHID_DataObject};
        let _ = OleInitialize(None);
        let path = drag_file(&img, false)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).ok()?;
        let fmt = FORMATETC { cfFormat: 15 /* CF_HDROP */, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        // (it carries the file as a dropped file, CF_HDROP, which every program that takes
        // files takes)
        let carries = data.QueryGetData(&fmt).is_ok();
        Some(format!("{}
carries a dropped file: {carries}
{} bytes", path.display(), std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)))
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
        show_of("Saved", img, Kind::Shot, None, false);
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

/// A PNG of the picture in Skyshot's temporary folder, named as a screenshot is, for a drag;
/// the ones of earlier drags older than a day are taken away first.
fn drag_file(img: &Image, clear: bool) -> Option<std::path::PathBuf> {
    let dir = std::env::temp_dir().join("Skyshot drag");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(list) = std::fs::read_dir(&dir) {
        for e in list.flatten() {
            let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs() > 86_400).unwrap_or(false);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("Screenshot {stamp}.png"));
    let png = output::encode_cut(img, "png", clear)?;
    crate::config::write_safely(&path, &png).then_some(path)
}

/// The card says what was just done, and stays a few seconds more.
fn said(what: &str) {
    THUMB.with(|c| {
        if let Some(t) = c.borrow_mut().as_mut() {
            t.view.label = what.to_string();
            t.view.hover = None;
            t.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
            t.render();
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (mx, my) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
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
                t.press = Some((t.on_screen(mx, my), t.item_at(mx, my) == Some(Item::Picture)));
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
                let Ok(mut g) = c.try_borrow_mut() else { return (false, false) };
                let Some(t) = g.as_mut().filter(|t| t.hwnd == hwnd) else { return (false, false) };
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
                    return (false, true);
                }
                let Some(((px, py), pic)) = t.press else { return (false, false) };
                if wp & 0x0001 == 0 {
                    t.press = None;
                    return (false, false);
                }
                match thumb::gesture((sx - px) as f32 / t.s, (sy - py) as f32 / t.s, pic) {
                    None => (false, false),
                    Some(Gesture::Swipe) => {
                        t.press = None;
                        t.swipe = Some(Swipe { from: px, dx: (sx - px).max(0) as f32, at: Instant::now(), speed: 0.0 });
                        if t.view.hover.take().is_some() {
                            t.render();
                        }
                        t.place();
                        (false, true)
                    }
                    Some(Gesture::Drag) => {
                        t.press = None;
                        (true, false)
                    }
                    Some(Gesture::Nothing) => {
                        t.press = None;
                        (false, false)
                    }
                }
            });
            if dragging {
                ReleaseCapture();
                drag_out(hwnd);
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
/// picture.png out.png`); `SKYSHOT_THUMB_HOVER` (0 picture, 1 copy, 2 save, 3 close) puts the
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
