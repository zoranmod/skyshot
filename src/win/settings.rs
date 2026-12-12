//! The Settings window on Windows. What it shows is the shared ui/settings.rs; what its rows
//! do is what the tray panel's rows did (flyout.rs). Here: the window, the mouse and keys, and
//! its motion: it fades in, switches slide, the highlight under the pointer fades, and a
//! tab's content slides in over the old one.

use super::flyout;
use crate::glass::{self, Layer};
use crate::ui::anim;
use crate::ui::panel::{capturing, Item as PItem};
use crate::ui::settings::{draw, items, switches, Item, View, DEVICES_TAB, H, HEAD, LINKS, M, TABS, W};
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;
/// The frames of whatever is moving.
const T_FRAME: usize = 1;
/// A slow look at what may have changed outside (devices, an update check).
const T_WATCH: usize = 2;

struct Win {
    hwnd: HWND,
    layer: Layer,
    bd: Option<Pixmap>,
    s: f32,
    x: i32,
    y: i32,
    view: View,
    tracking: bool,
    last: Instant,
    /// How far the window has faded in, 0 to 1.
    shown: f32,
    /// The picture before the tab changed, and how far the new one has come over it.
    old: Option<Vec<u8>>,
    cross: f32,
    ticking: bool,
    /// The slider for the number of history entries is being dragged.
    sliding: bool,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    /// The tab the window was on when it was last closed.
    static LAST_TAB: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn knob_targets() -> [f32; crate::ui::settings::SWITCHES] {
    switches().map(|on| if on { 1.0 } else { 0.0 })
}

impl Win {
    /// Moves what is moving by the time since the last frame, draws, and shows. Asks for
    /// frames while anything still moves.
    fn render(&mut self) {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let mut moving = false;
        for (k, t) in self.view.knobs.iter_mut().zip(knob_targets()) {
            moving |= anim::approach(k, t, dt, 0.14);
        }
        moving |= anim::approach(&mut self.view.hover_a, 1.0, dt, 0.09);
        moving |= anim::approach(&mut self.shown, 1.0, dt, 0.16);
        moving |= anim::approach(&mut self.cross, 1.0, dt, 0.18);
        self.view.slide = 10.0 * (1.0 - anim::ease_out(self.cross));
        // The panel glides to the tab's own height (fast at first, settling at the end).
        let want = crate::ui::settings::tab_height(&self.view, self.s);
        if self.view.height <= 0.0 || anim::reduced() {
            self.view.height = want;
        } else if (self.view.height - want).abs() > 0.5 {
            self.view.height += (want - self.view.height) * (dt * 16.0).min(1.0);
            moving = true;
        } else {
            self.view.height = want;
        }
        moving |= crate::update::checking();
        let (lw, lh) = (self.layer.w, self.layer.h);
        draw(self.layer.bytes(), lw, lh, self.s, &self.view, self.bd.as_ref());
        // (a small picture of the Appearance or Menu tab is playing)
        moving |= crate::ui::settings::animating();
        if self.cross < 1.0 {
            if let Some(old) = &self.old {
                anim::blend_from(self.layer.bytes(), old, anim::ease_out(self.cross));
            }
        } else {
            self.old = None;
        }
        // (it rises a little as it fades in)
        let a = anim::ease_out(self.shown);
        let rise = ((1.0 - a) * 10.0 * self.s) as i32;
        self.layer.present(self.hwnd, self.x, self.y + rise, (a * 255.0) as u8);
        unsafe {
            if moving && !self.ticking {
                SetTimer(self.hwnd, T_FRAME, 15, None);
                self.ticking = true;
            } else if !moving && self.ticking {
                KillTimer(self.hwnd, T_FRAME);
                self.ticking = false;
            }
        }
    }

    fn item_at(&self, mx: i32, my: i32) -> Option<Item> {
        let (x, y) = (mx as f32 / self.s - M, my as f32 / self.s - M);
        // (the content may still be sliding: its items are where they will be)
        let mut v = self.view.clone();
        v.slide = 0.0;
        items(&v, self.s).into_iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| i)
    }

