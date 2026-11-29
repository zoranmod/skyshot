//! The installer's window: Skyshot's own, in the look of the tray panel, instead of two plain
//! message boxes. It asks (install, update or remove), shows that it is working while Windows
//! asks for permission and the files are written, and says when it is done.
//!
//! The work itself is in setup.rs; this is only the window.

use super::setup;
use crate::draw::*;
use crate::glass::{self, Layer};
use crate::text::{self, Font};
use crate::{capture, output, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::Once;
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, Transform};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;
/// The administrator's part has ended; wParam is 0 (done), 1 (failed) or 2 (permission declined).
const WM_WORK_DONE: u32 = WM_APP + 1;

// Design units (multiplied by the display scaling).
const W: f32 = 420.0;
const H: f32 = 308.0;
/// Room around the window for its shadow.
const M: f32 = 24.0;
const P: f32 = 20.0;
const HEAD: f32 = 92.0;
const CARD_Y: f32 = 100.0;
const CARD_H: f32 = 136.0;
const FOOT_H: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Install,
    Remove,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Ask,
    Working,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    /// The "Start with Windows" switch.
    Toggle,
    /// The coloured button: Install, Update, Remove, Done, Try again.
    Primary,
    /// Cancel or Close.
    Secondary,
}

/// How the window was left.
pub enum Outcome {
    Cancelled,
    /// Installed; whether Skyshot is to start with Windows.
    Installed { autostart: bool },
    /// Removing was confirmed.
    Remove,
}

/// What the window shows at this moment.
#[derive(Clone, Copy)]
struct View {
    mode: Mode,
    page: Page,
    /// An installed copy is already there: this replaces it.
    update: bool,
    autostart: bool,
    hover: Option<Item>,
    /// Where the moving part of the progress bar is, 0..1.
    phase: f32,
}

struct Win {
    hwnd: HWND,
    layer: Layer,
    bd: Option<Pixmap>,
    s: f32,
    x: i32,
    y: i32,
    view: View,
    tracking: bool,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    static OUTCOME: RefCell<Option<Outcome>> = const { RefCell::new(None) };
}

fn primary_label(v: &View) -> &'static str {
    match (v.mode, v.page) {
        (_, Page::Done) => "Done",
        (_, Page::Failed) => "Try again",
        (Mode::Remove, _) => "Remove",
        (Mode::Install, _) if v.update => "Update",
        (Mode::Install, _) => "Install",
    }
}

/// Every clickable part as (item, [x, y, w, h]) in design units.
fn items(v: &View) -> Vec<(Item, [f32; 4])> {
    let fy = H - FOOT_H + 12.0;
    let primary = (Item::Primary, [W - P - 92.0, fy, 92.0, 32.0]);
    let secondary = (Item::Secondary, [W - P - 92.0 - 8.0 - 76.0, fy, 76.0, 32.0]);
    match (v.mode, v.page) {
        (_, Page::Working) => vec![],
        (_, Page::Done) => vec![primary],
        (Mode::Install, Page::Ask) => vec![(Item::Toggle, [P, CARD_Y + 96.0, W - 2.0 * P, 40.0]), primary, secondary],
        _ => vec![primary, secondary],
    }
}

