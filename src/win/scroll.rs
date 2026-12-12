//! Scrolling capture: a picture of a whole page that does not fit on the screen.
//!
//! The chosen area is photographed, the window under it is scrolled down with the mouse wheel,
//! and it is photographed again. Each new picture is lined up with the one before by finding
//! how far the content moved, and only the new rows are added at the bottom. It ends when the
//! page stops moving, when Esc is pressed, or at a generous height limit.
//!
//! "By hand" leaves the scrolling to the user (the wheel, the scroll bar, the keys): the area is
//! photographed over and over and what passes is joined (ui/hand.rs), until a click or Enter;
//! Esc cancels. A small control beside the area shows how tall the picture has become.
//!
//! What stays in place while the page moves is dealt with as on the Mac (the matching is the
//! shared code in ui/stitch.rs): a bar at the bottom is kept back and added once at the end, a
//! sidebar shows once at the top, and neither stops the pictures from lining up.

use crate::capture::capture_rect;
use crate::output::{self, Image};
use crate::ui::stitch::settled;
use std::mem::{size_of, zeroed};
use crate::ui::hand::{self, Clicks, End, Joiner, Keys, Pass, Says, Step};
use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_SCROLL_DONE: u32 = WM_APP + 3;
/// The tallest picture, in pixels at 100 % scaling (it grows with the display scaling, as the
/// Mac's limit is in points): about sixty screens of page.
const MAX_HEIGHT: f64 = 60_000.0;
/// And never more than this much picture in memory, however wide the area is.
const MAX_BYTES: usize = 600_000_000;
const MAX_STEPS: usize = 400;

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The finished capture, waiting for the main thread.
static RESULT: std::sync::Mutex<Option<Done>> = std::sync::Mutex::new(None);
/// Whether the last capture ended at the height limit instead of at the end of the page.
static CUT: AtomicBool = AtomicBool::new(false);
/// Whether the user stopped it (Esc, the mouse moved, a click).
static STOPPED: AtomicBool = AtomicBool::new(false);
/// Whether it stopped before the end because a step could not be lined up with the last one
/// (a page that changes as it scrolls), or after the most steps.
static PART: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// What the capture thread hands back: the picture, and the same packed as a PNG.
struct Done {
    img: Image,
    png: Option<Vec<u8>>,
}

/// Starts a scrolling capture of the rectangle (screen coordinates).
pub fn start(l: i32, t: i32, r: i32, b: i32) {
    let (w, h) = (r - l, b - t);
    if w < 60 || h < 120 {
        crate::notify("Skyshot", "Select a taller area of the page to scroll through.");
        return;
    }
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    CUT.store(false, Ordering::SeqCst);
    PART.store(false, Ordering::SeqCst);
    STOPPED.store(false, Ordering::SeqCst);
    crate::notify("Scrolling down the page", "Move the mouse, click or press Esc to stop here.");
    let tray = crate::tray_hwnd() as isize;
    let scale = crate::scale_at(l + w / 2, t + h / 2);
    std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        // (packed as a PNG once, here on the capture's own thread: the clipboard and the file
        // share it)
        let done = run(l, t, w, h, scale).map(|img| {
            log(&format!("scroll: {} x {} px captured in {:.1} s", img.w, img.h, t0.elapsed().as_secs_f64()));
            let png = output::encode_png(&img);
            Done { img, png }
        });
        log(&format!("scroll: done in {:.1} s", t0.elapsed().as_secs_f64()));
        // (the picture waits here; the message only wakes the main thread, it carries nothing)
        *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = done;
        unsafe {
            PostMessageW(tray as HWND, WM_SCROLL_DONE, 0, 0);
        }
    });
}