    fn go(&mut self, tab: usize) {
        if tab == self.view.tab {
            return;
        }
        // (what Tab had reached belongs to the tab that goes)
        self.view.focus = None;
        // (the picture as it is now stays under the new tab while that comes in)
        self.old = Some(self.layer.bytes().to_vec());
        self.cross = 0.0;
        self.view.tab = tab;
        self.view.hover = None;
        self.render();
    }
}

pub fn is_open() -> bool {
    WIN.with(|w| w.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// Opens the window in the middle of the screen the pointer is on, on `tab` (or the one it
/// was last on). Open already, it comes to the front.
pub fn open(tab: Option<usize>) {
    if is_open() {
        WIN.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(w) = g.as_mut() {
                    unsafe {
                        SetForegroundWindow(w.hwnd);
                    }
                    if let Some(t) = tab {
                        w.go(t);
                    }
                }
            }
        });
        return;
    }
    unsafe {
        // (less motion, when Windows is set so)
        let mut on: i32 = 1;
        SystemParametersInfoW(0x1042 /* SPI_GETCLIENTAREAANIMATION */, 0, &mut on as *mut i32 as *mut _, 0);
        anim::set_reduced(on == 0);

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
        let class = wide("SkyshotSettings");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.hIcon = LoadIconW(hinst, 1 as *const u16);
            RegisterClassW(&wc);
        });
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, class.as_ptr(), wide("Skyshot Settings").as_ptr(), WS_POPUP, x, y, ww, wh, null_mut(), null_mut(), hinst, null_mut());
        let Some(layer) = (if hwnd.is_null() { None } else { Layer::new(ww, wh) }) else { return };
        let tab = tab.unwrap_or_else(|| LAST_TAB.with(|t| t.get())).min(TABS.len() - 1);
        let view = View { tab, hover: None, hover_a: 1.0, knobs: knob_targets(), slide: 0.0, height: 0.0, focus: None };
        let mut w = Win { hwnd, layer, bd, s, x, y, view, tracking: false, last: Instant::now(), shown: 0.0, old: None, cross: 1.0, ticking: false, sliding: false };
        w.render();
        WIN.with(|c| *c.borrow_mut() = Some(w));
        SetTimer(hwnd, T_WATCH, 500, None);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

pub fn close() {
    if let Some(w) = WIN.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        LAST_TAB.with(|t| t.set(w.view.tab));
        crate::ui::settings::end_slide();
        crate::ui::settings::pv_reset();
        if capturing().is_some() {
            flyout::end_capture();
        }
        unsafe {
            KillTimer(w.hwnd, T_FRAME);
            KillTimer(w.hwnd, T_WATCH);
            DestroyWindow(w.hwnd);
        }
    }
}

/// Draws the window again, when it is open (something outside changed).
pub fn refresh() {
    WIN.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(w) = g.as_mut() {
                w.render();
            }
        }
    });
}

/// What a click or a key asks for; done after the window's state is let go (a folder picker
/// or the installer may open, and this window must be free to draw meanwhile).
enum Act {
    None,
    Close,
    Tab(usize),
    Do(Item),
    SetKey(config::Hotkey),
    CancelKey,
}

