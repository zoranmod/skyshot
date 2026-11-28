//! The tray icon's right-click panel, in Skyfold's glass look: actions, switches, folders.

use crate::draw::*;
use crate::glass::{self, Layer};
use crate::text::{self, Font};
use crate::{capture, config, output, overlay, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::Once;
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, Transform};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::Sleep;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Everything below is in design units (pixels at 100 %).
const W: f32 = 320.0;
const M: f32 = 36.0; // room around the panel for its shadow
const P: f32 = 12.0;
const HEAD: f32 = 52.0;
const ACT_H: f32 = 54.0;
const TOG_H: f32 = 40.0;
const FOOT_H: f32 = 52.0;
const GAP: f32 = 10.0;
const WM_MOUSELEAVE: u32 = 0x02A3;

const ACTS: [(&str, &str, Icon, u32); 3] = [
    ("Capture area", "Select, mark up, copy or save", Icon::Area, 0x7dacff),
    ("Full screen", "Saved straight to your folder", Icon::Monitor, 0xb6a3ff),
    ("Record video", "Select an area to record", Icon::Video, 0xf6809e),
];

thread_local! {
    /// Which action's shortcut is waiting for new keys.
    static CAPTURING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

fn capturing() -> Option<usize> {
    CAPTURING.with(|c| c.get())
}

/// What the three shortcut chips say.
fn key_labels() -> Vec<String> {
    let cap = capturing();
    config::get()
        .hotkeys
        .iter()
        .enumerate()
        .map(|(i, h)| if cap == Some(i) { "Press keys…".to_string() } else { crate::hotkey_name(*h) })
        .collect()
}
const TOGGLES: [&str; 4] = [
    "Capture the cursor in screenshots",
    "Show a note after copying and saving",
    "Keep the selected area position",
    "Start with Windows",
];
const FOLDERS: [(&str, Icon); 2] = [("Screenshots folder", Icon::Folder), ("Recordings folder", Icon::Video)];
const FOLD_H: f32 = 48.0;
const THEMES: [&str; 3] = ["Dark", "Light", "OLED"];

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Act(usize),
    Toggle(usize),
    /// Opens the folder.
    Folder(usize),
    /// Picks another folder.
    Change(usize),
    /// The shortcut chip of an action: a click changes the shortcut.
    Key(usize),
    /// One of the three themes.
    Theme(usize),
    Install,
    Uninstall,
    Quit,
}

fn folder(i: usize) -> std::path::PathBuf {
    if i == 0 {
        output::pictures_dir()
    } else {
        output::videos_dir()
    }
}

/// The start of the text that fits in `max` design units, with an ellipsis after it.
fn fit_end(t: &str, max: f32, font: Font, s: f32) -> String {
    if text::measure(t, font, s).0 as f32 / s <= max {
        return t.to_string();
    }
    let chars: Vec<char> = t.chars().collect();
    for end in (1..chars.len()).rev() {
        let cut: String = chars[..end].iter().collect::<String>().trim_end().to_string() + "…";
        if text::measure(&cut, font, s).0 as f32 / s <= max {
            return cut;
        }
    }
    String::new()
}

/// The end of the path that fits in `max` design units, with an ellipsis in front.
fn fit(path: &str, max: f32, s: f32) -> String {
    if text::measure(path, Font::Small, s).0 as f32 / s <= max {
        return path.to_string();
    }
    let chars: Vec<char> = path.chars().collect();
    for start in 1..chars.len() {
        let t: String = std::iter::once('…').chain(chars[start..].iter().copied()).collect();
        if text::measure(&t, Font::Small, s).0 as f32 / s <= max {
            return t;
        }
    }
    String::new()
}

struct Flyout {
    hwnd: HWND,
    layer: Layer,
    bd: Option<Pixmap>,
    scale: f32,
    hover: Option<Item>,
    x: i32,
    y: i32,
    tracking: bool,
}

thread_local! {
    static FLY: RefCell<Option<Flyout>> = const { RefCell::new(None) };
}