/// The capture thread is done (`ptr` carries the picture, or 0): copy it, save it, say so.
pub fn finished() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        // (not one of ours: a stray message)
        return;
    }
    // (scrolled by hand: its control and its watch on the mouse and the keys go first)
    let by_hand = hand_close();
    let done = RESULT.lock().unwrap_or_else(|e| e.into_inner()).take();
    if by_hand && HAND_END.load(Ordering::SeqCst) == 2 {
        // (Esc: nothing is kept, and nothing is said)
        return;
    }
    let Some(Done { img, png }) = done else {
        crate::notify("Skyshot", "The page could not be captured.");
        return;
    };
    let copied = output::copy_with_png(crate::tray_hwnd(), &img, png.as_deref());
    if copied {
        crate::config::count(crate::config::Counted::Page);
        if let Some(p) = png.as_deref() {
            crate::history::add_image(&img, p, None);
            super::clip::share_picture(p.to_vec());
        }
    }
    let Some(path) = output::target(false, "Screenshot", "png", 0) else {
        // (the save dialog was cancelled: the page is still on the clipboard, if it got there)
        if copied {
            super::thumb::show("Page copied", img);
        }
        return;
    };
    // (written whole or not at all: a picture that is replaced survives a full disk)
    let ok = png.map(|d| crate::config::write_safely(&path, &d)).unwrap_or(false);
    if ok {
        // (a page cut at the height limit, or stopped early, says so: else it looks like a
        // fault. Short, to fit the card's strip.)
        let part = PART.swap(false, Ordering::SeqCst);
        let cut = CUT.swap(false, Ordering::SeqCst);
        let stopped = STOPPED.swap(false, Ordering::SeqCst);
        let title = if cut || stopped || part { "Part saved" } else { "Page saved" };
        // (the card in the corner, as after any capture: the page, and what to do with it next)
        super::thumb::show(title, img);
    } else {
        crate::notify("Skyshot", if copied { "The page was copied, but could not be saved." } else { "The page could not be saved." });
    }
}

/// `SKYSHOT_LOG=file` appends what each step of a scrolling capture did.
fn log(line: &str) {
    if let Some(f) = std::env::var_os("SKYSHOT_LOG") {
        use std::io::Write;
        if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let _ = writeln!(out, "{line}");
        }
    }
}

fn wheel(notches: i32) {
    unsafe {
        let mut input: INPUT = zeroed();
        input.r#type = INPUT_MOUSE;
        input.Anonymous.mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: (-120 * notches) as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 };
        SendInput(1, &input, size_of::<INPUT>() as i32);
    }
}

fn esc_down() -> bool {
    unsafe { GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000 != 0 }
}

/// Whether the user wants it to stop: Esc, a mouse button, or the pointer moved away from where
/// the capture put it (in the middle of the area) by more than `ui::stitch::STOP_MOVE` units:
/// a hand resting on the mouse that twitches it a little does not stop it (it did at 6 pixels).
fn user_stops(cx: i32, cy: i32) -> Option<&'static str> {
    if esc_down() {
        return Some("Esc");
    }
    unsafe {
        let down = |k: u16| GetAsyncKeyState(k as i32) as u16 & 0x8000 != 0;
        if down(VK_LBUTTON) || down(VK_RBUTTON) || down(VK_MBUTTON) {
            return Some("a click");
        }
        let mut p: windows_sys::Win32::Foundation::POINT = std::mem::zeroed();
        let far = (crate::ui::stitch::STOP_MOVE * crate::scale_at(cx, cy)).round() as i32;
        if windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) != 0 && ((p.x - cx).abs() > far || (p.y - cy).abs() > far) {
            return Some("the mouse moved");
        }
    }
    None
}

/// Scrolls the page down by so many notches of the wheel and returns its picture once it has
/// come to rest.
fn step(l: i32, t: i32, w: i32, h: i32, notches: i32) -> Option<Vec<u8>> {
    // The wheel goes to the window under the pointer, so the pointer is put back over the page
    // every time.
    unsafe {
        SetCursorPos(l + w / 2, t + h / 2);
    }
    wheel(notches);
    // Smooth scrolling has settled when two pictures in a row are (all but) the same.
    // (only a few looks: a page with something that never stops moving, a spinner or a film,
    // must not hold every step up)
    std::thread::sleep(Duration::from_millis(150));
    let mut cur = capture_rect(l, t, w, h, false)?.px;
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(60));
        let again = capture_rect(l, t, w, h, false)?.px;
        let done = settled(&again, &cur, w as usize);
        cur = again;
        if done {
            break;
        }
    }
    Some(cur)
}