/// Draws the window into a premultiplied BGRA buffer of lw x lh pixels (the window and the
/// room for its shadow). `bd` is the blurred screen behind it.
fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>) {
    buf.fill(0);
    let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
    let dir = setup::program_dir().to_string_lossy().into_owned();
    // Text is laid on afterwards: (text, x, y, font, colour), in design units.
    let mut labels: Vec<(&str, f32, f32, Font, u32)> = Vec::new();
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
    let title = match (v.mode, v.update) {
        (Mode::Remove, _) => "Remove Skyshot",
        (Mode::Install, true) => "Update Skyshot",
        (Mode::Install, false) => "Install Skyshot",
    };
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        let o = M * s;
        let u = |x: f32| o + x * s;
        let bottom = u(H).round();
        glass::panel(&mut pm, bd, o, o, W * s, bottom - o, 14.0 * s, s, 132);

        // The footer: a darker strip that follows the window's bottom corners.
        let y_foot = H - FOOT_H;
        {
            let (x0, y0, x1, y1, r) = (u(0.0) + 1.0, u(y_foot).round(), u(W) - 1.0, bottom - 1.0, 13.0 * s);
            let k = r * 0.5523;
            let mut pb = PathBuilder::new();
            pb.move_to(x0, y0);
            pb.line_to(x1, y0);
            pb.line_to(x1, y1 - r);
            pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
            pb.line_to(x0 + r, y1);
            pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(0x000000, la(34)), FillRule::Winding, Transform::identity(), None);
            }
            fill_rect(&mut pm, u(0.0) + 1.0, u(y_foot).round(), W * s - 2.0, 1.0, layer(), la(20));
        }

        // Header: the feather, what this window does, the version.
        draw_logo(&mut pm, u(P + 4.0), u(P + 6.0), 52.0 * s);
        labels.push(("Screenshots and screen recording", P + 70.0, P + 40.0, Font::Small, muted()));
        labels.push((version, W - P - 4.0 - tw(version, Font::Small), P + 40.0, Font::Small, faint()));

        // The card in the middle.
        let top = u(CARD_Y).round();
        let height = u(CARD_Y + CARD_H).round() - top;
        fill_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, layer(), la(13));
        stroke_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
        let line = |pm: &mut PixmapMut, y: f32| fill_rect(pm, u(P + 12.0), u(y).round(), (W - 2.0 * P - 24.0) * s, 1.0, layer(), la(16));
        let mid = W / 2.0;
        match (v.mode, v.page) {
            (Mode::Install, Page::Ask) => {
                // Two things it does, and the one choice.
                draw_icon(&mut pm, Icon::Folder, u(P + 26.0), u(CARD_Y + 24.0), 18.0 * s, muted());
                labels.push((if v.update { "Replaces the copy in Program Files" } else { "Goes into Program Files" }, P + 52.0, CARD_Y + 7.0, Font::Body, soft()));
                labels.push((dir.as_str(), P + 52.0, CARD_Y + 26.0, Font::Small, muted()));
                line(&mut pm, CARD_Y + 48.0);
                draw_icon(&mut pm, Icon::Area, u(P + 26.0), u(CARD_Y + 72.0), 18.0 * s, muted());
                labels.push(("Added to the Start menu", P + 52.0, CARD_Y + 55.0, Font::Body, soft()));
                labels.push(("Lives in the tray; Print Screen captures", P + 52.0, CARD_Y + 74.0, Font::Small, muted()));
                line(&mut pm, CARD_Y + 96.0);
                if v.hover == Some(Item::Toggle) {
                    fill_rrect(&mut pm, u(P + 4.0), u(CARD_Y + 100.0), (W - 2.0 * P - 8.0) * s, 32.0 * s, 7.0 * s, layer(), la(14));
                }
                labels.push(("Start with Windows", P + 12.0, CARD_Y + 96.0 + (40.0 - th(Font::Body)) / 2.0, Font::Body, soft()));
                let (sw, sh) = (36.0, 20.0);
                let (sx, sy) = (W - P - 12.0 - sw, CARD_Y + 96.0 + (40.0 - sh) / 2.0);
                if v.autostart {
                    fill_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, ACCENT, 255);
                    fill_circle(&mut pm, u(sx + sw - 10.0), u(sy + 10.0), 6.5 * s, 0xffffff, 255);
                } else {
                    fill_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, layer(), la(30));
                    stroke_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, 1.0, layer(), la(36));
                    fill_circle(&mut pm, u(sx + 10.0), u(sy + 10.0), 6.0 * s, muted(), 255);
                }
            }
            (Mode::Remove, Page::Ask) | (Mode::Remove, Page::Failed) => {
                draw_icon(&mut pm, Icon::Trash, u(P + 26.0), u(CARD_Y + 34.0), 18.0 * s, muted());
                labels.push(("The program and its settings are removed", P + 52.0, CARD_Y + 17.0, Font::Body, soft()));
                labels.push(("Also its Start menu entry and starting with Windows", P + 52.0, CARD_Y + 36.0, Font::Small, muted()));
                line(&mut pm, CARD_Y + 68.0);
                draw_icon(&mut pm, Icon::Folder, u(P + 26.0), u(CARD_Y + 102.0), 18.0 * s, muted());
                labels.push(("Your files stay", P + 52.0, CARD_Y + 85.0, Font::Body, soft()));
                labels.push(("Screenshots and recordings are left where they are", P + 52.0, CARD_Y + 104.0, Font::Small, muted()));
            }
            (_, Page::Working) => {
                let t = if v.update { "Updating Skyshot…" } else { "Installing Skyshot…" };
                labels.push((t, mid - tw(t, Font::Strong) / 2.0, CARD_Y + 34.0, Font::Strong, ink()));
                let t = "Confirm the Windows prompt to continue";
                labels.push((t, mid - tw(t, Font::Small) / 2.0, CARD_Y + 58.0, Font::Small, muted()));
                // A bar with a part that travels: how long Windows takes is not known.
                let (bx, bw, by) = (P + 48.0, W - 2.0 * P - 96.0, CARD_Y + 94.0);
                fill_rrect(&mut pm, u(bx), u(by), bw * s, 4.0 * s, 2.0 * s, layer(), la(30));
                let part = bw * 0.3;
                let at = bx + (bw - part) * (0.5 - 0.5 * (v.phase * std::f32::consts::TAU).cos());
                fill_rrect(&mut pm, u(at), u(by), part * s, 4.0 * s, 2.0 * s, ACCENT, 255);
            }
            (_, Page::Done) => {
                fill_circle(&mut pm, u(mid), u(CARD_Y + 38.0), 19.0 * s, ACCENT, 255);
                draw_icon(&mut pm, Icon::Check, u(mid), u(CARD_Y + 38.0), 20.0 * s, 0xffffff);
                let t = if v.update { "Skyshot is updated" } else { "Skyshot is installed" };
                labels.push((t, mid - tw(t, Font::Strong) / 2.0, CARD_Y + 68.0, Font::Strong, ink()));
                let t = "Look for the feather in the tray, or press Print Screen";
                labels.push((t, mid - tw(t, Font::Small) / 2.0, CARD_Y + 94.0, Font::Small, muted()));
            }
            (Mode::Install, Page::Failed) => {
                fill_circle(&mut pm, u(mid), u(CARD_Y + 38.0), 19.0 * s, RED, 255);
                draw_icon(&mut pm, Icon::Close, u(mid), u(CARD_Y + 38.0), 18.0 * s, 0xffffff);
                let t = "Skyshot could not be installed";
                labels.push((t, mid - tw(t, Font::Strong) / 2.0, CARD_Y + 68.0, Font::Strong, ink()));
                let t = "Program Files could not be written to";
                labels.push((t, mid - tw(t, Font::Small) / 2.0, CARD_Y + 94.0, Font::Small, muted()));
            }
        }

        // The footer: a word about what comes next, and the buttons.
        if v.page == Page::Ask {
            draw_icon(&mut pm, Icon::Info, u(P + 12.0), u(y_foot + FOOT_H / 2.0), 15.0 * s, faint());
            labels.push(("Windows will ask for permission", P + 26.0, y_foot + (FOOT_H - th(Font::Small)) / 2.0, Font::Small, faint()));
        }
        for (item, [x, y, w, h]) in items(v) {
            let hot = v.hover == Some(item);
            match item {
                Item::Primary => {
                    let t = primary_label(v);
                    let rgb = if v.mode == Mode::Remove && v.page == Page::Ask { RED } else { ACCENT };
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, rgb, 255);
                    if hot {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 0xffffff, 36);
                    }
                    labels.push((t, x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, 0xffffff));
                }
                Item::Secondary => {
                    let t = if v.page == Page::Failed { "Close" } else { "Cancel" };
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(if hot { 36 } else { 18 }));
                    stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(20));
                    labels.push((t, x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                }
                Item::Toggle => {}
            }
        }
    }
    let o = M * s;
    for (t, x, y, font, rgb) in labels {
        text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, t, font, rgb, 255, s);
    }
    // (the title is larger than any of the interface's fonts)
    text::draw_px(buf, lw, lh, (o + (P + 70.0) * s).round() as i32, (o + (P + 8.0) * s).round() as i32, title, 22.0 * s, ink());
}

