//! The window of the capture's thumbnail (how it is drawn: ui/thumb.rs). One at a time, in
//! the bottom right corner of the screen the mouse is on; it fades in, stays a few seconds
//! (for as long as the pointer is over it) and fades out. It never takes the keyboard and is
//! never in a screenshot or a recording.

use crate::glass::{self, Layer};
use crate::output::{self, Image};
use crate::ui::note;
use crate::ui::thumb::{self, Item, Kind, View, EDGE, H, M, W};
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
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
    /// The button went down on the picture, here: a move far enough from it is a drag.
    press: Option<(i32, i32)>,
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
}

/// Shows the thumbnail of a capture that was just made; `label` says what was done with it
/// ("Copied", "Saved").
pub fn show(label: &str, img: Image) {
    show_of(label, img, Kind::Shot, None)
}

/// The card of a screenshot saved as a PDF: its buttons show the file in its folder.
pub fn show_pdf(img: Image, file: &std::path::Path) {
    show_of("Saved as PDF", img, Kind::Pdf, Some(file.to_path_buf()))
}

/// The card of a recording that was saved (`img` is its first picture): Trim, and the file in
/// its folder.
pub fn show_film(label: &str, img: Image, file: &std::path::Path) {
    show_of(label, img, Kind::Film, Some(file.to_path_buf()))
}

fn show_of(label: &str, img: Image, kind: Kind, file: Option<std::path::PathBuf>) {
    close();
    unsafe {
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let s = crate::scale_at(at.x, at.y);
        let Some(small) = thumb::small(&img, s) else { return };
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
        let mut t = Thumb { hwnd, layer, bd, s, pos: (x, y), area: wa, img, small, view: View { label: label.to_string(), hover: None }, start: Instant::now(), tracking: false, inside: false, kind, file, press: None };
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
            if !super::print::open(t.img) {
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
            if !super::pin::open(t.img, x, y) {
                crate::notify("Skyshot", "Pin limit reached. Close a pinned picture and try again.");
            }
        }
        Act::Copy => {
            let Some(img) = THUMB.with(|t| t.borrow().as_ref().map(|t| t.img.clone())) else { return };
            let ok = super::overlay::copy_out(img);
            said(if ok { "Copied" } else { "Could not copy" });
        }
        Act::Save => {
            let Some(img) = THUMB.with(|t| t.borrow().as_ref().map(|t| t.img.clone())) else { return };
            // Straight into the screenshots folder under the next free number (or where the
            // save dialog says, when Skyshot is set to ask); written whole or not at all.
            let Some(path) = output::target(false, "Screenshot", "png", 0) else { return };
            let ok = output::encode_png(&img).map(|d| config::write_safely(&path, &d)).unwrap_or(false);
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
    let Some((file, img)) = THUMB.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|t| (t.file.clone(), t.img.clone())))) else { return };
    let path = match file {
        Some(f) if f.exists() => f,
        _ => {
            let Some(p) = drag_file(&img) else { return };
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
        let path = drag_file(&img)?;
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

/// A PNG of the picture in Skyshot's temporary folder, named as a screenshot is, for a drag;
/// the ones of earlier drags older than a day are taken away first.
fn drag_file(img: &Image) -> Option<std::path::PathBuf> {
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
    let png = output::encode_png(img)?;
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
                // (under the pointer it stays: its time starts again when the pointer leaves)
                if t.inside && t.start.elapsed().as_millis() > note::FADE_IN {
                    t.start = Instant::now() - std::time::Duration::from_millis(note::FADE_IN as u64);
                }
                match note::alpha_at(t.start.elapsed().as_millis(), thumb::hold_ms(t.kind)) {
                    Some(a) => {
                        t.layer.present(t.hwnd, t.pos.0, t.pos.1, a);
                        false
                    }
                    None => true,
                }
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
                t.press = (thumb::DRAGS && t.item_at(mx, my) == Some(Item::Picture)).then_some((mx, my));
            });
            return 0;
        }
        WM_MOUSEMOVE => {
            // The button is down on the picture and the pointer has moved off: the picture is
            // dragged out of the card, as a file, into whatever takes it.
            let dragging = THUMB.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return None };
                let t = g.as_mut().filter(|t| t.hwnd == hwnd)?;
                let (px, py) = t.press?;
                let far = (thumb::DRAG_AFTER * t.s) as i32;
                if wp & 0x0001 == 0 {
                    t.press = None;
                    return None;
                }
                if (mx - px).abs() < far && (my - py).abs() < far {
                    return None;
                }
                t.press = None;
                Some(())
            });
            if dragging.is_some() {
                drag_out(hwnd);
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
            if let Some(a) = act {
                perform(a);
            }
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