fn run(l: i32, t: i32, w: i32, h: i32, scale: f32) -> Option<Image> {
    let (wu, hu) = (w as usize, h as usize);
    let row = wu * 4;
    // Let the overlay leave the screen, then park the pointer over the page: the wheel goes to
    // the window under it.
    std::thread::sleep(Duration::from_millis(300));
    unsafe {
        SetCursorPos(l + w / 2, t + h / 2);
    }
    std::thread::sleep(Duration::from_millis(120));

    let max_rows = ((MAX_HEIGHT * scale as f64) as usize).min(MAX_BYTES / row);
    // The pictures are joined by the code that joins them when the page is scrolled by hand
    // (ui/hand.rs `Joiner`): the bottom edge of the area (a window's rounded corners, a bar
    // that stays at the bottom) is kept back while the page moves and added once, at the very
    // end; what stands still at the sides shows once, at the top.
    let mut join = Joiner::new(capture_rect(l, t, w, h, false)?.px, wu, hu, scale, max_rows, false);

    // How far one notch of the wheel moves this page is not known beforehand (it differs from
    // program to program). The first step is a single notch and is measured; after that each
    // step takes as many notches as make about two thirds of the area: few pictures, and two
    // in a row still overlap enough to be lined up.
    let mut notches = 1;
    let mut per_notch = 100.0 * scale as f64;

    for i in 0..=MAX_STEPS {
        if i == MAX_STEPS {
            log("scroll: the most steps were taken: stopped");
            PART.store(true, Ordering::SeqCst);
            break;
        }
        // (the first look comes after the pointer was put in place)
        if let Some(why) = user_stops(l + w / 2, t + h / 2) {
            log(&format!("scroll: stopped by {why}"));
            STOPPED.store(true, Ordering::SeqCst);
            break;
        }
        // (room is kept for one more strip and the bottom edge: the limit is the whole picture's)
        if i > 0 && join.rows().0 + hu >= max_rows {
            log("scroll: stopped at the height limit");
            CUT.store(true, Ordering::SeqCst);
            break;
        }
        let t_step = std::time::Instant::now();
        let mut cur = step(l, t, w, h, notches)?;
        if join.same(&cur) {
            // Nothing moved. Before calling it the end of the page, try once more: the pointer
            // may have been moved off the page in the meantime.
            cur = step(l, t, w, h, notches)?;
            if join.same(&cur) {
                log("scroll: nothing moved twice: the end of the page");
                break;
            }
        }
        let near = (per_notch * notches as f64).round() as usize;
        let moved = match join.push(cur, Some(near)) {
            Step::Added(d) => Some(d),
            _ => None,
        };
        let (_, bottom) = join.rows();
        log(&format!(
            "scroll: {notches} notch(es), picture {wu}x{hu}, bottom {bottom} px, expected {near} px, content moved {moved:?} px ({:.0} ms)",
            t_step.elapsed().as_secs_f64() * 1000.0
        ));
        let Some(d) = moved else {
            log("scroll: this step could not be lined up with the last one: stopped");
            PART.store(true, Ordering::SeqCst);
            break;
        };
        let ((left, right), steady) = join.sides();
        log(&format!("scroll: still sides {left} and {right} px (settled at {} and {})", steady.0, steady.1));
        // (a step cut short by the end of the page says nothing about the wheel)
        if d as f64 >= per_notch * notches as f64 * 0.6 || i == 0 {
            per_notch = d as f64 / notches as f64;
        }
        notches = (((hu - bottom) as f64 * 0.66 / per_notch).floor() as i32).clamp(1, 40);
    }
    let (px, rows) = join.finish();
    Some(Image { w: w as u32, h: rows as u32, px })
}