impl Win {
    fn render(&mut self) {
        let (lw, lh) = (self.layer.w, self.layer.h);
        draw(self.layer.bytes(), lw, lh, self.s, &self.view, self.bd.as_ref());
        if !self.hwnd.is_null() {
            self.layer.present(self.hwnd, self.x, self.y, 255);
        }
    }

    /// The item under a point of the window, in pixels.
    fn item_at(&self, mx: i32, my: i32) -> Option<Item> {
        let (x, y) = (mx as f32 / self.s - M, my as f32 / self.s - M);
        items(&self.view).into_iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| i)
    }
}

/// Starts the administrator's part on a thread of its own: Windows' prompt and the copying
/// take as long as they take, and the window keeps drawing meanwhile.
fn start_work(w: &mut Win) {
    w.view.page = Page::Working;
    w.view.hover = None;
    w.render();
    let hwnd = w.hwnd as isize;
    unsafe {
        SetTimer(w.hwnd, 1, 30, None);
    }
    std::thread::spawn(move || {
        let code = match setup::install_admin() {
            Some(0) => 0,
            Some(_) => 1,
            None => 2,
        };
        unsafe {
            PostMessageW(hwnd as HWND, WM_WORK_DONE, code, 0);
        }
    });
}

fn click(w: &mut Win, item: Item) -> bool {
    match (item, w.view.mode, w.view.page) {
        (Item::Toggle, _, _) => {
            w.view.autostart = !w.view.autostart;
            w.render();
        }
        (Item::Primary, Mode::Install, Page::Ask | Page::Failed) => start_work(w),
        (Item::Primary, Mode::Remove, Page::Ask) => {
            OUTCOME.with(|o| *o.borrow_mut() = Some(Outcome::Remove));
            return true;
        }
        _ => return true,
    }
    false
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (mx, my) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    // Some(true) closes the window; None leaves the message to Windows.
    let done = WIN.with(|c| {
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
                    w.render();
                }
                Some(false)
            }
            WM_MOUSELEAVE => {
                w.tracking = false;
                if w.view.hover.take().is_some() {
                    w.render();
                }
                Some(false)
            }
            WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
                SetCursor(LoadCursorW(null_mut(), if w.view.hover.is_some() { IDC_HAND } else { IDC_ARROW }));
                Some(false)
            }
            WM_LBUTTONUP => Some(w.item_at(mx, my).map(|i| click(w, i)).unwrap_or(false)),
            WM_KEYDOWN if w.view.page != Page::Working => match wp as u16 {
                VK_RETURN => Some(click(w, Item::Primary)),
                VK_ESCAPE => Some(true),
                _ => Some(false),
            },
            // The window can be moved by its header.
            WM_MOVE => {
                (w.x, w.y) = (mx, my);
                Some(false)
            }
            WM_TIMER => {
                w.view.phase = (GetTickCount() % 1600) as f32 / 1600.0;
                w.render();
                Some(false)
            }
            WM_WORK_DONE => {
                KillTimer(hwnd, 1);
                w.view.page = match wp {
                    0 => Page::Done,
                    1 => Page::Failed,
                    _ => Page::Ask,
                };
                w.render();
                SetForegroundWindow(hwnd);
                Some(false)
            }
            // (not while the files are being written)
            WM_CLOSE => Some(w.view.page != Page::Working),
            _ => None,
        }
    });
    match done {
        Some(true) => {
            if let Some(w) = WIN.with(|c| c.borrow_mut().take()) {
                // Left on the page that says it is done: it is installed, however the window
                // was closed.
                if w.view.page == Page::Done {
                    OUTCOME.with(|o| *o.borrow_mut() = Some(Outcome::Installed { autostart: w.view.autostart }));
                }
                DestroyWindow(w.hwnd);
            }
            0
        }
        Some(false) => 0,
        None => {
            if msg == WM_NCHITTEST {
                // The header moves the window; the rest is the window's own.
                let top = WIN.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|w| (w.y, w.s)))).map(|(y, s)| ((my - y) as f32 / s - M) < HEAD);
                return if top == Some(true) { HTCAPTION as LRESULT } else { HTCLIENT as LRESULT };
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