fn perform(act: Act) {
    match act {
        Act::None => {}
        Act::Close => close(),
        Act::Tab(t) => WIN.with(|c| {
            if let Some(w) = c.borrow_mut().as_mut() {
                w.go(t);
            }
        }),
        Act::SetKey(h) => {
            flyout::set_key(h);
            refresh();
        }
        Act::CancelKey => {
            flyout::end_capture();
            refresh();
        }
        Act::Do(item) => {
            match item {
                Item::P(PItem::Install) | Item::P(PItem::Uninstall) => {
                    close();
                    flyout::click(match item {
                        Item::P(p) => p,
                        _ => return,
                    });
                    return;
                }
                Item::P(p) => flyout::click(p),
                Item::Guides => config::update(|c| c.guides = !c.guides),
                Item::DesktopMenu => {
                    config::update(|c| c.desktop_menu = !c.desktop_menu);
                    crate::desktop_menu(config::get().desktop_menu);
                }
                Item::HistoryKeep => crate::ui::settings::toggle_history_keep(),
                Item::Menu(_) | Item::Look(_) | Item::Focus(_) | Item::Far(_) | Item::Count(_) | Item::Grad | Item::Preset(_) => crate::ui::settings::pick_menu(item),
                Item::MenuSw(i) => crate::ui::settings::toggle_menu_switch(i),
                Item::ResetKeys => {
                    flyout::end_capture();
                    // (all together: if another app holds one of the defaults, the shortcuts
                    // that worked come back, and the note says so)
                    let old = config::hotkeys();
                    config::reset_hotkeys();
                    if !crate::register_hotkeys() {
                        for (i, h) in old.iter().enumerate() {
                            config::set_hotkey(i, *h);
                        }
                        // (said as it is: the old ones are back only if Windows took them all)
                        if crate::register_hotkeys() {
                            crate::notify("A default shortcut is taken", "Another app uses one of them. Your shortcuts stay as they were.");
                        } else {
                            crate::notify("A shortcut is taken", "Another app uses one of your shortcuts. Check them in Settings > Shortcuts.");
                        }
                    }
                }
                Item::ShareClip => {
                    config::update(|c| c.share_clip = !c.share_clip);
                    // (off: text from the others is refused here too)
                    crate::sync::take_text(config::get().share_clip);
                }
                Item::SharePictures => {
                    config::update(|c| c.share_pictures = !c.share_pictures);
                    // (off: screenshots from the others are refused here too)
                    crate::sync::take_pictures(config::get().share_pictures);
                }
                Item::SharePins => {
                    config::update(|c| c.share_pins = !c.share_pins);
                    crate::sync::take_pins(config::get().share_pins);
                }
                Item::OpenDevices => super::devices::open(),
                Item::Welcome => {
                    close();
                    super::welcome::open(0);
                    return;
                }
                Item::Link(i) => unsafe {
                    ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(LINKS[i].1).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
                },
                _ => {}
            }
            refresh();
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (mx, my) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    let act = WIN.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return None };
        let w = g.as_mut().filter(|w| w.hwnd == hwnd)?;
        match msg {
            // The slider: pressed anywhere on its track it goes there, and follows the pointer
            // until the button is let go (then the setting is written).
            WM_LBUTTONDOWN if w.item_at(mx, my).map(crate::ui::settings::is_slider).unwrap_or(false) => {
                w.sliding = true;
                SetCapture(hwnd);
                if let Some(i) = w.item_at(mx, my) {
                    crate::ui::settings::slide_start(i, &w.view, w.s, mx as f32 / w.s - M);
                }
                w.render();
                Some(Act::None)
            }
            WM_MOUSEMOVE if w.sliding => {
                crate::ui::settings::slide(&w.view, w.s, mx as f32 / w.s - M);
                w.render();
                Some(Act::None)
            }
            WM_LBUTTONUP if w.sliding => {
                w.sliding = false;
                ReleaseCapture();
                crate::ui::settings::commit_slide();
                w.render();
                Some(Act::None)
            }
            WM_CAPTURECHANGED if w.sliding => {
                w.sliding = false;
                crate::ui::settings::commit_slide();
                w.render();
                Some(Act::None)
            }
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
                    w.view.hover_a = 0.0;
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
                // (the row of a small picture is pointed at, not clicked)
                let hand = w.view.hover.map(|h| !matches!(h, Item::Row(_))).unwrap_or(false);
                SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
                Some(Act::None)
            }
            WM_LBUTTONUP => Some(match w.item_at(mx, my) {
                Some(Item::Close) => Act::Close,
                Some(Item::Tab(t)) => Act::Tab(t),
                Some(i) => Act::Do(i),
                None => Act::None,
            }),
            // Waiting for a shortcut: the first key that is not a modifier, with the modifiers
            // held. Print Screen only ever sends a key-up.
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
            // Esc closes; Ctrl+Tab and the arrows go through the tabs.
            WM_KEYDOWN => match wp as u16 {
                VK_ESCAPE => Some(Act::Close),
                VK_DOWN | VK_TAB if (wp as u16 == VK_DOWN) || GetKeyState(VK_CONTROL as i32) < 0 => Some(Act::Tab((w.view.tab + 1) % TABS.len())),
                VK_UP => Some(Act::Tab((w.view.tab + TABS.len() - 1) % TABS.len())),
                // Tab (Shift+Tab back) goes through the switches, choices and buttons; Space or
                // Enter works the one reached.
                VK_TAB => {
                    w.view.focus = crate::ui::settings::focus_step(&w.view, w.s, GetKeyState(VK_SHIFT as i32) < 0);
                    w.render();
                    Some(Act::None)
                }
                VK_SPACE | VK_RETURN => match w.view.focus {
                    Some(f) => Some(Act::Do(f)),
                    None => Some(Act::None),
                },
                _ => Some(Act::None),
            },
            WM_MOVE => {
                (w.x, w.y) = (mx, my);
                Some(Act::None)
            }
            WM_TIMER => {
                // (the slow look only draws when the devices or an update check may show
                // something new; the frame timer draws what moves)
                if wp == T_FRAME || w.view.tab == DEVICES_TAB || w.view.knobs != knob_targets() {
                    w.render();
                }
                Some(Act::None)
            }
            WM_CLOSE => Some(Act::Close),
            _ => None,
        }
    });
    match act {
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

/// Renders one tab of the window to a PNG without showing it (`skyshot --selftest-settings
/// file.png`; `SKYSHOT_SETTINGS_TAB` picks the tab, 0 to 6).
#[allow(unused_unsafe)]
pub fn selftest(path: &str) {
    let tab: usize = std::env::var("SKYSHOT_SETTINGS_TAB").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut view = View { tab: tab.min(TABS.len() - 1), hover: None, hover_a: 1.0, knobs: knob_targets(), slide: 0.0, height: 0.0, focus: None };
    // (`SKYSHOT_SETTINGS_PV=n t`: the tab's nth small picture, `t` of the way through its
    // play, its row pointed at)
    if let Some((n, t)) = std::env::var("SKYSHOT_SETTINGS_PV").ok().and_then(|v| v.split_once(' ').and_then(|(n, t)| Some((n.parse::<usize>().ok()?, t.parse::<f32>().ok()?)))) {
        if let Some(p) = crate::ui::settings::pvs_of(view.tab).get(n).copied() {
            crate::ui::settings::pv_force(Some((p, t)));
            view.hover = items(&view, 1.0).into_iter().map(|(i, _)| i).find(|i| crate::ui::settings::pv_of(*i) == Some(p));
        }
    }
    unsafe {
        let s = crate::selftest_scale();
        let (ww, wh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((W * s) as i32, (H * s) as i32, (M * s).round() as i32);
        let Some(shot) = crate::selftest_behind(300, 200, ww, wh) else { return };
        let bd = glass::backdrop(&shot.px, ww as usize, wh as usize, m, m, pw, ph);
        let Some(mut layer) = Layer::new(ww, wh) else { return };
        draw(layer.bytes(), ww, wh, s, &view, bd.as_ref());
        // (`SKYSHOT_BENCH=file`: how long a frame takes to draw while a picture plays, on average)
        if let Some(f) = crate::test_env("SKYSHOT_BENCH") {
            let t0 = Instant::now();
            for k in 0..40 {
                if let Some(p) = crate::ui::settings::pvs_of(view.tab).first().copied() {
                    crate::ui::settings::pv_force(Some((p, k as f32 / 40.0)));
                }
                draw(layer.bytes(), ww, wh, s, &view, bd.as_ref());
            }
            let _ = std::fs::write(f, format!("{:.2} ms per frame at scale {s}", t0.elapsed().as_secs_f64() * 1000.0 / 40.0));
        }
        crate::selftest_save(path, &shot.px, layer.bytes(), ww, wh);
    }
}