// ------------------------------------------------------------------ scrolled by hand

/// How scrolling by hand is to end: 0 while it runs, 1 done (a click, Enter), 2 cancelled (Esc).
static HAND_END: AtomicU8 = AtomicU8::new(0);
/// How tall the joined picture is so far, for the control.
static HAND_ROWS: AtomicUsize = AtomicUsize::new(0);
/// What the joining said last: 0 lined up, 1 not lined up, 2 at the height limit.
static HAND_STATE: AtomicU8 = AtomicU8::new(0);
/// Marks what this program itself sends to the mouse, so that its own watch lets it through.
const OURS: usize = 0x534b_5948;
const T_HAND: usize = 1;

/// The control beside the area and the watch on the mouse and the keys, on the main thread.
struct Hand {
    pane: super::count::Pane,
    pos: (i32, i32),
    scale: f32,
    since: Instant,
    drawn: Option<(Says, bool)>,
    lost_since: Option<Instant>,
    ended: Option<Instant>,
    mouse: HHOOK,
    keys: HHOOK,
    clicks: Clicks,
    kb: Keys,
}

thread_local! {
    static HAND: RefCell<Option<Hand>> = const { RefCell::new(None) };
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

/// Starts a whole page scrolled by the user, of the rectangle (screen coordinates).
pub fn start_hand(l: i32, t: i32, r: i32, b: i32) {
    let (w, h) = (r - l, b - t);
    if w < 60 || h < 120 {
        crate::notify("Skyshot", "Select a taller area of the page to scroll through.");
        return;
    }
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    for flag in [&CUT, &PART, &STOPPED] {
        flag.store(false, Ordering::SeqCst);
    }
    HAND_END.store(0, Ordering::SeqCst);
    HAND_STATE.store(0, Ordering::SeqCst);
    HAND_ROWS.store(h as usize, Ordering::SeqCst);
    let scale = crate::scale_at(l + w / 2, t + h / 2);
    unsafe {
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        let rc = windows_sys::Win32::Foundation::RECT { left: l, top: t, right: r, bottom: b };
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        let (ww, wh) = hand::size(scale);
        let (x, y, _) = hand::place((l, t, r, b), (m.left, m.top, m.right, m.bottom), ww, wh);
        // (the mouse goes through the control: the wheel over it still scrolls the page, and
        // a click on Done is a click anywhere)
        let pane = super::count::Pane::new(true);
        let hinst = GetModuleHandleW(null_mut());
        let hand = Hand {
            mouse: SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), hinst, 0),
            keys: SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), hinst, 0),
            pos: (x, y),
            scale,
            since: crate::ui::anim::now(),
            drawn: None,
            lost_since: None,
            ended: None,
            clicks: Clicks::default(),
            // (the Enter or the click that chose "By hand" may still be down)
            kb: Keys::new(key_down(VK_RETURN), key_down(VK_ESCAPE)),
            pane,
        };
        let hwnd = hand.pane.hwnd;
        HAND.with(|c| *c.borrow_mut() = Some(hand));
        if !hwnd.is_null() {
            SetTimer(hwnd, T_HAND, 8, Some(hand_tick));
        }
        hand_frame();
    }
    let tray = crate::tray_hwnd() as isize;
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let done = run_hand(l, t, w, h, scale).map(|img| {
            log(&format!("scroll by hand: {} x {} px in {:.1} s", img.w, img.h, t0.elapsed().as_secs_f64()));
            let png = output::encode_png(&img);
            Done { img, png }
        });
        *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = done;
        unsafe {
            PostMessageW(tray as HWND, WM_SCROLL_DONE, 0, 0);
        }
    });
}