/// Every clickable row as (item, [x, y, w, h]) in panel coordinates, and the panel's height.
fn layout(s: f32) -> (Vec<(Item, [f32; 4])>, f32) {
    let mut v = Vec::new();
    let mut y = P + HEAD;
    for (i, k) in key_labels().iter().enumerate() {
        // (the chips first: they lie on their rows and must win the hit test)
        let kw = text::measure(k, Font::Small, s).0 as f32 / s + 14.0;
        v.push((Item::Key(i), [W - P - 10.0 - kw, y + i as f32 * ACT_H + (ACT_H - 20.0) / 2.0, kw, 20.0]));
    }
    for i in 0..ACTS.len() {
        v.push((Item::Act(i), [P, y + i as f32 * ACT_H, W - 2.0 * P, ACT_H]));
    }
    y += ACTS.len() as f32 * ACT_H + GAP;
    for i in 0..TOGGLES.len() {
        v.push((Item::Toggle(i), [P, y + i as f32 * TOG_H, W - 2.0 * P, TOG_H]));
    }
    // (the theme row closes the settings card: Dark, Light, OLED side by side)
    let ty = y + TOGGLES.len() as f32 * TOG_H;
    for i in 0..THEMES.len() {
        v.push((Item::Theme(i), [W - P - 12.0 - (THEMES.len() - i) as f32 * 56.0, ty + 7.0, 56.0, TOG_H - 14.0]));
    }
    y += (TOGGLES.len() + 1) as f32 * TOG_H + GAP;
    for i in 0..FOLDERS.len() {
        // (the button first: it lies on its row and must win the hit test)
        v.push((Item::Change(i), [W - P - 10.0 - 68.0, y + i as f32 * FOLD_H + 11.0, 68.0, 26.0]));
        v.push((Item::Folder(i), [P, y + i as f32 * FOLD_H, W - 2.0 * P, FOLD_H]));
    }
    y += FOLDERS.len() as f32 * FOLD_H + P;
    v.push((Item::Quit, [W - P - 78.0, y + 10.0, 78.0, 32.0]));
    if !crate::installed() {
        v.push((Item::Install, [W - P - 78.0 - 8.0 - 88.0, y + 10.0, 88.0, 32.0]));
    } else {
        v.push((Item::Uninstall, [W - P - 78.0 - 8.0 - 100.0, y + 10.0, 100.0, 32.0]));
    }
    (v, y + FOOT_H)
}

fn toggles() -> [bool; 4] {
    let c = config::get();
    [c.capture_cursor, c.toasts, c.keep_selection, crate::autostart_on()]
}

pub fn is_open() -> bool {
    FLY.with(|f| f.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn open() {
    if is_open() {
        return;
    }
    unsafe {
        // Sized for the monitor it opens on.
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let s = crate::scale_at(at.x, at.y);
        let (_, ph) = layout(s);
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((ph + 2.0 * M) * s).round() as i32);
        let (pw, php, m) = ((W * s) as i32, (ph * s) as i32, (M * s).round() as i32);

        // Above the pointer, inside the work area of its monitor.
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let edge = (10.0 * s) as i32;
        let px = (pt.x - pw / 2).min(wa.right - edge - pw).max(wa.left + edge);
        let py = (pt.y - (12.0 * s) as i32 - php).min(wa.bottom - edge - php).max(wa.top + edge);
        let (x, y) = (px - m, py - m);

        let bd = capture::capture_rect(px, py, pw, php, false)
            .and_then(|shot| glass::backdrop(&shot.px, shot.w as usize, shot.h as usize, 0, 0, pw, php));

        let hinst = GetModuleHandleW(null_mut());
        let class = wide("SkyshotFlyout");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassW(&wc);
        });
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("Skyshot").as_ptr(),
            WS_POPUP,
            x,
            y,
            ww,
            wh,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if hwnd.is_null() {
            return;
        }
        let Some(layer) = Layer::new(ww, wh) else {
            DestroyWindow(hwnd);
            return;
        };
        let mut f = Flyout { hwnd, layer, bd, scale: s, hover: None, x, y, tracking: false };
        f.render();
        FLY.with(|c| *c.borrow_mut() = Some(f));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

/// Renders the panel to a PNG without showing it (`skyshot --selftest-menu file.png`).
pub fn selftest(path: &str) {
    unsafe {
        let s = GetDpiForSystem() as f32 / 96.0;
        let (_, ph) = layout(s);
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((ph + 2.0 * M) * s).round() as i32);
        let (pw, php, m) = ((W * s) as i32, (ph * s) as i32, (M * s).round() as i32);
        let (x, y) = (300, 200);
        let Some(shot) = capture::capture_rect(x, y, ww, wh, false) else { return };
        let bd = glass::backdrop(&shot.px, ww as usize, wh as usize, m, m, pw, php);
        let Some(layer) = Layer::new(ww, wh) else { return };
        let mut f = Flyout { hwnd: null_mut(), layer, bd, scale: s, hover: Some(Item::Act(0)), x, y, tracking: false };
        f.render();
        // Over the screen behind it, as it would look.
        let mut px = shot.px.clone();
        for (d, sp) in px.as_chunks_mut::<4>().0.iter_mut().zip(f.layer.bytes().chunks_exact(4)) {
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

/// Stops waiting for a new shortcut and puts the hotkeys back.
fn end_capture() {
    if CAPTURING.with(|c| c.take()).is_some() {
        crate::register_hotkeys();
    }
}

pub fn close() {
    end_capture();
    if let Some(f) = FLY.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        unsafe {
            DestroyWindow(f.hwnd);
        }
    }
}

fn rerender() {
    FLY.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(f) = g.as_mut() {
                f.render();
            }
        }
    });
}