/// Shows the window and stays until it is closed. `autostart` is how the "Start with Windows"
/// switch stands at first.
pub fn run(mode: Mode, autostart: bool) -> Outcome {
    unsafe {
        // In the middle of the screen the pointer is on.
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
        let bd = capture::capture_rect(x + m, y + m, pw, ph, false)
            .and_then(|shot| glass::backdrop(&shot.px, shot.w as usize, shot.h as usize, 0, 0, pw, ph));

        let hinst = GetModuleHandleW(null_mut());
        let class = wide("SkyshotSetup");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            // (the exe's own icon, for the taskbar)
            wc.hIcon = LoadIconW(hinst, 1 as *const u16);
            RegisterClassW(&wc);
        });
        let title = if mode == Mode::Install { "Skyshot Setup" } else { "Remove Skyshot" };
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_APPWINDOW, class.as_ptr(), wide(title).as_ptr(), WS_POPUP, x, y, ww, wh, null_mut(), null_mut(), hinst, null_mut());
        let Some(layer) = (if hwnd.is_null() { None } else { Layer::new(ww, wh) }) else { return Outcome::Cancelled };
        let update = setup::program_dir().join("skyshot.exe").exists();
        let view = View { mode, page: Page::Ask, update, autostart, hover: None, phase: 0.0 };
        let mut w = Win { hwnd, layer, bd, s, x, y, view, tracking: false };
        w.render();
        OUTCOME.with(|o| *o.borrow_mut() = None);
        WIN.with(|c| *c.borrow_mut() = Some(w));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = zeroed();
        while WIN.with(|c| c.borrow().is_some()) && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    OUTCOME.with(|o| o.borrow_mut().take()).unwrap_or(Outcome::Cancelled)
}