/// Photographs the area while the user scrolls the page and joins what passes, until it is
/// ended. None: cancelled, or the screen could not be photographed.
fn run_hand(l: i32, t: i32, w: i32, h: i32, scale: f32) -> Option<Image> {
    let (wu, hu) = (w as usize, h as usize);
    // Let the overlay leave the screen. (The pointer stays where the user has it.)
    std::thread::sleep(Duration::from_millis(300));
    let first = capture_rect(l, t, w, h, false)?.px;
    let max_rows = ((MAX_HEIGHT * scale as f64) as usize).min(MAX_BYTES / (wu * 4));
    let mut join = Joiner::new(first, wu, hu, scale, max_rows, true);
    HAND_ROWS.store(join.height(), Ordering::SeqCst);
    loop {
        let end = HAND_END.load(Ordering::SeqCst);
        if end == 2 {
            log("scroll by hand: cancelled");
            return None;
        }
        // (ended: the page as it stands now is looked at once more)
        let t0 = Instant::now();
        let step = join.push(capture_rect(l, t, w, h, false)?.px, None);
        HAND_ROWS.store(join.height(), Ordering::SeqCst);
        HAND_STATE.store(if join.full() { 2 } else { join.lost() as u8 }, Ordering::SeqCst);
        if let Step::Added(d) = step {
            log(&format!("scroll by hand: {d} rows more, {} px ({:.0} ms)", join.height(), t0.elapsed().as_secs_f64() * 1000.0));
        }
        if end == 1 {
            break;
        }
        // (about thirty looks a second: the page may be flung, and two in a row must overlap)
        std::thread::sleep(Duration::from_millis(30).saturating_sub(t0.elapsed()).max(Duration::from_millis(4)));
    }
    // (at the height limit, or ended where the page could not be lined up: a part)
    CUT.store(join.full(), Ordering::SeqCst);
    PART.store(join.lost(), Ordering::SeqCst);
    let (px, rows) = join.finish();
    Some(Image { w: w as u32, h: rows as u32, px })
}

/// Ends scrolling by hand (once).
fn hand_end(end: End) {
    let _ = HAND_END.compare_exchange(0, if end == End::Done { 1 } else { 2 }, Ordering::SeqCst, Ordering::SeqCst);
}

/// One frame of the control: what it says now, whether Done is pointed at, and its way in.
fn hand_frame() {
    HAND.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return };
        let Some(hd) = g.as_mut() else { return };
        let end = HAND_END.load(Ordering::SeqCst);
        if end != 0 && hd.ended.is_none() {
            hd.ended = Some(Instant::now());
            // (the click that ended it is over: the mouse is the page's again)
            unsafe {
                UnhookWindowsHookEx(std::mem::replace(&mut hd.mouse, null_mut()));
            }
        }
        // (and the keys, once the Enter or Esc that ended it has had time to be let go: its
        // release is kept from the page too)
        if !hd.keys.is_null() && hd.ended.map(|e| e.elapsed().as_millis() > 400).unwrap_or(false) {
            unsafe {
                UnhookWindowsHookEx(std::mem::replace(&mut hd.keys, null_mut()));
            }
        }
        if end == 2 {
            hd.pane.hide();
            return;
        }
        // (not lined up for a moment is nothing: the page is on its way)
        let lost = HAND_STATE.load(Ordering::SeqCst) == 1;
        if !lost {
            hd.lost_since = None;
        } else if hd.lost_since.is_none() {
            hd.lost_since = Some(Instant::now());
        }
        let says = if end == 1 {
            Says::Saving
        } else if HAND_STATE.load(Ordering::SeqCst) == 2 {
            Says::Full
        } else if hd.lost_since.map(|s| s.elapsed().as_secs_f32() > 0.7).unwrap_or(false) {
            Says::Lost
        } else {
            Says::Height(HAND_ROWS.load(Ordering::SeqCst))
        };
        let (s, (ww, wh)) = (hd.scale, hand::size(hd.scale));
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
        }
        let hover = end == 0 && hand::on_done(pt.x - hd.pos.0, pt.y - hd.pos.1, s);
        let age = crate::ui::anim::since(hd.since).as_secs_f32();
        let arriving = age < hand::ARRIVE + 0.05;
        if hd.drawn == Some((says, hover)) && !arriving {
            return;
        }
        let fresh = hd.drawn != Some((says, hover));
        hd.drawn = Some((says, hover));
        let (alpha, dy) = hand::arrive(age, s, crate::ui::anim::reduced());
        hd.pane.show(hd.pos.0, hd.pos.1 + dy, ww, wh, alpha, |buf| {
            // (on its way in only its place and its strength change)
            if fresh {
                hand::render(buf, ww, wh, s, says, hover);
            }
        });
    });
}