enum Act {
    None,
    Close,
    Click(Item),
    /// New keys for the shortcut that was waiting.
    SetKey(config::Hotkey),
    CancelKey,
}

fn set_key(h: config::Hotkey) {
    let Some(i) = CAPTURING.with(|c| c.take()) else { return };
    let old = config::get().hotkeys[i];
    config::update(|c| c.hotkeys[i] = h);
    if !crate::register_hotkeys() {
        config::update(|c| c.hotkeys[i] = old);
        crate::register_hotkeys();
        crate::notify("Skyshot", "That shortcut is already in use. The old one stays.");
    }
    rerender();
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let act = FLY.with(|c| match c.try_borrow_mut() {
        Ok(mut g) => g.as_mut().filter(|f| f.hwnd == hwnd).map(|f| f.handle(msg, wp, lp)),
        Err(_) => None,
    });
    match act {
        Some(Some(a)) => {
            match a {
                Act::None => {}
                Act::Close => close(),
                Act::Click(item) => click(item),
                Act::SetKey(h) => set_key(h),
                Act::CancelKey => {
                    end_capture();
                    rerender();
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn click(item: Item) {
    unsafe {
        match item {
            Item::Act(i) => {
                close();
                Sleep(170); // let the panel leave the screen before it is captured
                match i {
                    0 => overlay::open(false),
                    1 => crate::full_save(),
                    _ => overlay::open(true),
                }
            }
            Item::Theme(i) => {
                config::update(|c| c.theme = i as u8);
                set_theme(i as u8);
                rerender();
            }
            Item::Toggle(i) => {
                match i {
                    0 => config::update(|c| c.capture_cursor = !c.capture_cursor),
                    1 => config::update(|c| c.toasts = !c.toasts),
                    2 => config::update(|c| c.keep_selection = !c.keep_selection),
                    _ => crate::set_autostart(!crate::autostart_on()),
                }
                rerender();
            }
            Item::Quit => {
                close();
                DestroyWindow(crate::tray_hwnd());
            }
            Item::Install => {
                close();
                crate::install();
            }
            Item::Uninstall => {
                close();
                crate::uninstall();
            }
            Item::Key(i) => {
                // The hotkeys are off while waiting, so the keys reach this panel.
                end_capture();
                crate::unregister_hotkeys();
                CAPTURING.with(|c| c.set(Some(i)));
                rerender();
            }
            Item::Folder(i) => {
                close();
                let d = wide(&folder(i).to_string_lossy());
                ShellExecuteW(null_mut(), wide("open").as_ptr(), d.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
            }
            Item::Change(i) => {
                close();
                let title = if i == 0 { "Folder for screenshots" } else { "Folder for recordings" };
                if let Some(p) = output::pick_folder(title, &folder(i)) {
                    let p = p.to_string_lossy().into_owned();
                    config::update(|c| if i == 0 { c.shots_dir = p } else { c.videos_dir = p });
                }
            }
        }
    }
}

impl Flyout {
    fn item_at(&self, mx: i32, my: i32) -> Option<Item> {
        let s = self.scale;
        let (x, y) = (mx as f32 / s - M, my as f32 / s - M);
        layout(s)
            .0
            .into_iter()
            .find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
            .map(|(i, _)| i)
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<Act> {
        unsafe {
            match msg {
                WM_MOUSEMOVE => {
                    if !self.tracking {
                        let mut t: TRACKMOUSEEVENT = zeroed();
                        t.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
                        t.dwFlags = TME_LEAVE;
                        t.hwndTrack = self.hwnd;
                        TrackMouseEvent(&mut t);
                        self.tracking = true;
                    }
                    let h = self.item_at((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
                    if h != self.hover {
                        self.hover = h;
                        self.render();
                    }
                    Some(Act::None)
                }
                WM_MOUSELEAVE => {
                    self.tracking = false;
                    if self.hover.is_some() {
                        self.hover = None;
                        self.render();
                    }
                    Some(Act::None)
                }
                WM_SETCURSOR => {
                    let id = if self.hover.is_some() { IDC_HAND } else { IDC_ARROW };
                    SetCursor(LoadCursorW(null_mut(), id));
                    Some(Act::None)
                }
                WM_LBUTTONUP => {
                    let h = self.item_at((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
                    Some(h.map(Act::Click).unwrap_or(Act::None))
                }
                // Waiting for a shortcut: the first key that is not a modifier, with the
                // modifiers held. Print Screen only ever sends a key-up.
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP if capturing().is_some() => {
                    let vk = wp as u32;
                    let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                    let modifier = matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
                    if up != (vk == 0x2C) || modifier {
                        Some(Act::None)
                    } else if vk == VK_ESCAPE as u32 {
                        Some(Act::CancelKey)
                    } else {
                        let down = |k: u16| GetKeyState(k as i32) < 0;
                        let mut mods = 0;
                        if down(VK_MENU) {
                            mods |= 1;
                        }
                        if down(VK_CONTROL) {
                            mods |= 2;
                        }
                        if down(VK_SHIFT) {
                            mods |= 4;
                        }
                        if down(VK_LWIN) || down(VK_RWIN) {
                            mods |= 8;
                        }
                        Some(Act::SetKey(config::Hotkey { mods, vk }))
                    }
                }
                WM_KEYDOWN if wp as u16 == VK_ESCAPE => Some(Act::Close),
                WM_ACTIVATE if (wp & 0xffff) as u32 == WA_INACTIVE => Some(Act::Close),
                _ => None,
            }
        }
    }

    fn render(&mut self) {
        let s = self.scale;
        let (items, ph) = layout(s);
        let keys = key_labels();
        let (lw, lh) = (self.layer.w, self.layer.h);
        let hover = self.hover;
        let on = toggles();
        let bd = self.bd.clone();
        let buf = self.layer.bytes();
        buf.fill(0);

        let path_w = W - 2.0 * P - 52.0 - 68.0 - 26.0;
        let paths: Vec<String> = (0..FOLDERS.len()).map(|i| fit(&folder(i).to_string_lossy(), path_w, s)).collect();
        // An action's title and description stop 8 units short of its shortcut chip, however
        // long the shortcut is.
        let act_text: Vec<(String, String)> = (0..ACTS.len())
            .map(|i| {
                let chip = items.iter().find(|(it, _)| *it == Item::Key(i)).map(|(_, r)| r[0]).unwrap_or(W - P);
                let max = chip - 8.0 - (P + 52.0);
                (fit_end(ACTS[i].0, max, Font::Strong, s), fit_end(ACTS[i].1, max, Font::Small, s))
            })
            .collect();
        // Text is laid on afterwards: (text, x, y, font, colour), in design units.
        let mut labels: Vec<(&str, f32, f32, Font, u32)> = Vec::new();
        let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
        let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
        {
            let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
            let o = M * s;
            let u = |v: f32| o + v * s;
            // (whole pixels for the bottom edge, so it stays one sharp line at 125 % and 150 %)
            let bottom = u(ph).round();
            glass::panel(&mut pm, bd.as_ref(), o, o, W * s, bottom - o, 12.0 * s, s, 132);

            // The footer: a darker strip that follows the panel's bottom corners.
            let y_foot = ph - FOOT_H;
            {
                let (x0, y0, x1, y1, r) = (u(0.0) + 1.0, u(y_foot).round(), u(W) - 1.0, bottom - 1.0, 11.0 * s);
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
            labels.push((concat!("Skyshot ", env!("CARGO_PKG_VERSION")), P + 10.0, y_foot + (FOOT_H - th(Font::Small)) / 2.0, Font::Small, faint()));

            // Header: the logo lines up with the icon tiles, the text with the row text.
            draw_logo(&mut pm, u(P + 6.0), u(P + 6.0), 40.0 * s);
            labels.push(("Skyshot", P + 52.0, P + 8.0, Font::Title, ink()));
            labels.push(("Screenshots and screen recording", P + 52.0, P + 29.0, Font::Small, muted()));

            // Cards behind the three groups
            let card = |pm: &mut PixmapMut, y: f32, h: f32| {
                // Both bounds are rounded together so the fill and its one-pixel edge line up.
                let top = u(y).round();
                let height = u(y + h).round() - top;
                fill_rrect(pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, layer(), la(13));
                stroke_rrect(pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
            };
            let y_act = P + HEAD;
            let y_tog = y_act + ACTS.len() as f32 * ACT_H + GAP;
            let y_fold = y_tog + (TOGGLES.len() + 1) as f32 * TOG_H + GAP;
            card(&mut pm, y_act, ACTS.len() as f32 * ACT_H);
            card(&mut pm, y_tog, (TOGGLES.len() + 1) as f32 * TOG_H);
            card(&mut pm, y_fold, FOLDERS.len() as f32 * FOLD_H);
            // The theme row: its label, and the track the three segments lie on.
            let y_theme = y_tog + TOGGLES.len() as f32 * TOG_H;
            labels.push(("Theme", P + 12.0, y_theme + (TOG_H - th(Font::Body)) / 2.0, Font::Body, soft()));
            fill_rrect(&mut pm, u(W - P - 12.0 - THEMES.len() as f32 * 56.0 - 2.0), u(y_theme + 5.0), (THEMES.len() as f32 * 56.0 + 4.0) * s, (TOG_H - 10.0) * s, 8.0 * s, layer(), la(18));
            for i in 1..ACTS.len() {
                fill_rect(&mut pm, u(P + 52.0), u(y_act + i as f32 * ACT_H).round(), (W - 2.0 * P - 52.0) * s, 1.0, layer(), la(16));
            }
            for i in 1..=TOGGLES.len() {
                fill_rect(&mut pm, u(P + 12.0), u(y_tog + i as f32 * TOG_H).round(), (W - 2.0 * P - 24.0) * s, 1.0, layer(), la(16));
            }
            for i in 1..FOLDERS.len() {
                fill_rect(&mut pm, u(P + 52.0), u(y_fold + i as f32 * FOLD_H).round(), (W - 2.0 * P - 52.0) * s, 1.0, layer(), la(16));
            }

            for (item, r) in &items {
                let [x, y, w, h] = *r;
                let hot = hover == Some(*item);
                if hot && matches!(item, Item::Act(_) | Item::Toggle(_) | Item::Folder(_)) {
                    fill_rrect(&mut pm, u(x + 2.0), u(y + 2.0), (w - 4.0) * s, (h - 4.0) * s, 8.0 * s, layer(), la(20));
                }
                match item {
                    Item::Act(i) => {
                        let (_, _, icon, tint) = ACTS[*i];
                        let (title, sub) = (act_text[*i].0.as_str(), act_text[*i].1.as_str());
                        fill_rrect(&mut pm, u(x + 10.0), u(y + 11.0), 32.0 * s, 32.0 * s, 8.0 * s, tint, 46);
                        stroke_rrect(&mut pm, u(x + 10.0), u(y + 11.0), 32.0 * s, 32.0 * s, 8.0 * s, 1.0, tint, 60);
                        draw_icon(&mut pm, icon, u(x + 26.0), u(y + 27.0), 18.0 * s, tint);
                        labels.push((title, x + 52.0, y + 9.0, Font::Strong, ink()));
                        labels.push((sub, x + 52.0, y + 29.0, Font::Small, if hot { muted_hot() } else { muted() }));
                    }
                    Item::Key(i) => {
                        // The shortcut as a quiet chip; a click on it waits for new keys.
                        let waiting = capturing() == Some(*i);
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 5.0 * s, layer(), la(if hot || waiting { 36 } else { 16 }));
                        if waiting {
                            stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 5.0 * s, 1.0, ACCENT, 255);
                        }
                        labels.push((keys[*i].as_str(), x + 7.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if waiting || hot { ink() } else { muted() }));
                    }
                    Item::Install => {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, ACCENT, if hot { 120 } else { 80 });
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, 0x97c0ff, 90);
                        let lw_ = tw("Install", Font::Small);
                        let cx = x + (w - (16.0 + 6.0 + lw_)) / 2.0;
                        draw_icon(&mut pm, Icon::Install, u(cx + 8.0), u(y + h / 2.0), 16.0 * s, ink());
                        labels.push(("Install", cx + 22.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                    }
                    Item::Uninstall => {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(if hot { 36 } else { 18 }));
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(20));
                        let lw_ = tw("Uninstall", Font::Small);
                        let cx = x + (w - (16.0 + 6.0 + lw_)) / 2.0;
                        draw_icon(&mut pm, Icon::Trash, u(cx + 8.0), u(y + h / 2.0), 16.0 * s, muted());
                        labels.push(("Uninstall", cx + 22.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                    }
                    Item::Theme(i) => {
                        // The theme in use is a raised segment in the accent colour.
                        let on = theme() as usize == *i;
                        if on {
                            fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, ACCENT, 255);
                        } else if hot {
                            fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, layer(), la(26));
                        }
                        labels.push((THEMES[*i], x + (w - tw(THEMES[*i], Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if on { 0xffffff } else { soft() }));
                    }
                    Item::Toggle(i) => {
                        labels.push((TOGGLES[*i], x + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, soft()));
                        let (sw, sh) = (36.0, 20.0);
                        let (sx, sy) = (x + w - 12.0 - sw, y + (h - sh) / 2.0);
                        if on[*i] {
                            fill_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, ACCENT, 255);
                            fill_circle(&mut pm, u(sx + sw - 10.0), u(sy + 10.0), 6.5 * s, 0xffffff, 255);
                        } else {
                            fill_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, layer(), la(30));
                            stroke_rrect(&mut pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, 1.0, layer(), la(36));
                            fill_circle(&mut pm, u(sx + 10.0), u(sy + 10.0), 6.0 * s, muted(), 255);
                        }
                    }
                    Item::Folder(i) => {
                        let (title, icon) = FOLDERS[*i];
                        draw_icon(&mut pm, icon, u(x + 26.0), u(y + h / 2.0), 18.0 * s, muted());
                        labels.push((title, x + 52.0, y + 7.0, Font::Body, soft()));
                        labels.push((paths[*i].as_str(), x + 52.0, y + 26.0, Font::Small, if hot { muted_hot() } else { muted() }));
                    }
                    Item::Change(_) => {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, layer(), la(if hot { 36 } else { 18 }));
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, 1.0, layer(), la(22));
                        labels.push(("Change", x + (w - tw("Change", Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                    }
                    Item::Quit => {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(if hot { 36 } else { 18 }));
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(20));
                        let lw_ = tw("Quit", Font::Small);
                        let cx = x + (w - (16.0 + 6.0 + lw_)) / 2.0;
                        draw_icon(&mut pm, Icon::Power, u(cx + 8.0), u(y + h / 2.0), 16.0 * s, muted());
                        labels.push(("Quit", cx + 22.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                    }
                }
            }
        }
        let o = M * s;
        for (t, x, y, font, rgb) in labels {
            text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, t, font, rgb, 255, s);
        }
        if !self.hwnd.is_null() {
            self.layer.present(self.hwnd, self.x, self.y, 255);
        }
    }
}