/// Renders one page of the window to a PNG without showing it
/// (`skyshot --selftest-setup file.png`; `SKYSHOT_SETUP_PAGE` picks the page: 0 install,
/// 1 working, 2 done, 3 failed, 4 remove, 5 update).
pub fn selftest(path: &str) {
    let n: u32 = std::env::var("SKYSHOT_SETUP_PAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let (mode, page, update) = match n {
        1 => (Mode::Install, Page::Working, false),
        2 => (Mode::Install, Page::Done, false),
        3 => (Mode::Install, Page::Failed, false),
        4 => (Mode::Remove, Page::Ask, false),
        5 => (Mode::Install, Page::Ask, true),
        _ => (Mode::Install, Page::Ask, false),
    };
    unsafe {
        let s = GetDpiForSystem() as f32 / 96.0;
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((W * s) as i32, (H * s) as i32, (M * s).round() as i32);
        let Some(shot) = capture::capture_rect(300, 200, ww, wh, false) else { return };
        let bd = glass::backdrop(&shot.px, ww as usize, wh as usize, m, m, pw, ph);
        let Some(mut layer) = Layer::new(ww, wh) else { return };
        let view = View { mode, page, update, autostart: true, hover: if n == 0 { Some(Item::Primary) } else { None }, phase: 0.3 };
        draw(layer.bytes(), ww, wh, s, &view, bd.as_ref());
        // Over the screen behind it, as it would look.
        let mut px = shot.px.clone();
        for (d, sp) in px.chunks_exact_mut(4).zip(layer.bytes().chunks_exact(4)) {
            let inv = 255 - sp[3] as u32;
            for i in 0..3 {
                d[i] = (sp[i] as u32 + d[i] as u32 * inv / 255).min(255) as u8;
            }
        }
        let img = output::Image { w: ww as u32, h: wh as u32, px };
        if let Some(d) = output::encode_png(&img) {
            let _ = std::fs::write(path, d);
        }
    }
}