unsafe extern "system" fn hand_tick(_: HWND, _: u32, _: usize, _: u32) {
    hand_frame();
}

/// Scrolling by hand is over: the control and the watch go. Whether there was one.
fn hand_close() -> bool {
    let Some(hd) = HAND.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return false };
    unsafe {
        for hook in [hd.mouse, hd.keys] {
            if !hook.is_null() {
                UnhookWindowsHookEx(hook);
            }
        }
        if !hd.pane.hwnd.is_null() {
            KillTimer(hd.pane.hwnd, T_HAND);
        }
    }
    true
}

/// Presses the left button for the page at (px, py) and brings the pointer back to (x, y):
/// a press that was held back turned out to begin a drag.
fn press_at(px: i32, py: i32, x: i32, y: i32) {
    unsafe {
        let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (vw, vh) = (GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2), GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2));
        let at = |x: i32, y: i32, flags: u32| {
            let mut input: INPUT = zeroed();
            input.r#type = INPUT_MOUSE;
            let (dx, dy) = (((x - vx) as i64 * 65535 / (vw - 1) as i64) as i32, ((y - vy) as i64 * 65535 / (vh - 1) as i64) as i32);
            input.Anonymous.mi = MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | flags, time: 0, dwExtraInfo: OURS };
            input
        };
        let inputs = [at(px, py, MOUSEEVENTF_LEFTDOWN), at(x, y, 0)];
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

/// The mouse, seen before the page sees it: a click ends the capture and is kept from the
/// page; a drag and everything else (the wheel, the other buttons) are the page's.
unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && HAND_END.load(Ordering::SeqCst) == 0 {
        let m = &*(lp as *const MSLLHOOKSTRUCT);
        if m.dwExtraInfo != OURS {
            let pass = HAND.with(|c| {
                let mut g = c.try_borrow_mut().ok()?;
                let hd = g.as_mut()?;
                Some(match wp as u32 {
                    WM_LBUTTONDOWN => hd.clicks.down(m.pt.x, m.pt.y),
                    WM_MOUSEMOVE => hd.clicks.moved(m.pt.x, m.pt.y, (5.0 * hd.scale).round() as i32),
                    WM_LBUTTONUP => hd.clicks.up(),
                    _ => Pass::Through,
                })
            });
            match pass {
                Some(Pass::Swallow) => return 1,
                Some(Pass::Finish) => {
                    hand_end(End::Done);
                    return 1;
                }
                Some(Pass::Press(px, py)) => press_at(px, py, m.pt.x, m.pt.y),
                _ => {}
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

/// Enter and Esc, seen before the page sees them (the page keeps the keyboard, so that its
/// keys scroll it): Enter ends the capture, Esc cancels it, and neither reaches the page.
unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        let esc = k.vkCode == VK_ESCAPE as u32;
        if esc || k.vkCode == VK_RETURN as u32 {
            let down = matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let mods = key_down(VK_CONTROL) || key_down(VK_MENU) || key_down(VK_LWIN) || key_down(VK_RWIN);
            let took = HAND.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(|hd| hd.kb.key(esc, down, mods))));
            if let Some((take, end)) = took {
                if let Some(end) = end {
                    hand_end(end);
                }
                if take {
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}
