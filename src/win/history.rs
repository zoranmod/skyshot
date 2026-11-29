//! The clipboard history window on Windows. The list is the shared src/history.rs, what the
//! window shows is ui/history.rs; here are the window, the mouse, the wheel and the keys.
//!
//! It opens with its shortcut or from the panel, in the middle of the screen the pointer is
//! on. A click or Enter puts the entry back on the clipboard (and, with sharing on, sends it),
//! closes the window and gives the keyboard back to the window that had it, so that Ctrl+V
//! pastes there at once. Esc, or a click anywhere else, closes it.

use crate::glass::{self, Layer};
use crate::ui::history::{draw, follow, items, Item, View, H, HEAD, M, ROWS, W};
use crate::{capture, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::Once;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;

struct Win {
    hwnd: HWND,
    layer: Layer,
    bd: Option<Pixmap>,
    s: f32,
    x: i32,
    y: i32,
    view: View,
    /// The window that had the keyboard before: it gets it back.
    before: HWND,
    tracking: bool,
    /// Wheel turns not yet a whole row.
    wheel: i32,
    /// The list's change count the window shows.
    seen: u64,
    fade: super::fade::Fade,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

impl Win {
    fn render(&mut self) {
        let (lw, lh) = (self.layer.w, self.layer.h);
        draw(self.layer.bytes(), lw, lh, self.s, &self.view, self.bd.as_ref());
        let (a, dy) = self.fade.step(self.hwnd, self.s);
        self.layer.present(self.hwnd, self.x, self.y + dy, a);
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
    unsafe {
        let before = GetForegroundWindow();
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let s = crate::scale_at((wa.left + wa.right) / 2, (wa.top + wa.bottom) / 2);
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((W * s) as i32, (H * s) as i32, (M * s).round() as i32);
        let (x, y) = ((wa.left + wa.right - ww) / 2, (wa.top + wa.bottom - wh) / 2);
        let bd = capture::capture_rect(x + m, y + m, pw, ph, false).and_then(|shot| glass::backdrop(&shot.px, shot.w as usize, shot.h as usize, 0, 0, pw, ph));

        let hinst = GetModuleHandleW(null_mut());
        let class = wide("SkyshotHistory");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassW(&wc);
        });
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), wide("Clipboard history").as_ptr(), WS_POPUP, x, y, ww, wh, null_mut(), null_mut(), hinst, null_mut());
        let Some(layer) = (if hwnd.is_null() { None } else { Layer::new(ww, wh) }) else { return };
        let view = View { entries: crate::history::entries(), scroll: 0, selected: 0, hover: None, this: "This PC" };
        let mut w = Win { hwnd, layer, bd, s, x, y, view, before, tracking: false, wheel: 0, seen: crate::history::changes(), fade: super::fade::Fade::new() };
        w.render();
        WIN.with(|c| *c.borrow_mut() = Some(w));
        // (a look a few times a second: text from another computer shows while it is open)
        SetTimer(hwnd, 1, 300, None);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

/// Closes the window; `back` gives the keyboard back to the window that had it.
fn close(back: bool) {
    if let Some(w) = WIN.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        unsafe {
            DestroyWindow(w.hwnd);
            if back && !w.before.is_null() && IsWindow(w.before) != 0 {
                SetForegroundWindow(w.before);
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

fn perform(act: Act) {
    match act {
        Act::None => {}
        Act::Close => close(true),
        Act::Copy(text) => {
            close(true);
            super::clip::copy_again(&text);
            if crate::config::get().toasts {
                crate::notify("Copied to the clipboard", "");
            }
        }
        Act::CopyImage(e) => {
            close(true);
            let png = crate::history::image_path(&e).and_then(|p| std::fs::read(p).ok());
            let img = png.as_deref().and_then(crate::output::decode_png);
            match (img, png) {
                (Some(img), Some(png)) if crate::output::copy_with_png(crate::tray_hwnd(), &img, Some(&png)) => {
                    crate::history::add_image(&img, &png, None);
                    super::clip::share_picture(png);
                    if crate::config::get().toasts {
                        crate::notify("Copied to the clipboard", "");
                    }
                }
                _ => crate::notify("Skyshot", "That screenshot could not be copied."),
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (mx, my) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    let act = WIN.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return None };
        let w = g.as_mut().filter(|w| w.hwnd == hwnd)?;
        match msg {
            WM_MOUSEMOVE => {
                if !w.tracking {
                    let mut t: TRACKMOUSEEVENT = zeroed();
                    t.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
                    t.dwFlags = TME_LEAVE;
                    t.hwndTrack = hwnd;
                    TrackMouseEvent(&mut t);
                    w.tracking = true;
                }
                let h = w.item_at(mx, my);
                if h != w.view.hover {
                    w.view.hover = h;
                    if let Some(Item::Row(i)) = h {
                        w.view.selected = i;
                    }
                    w.render();
                }
                Some(Act::None)
            }
            WM_MOUSELEAVE => {
                w.tracking = false;
                if w.view.hover.take().is_some() {
                    w.render();
                }
                Some(Act::None)
            }
            WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
                SetCursor(LoadCursorW(null_mut(), if w.view.hover.is_some() { IDC_HAND } else { IDC_ARROW }));
                Some(Act::None)
            }
            WM_LBUTTONUP => Some(w.item_at(mx, my).map(|i| click(w, i)).unwrap_or(Act::None)),
            WM_MOUSEWHEEL => {
                w.wheel += ((wp >> 16) & 0xffff) as i16 as i32;
                while w.wheel.abs() >= 120 {
                    let by = if w.wheel > 0 { -1 } else { 1 };
                    w.wheel -= w.wheel.signum() * 120;
                    w.scroll(by);
                }
                Some(Act::None)
            }
            // Up and Down choose, Enter copies, Esc closes.
            WM_KEYDOWN => match wp as u16 {
                VK_DOWN | VK_UP if !w.view.entries.is_empty() => {
                    let n = w.view.entries.len();
                    w.view.selected = if wp as u16 == VK_DOWN { (w.view.selected + 1).min(n - 1) } else { w.view.selected.saturating_sub(1) };
                    w.view.hover = None;
                    follow(&mut w.view);
                    w.render();
                    Some(Act::None)
                }
                VK_RETURN => Some(click(w, Item::Row(w.view.selected))),
                VK_ESCAPE => Some(Act::Close),
                _ => Some(Act::None),
            },
            WM_TIMER if wp == super::fade::T_FADE => {
                w.render();
                Some(Act::None)
            }
            WM_TIMER => {
                let now = crate::history::changes();
                if now != w.seen {
                    w.seen = now;
                    // (the entry the keys were on stays chosen, wherever it went in the list)
                    let chosen = w.view.entries.get(w.view.selected).map(|e| e.text.clone());
                    w.view.entries = crate::history::entries();
                    w.view.selected = chosen.and_then(|t| w.view.entries.iter().position(|e| e.text == t)).unwrap_or(0);
                    follow(&mut w.view);
                    w.render();
                }
                Some(Act::None)
            }
            // The window can be moved by its header.
            WM_MOVE => {
                (w.x, w.y) = (mx, my);
                Some(Act::None)
            }
            // (clicked somewhere else: the window goes, as a menu would)
            WM_ACTIVATE if (wp & 0xffff) as u32 == WA_INACTIVE => Some(Act::Close),
            WM_CLOSE => Some(Act::Close),
            _ => None,
        }
    });
    match act {
        // (a window that lost the keyboard to another one does not take it back)
        Some(Act::Close) if msg == WM_ACTIVATE => {
            close(false);
            0
        }
        Some(a) => {
            perform(a);
            0
        }
        None => {
            if msg == WM_NCHITTEST {
                let at = WIN.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|w| (w.x, w.y, w.s))));
                if let Some((wx, wy, s)) = at {
                    let (x, y) = ((mx - wx) as f32 / s - M, (my - wy) as f32 / s - M);
                    if (0.0..HEAD).contains(&y) && (0.0..W - 60.0).contains(&x) {
                        return HTCAPTION as LRESULT;
                    }
                }
                return HTCLIENT as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

/// Renders the window to a PNG without showing it (`skyshot --selftest-history file.png`; with
/// `SKYSHOT_HISTORY_EMPTY` set, the empty list), with made-up entries.
pub fn selftest(path: &str) {
    use crate::history::Entry;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let entries = if std::env::var_os("SKYSHOT_HISTORY_EMPTY").is_some() {
        vec![]
    } else {
        vec![
            Entry { text: "Meeting moved to Thursday at 10".into(), at: now - 20, from: String::new(), ..Default::default() },
            Entry { text: "https://github.com/zoranmod/skyshot/releases".into(), at: now - 300, from: "Zoran’s MacBook Pro".into(), ..Default::default() },
            Entry { text: "Dragi Zoran,\nhvala na poruci. Šaljem čćžšđ u prilogu.".into(), at: now - 4000, from: String::new(), ..Default::default() },
            Entry { text: "cargo build --release".into(), at: now - 90_000, from: "OFFICE-PC".into(), ..Default::default() },
        ]
    };
    let view = View { entries, scroll: 0, selected: 1, hover: None, this: "This PC" };
    unsafe {
        let s = windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0;
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((W * s) as i32, (H * s) as i32, (M * s).round() as i32);
        let Some(shot) = capture::capture_rect(300, 100, ww, wh, false) else { return };
        let bd = glass::backdrop(&shot.px, ww as usize, wh as usize, m, m, pw, ph);
        let Some(mut layer) = Layer::new(ww, wh) else { return };
        draw(layer.bytes(), ww, wh, s, &view, bd.as_ref());
        let mut px = shot.px.clone();
        for (d, sp) in px.chunks_exact_mut(4).zip(layer.bytes().chunks_exact(4)) {
            let inv = 255 - sp[3] as u32;
            for i in 0..3 {
                d[i] = (sp[i] as u32 + d[i] as u32 * inv / 255).min(255) as u8;
            }
        }
        let img = crate::output::Image { w: ww as u32, h: wh as u32, px };
        if let Some(d) = crate::output::encode_png(&img) {
            let _ = std::fs::write(path, d);
        }
    }
}
