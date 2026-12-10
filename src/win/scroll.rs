//! Scrolling capture: a picture of a whole page that does not fit on the screen.
//!
//! The chosen area is photographed, the window under it is scrolled down with the mouse wheel,
//! and it is photographed again. Each new picture is lined up with the one before by finding
//! how far the content moved, and only the new rows are added at the bottom. It ends when the
//! page stops moving, when Esc is pressed, or at a generous height limit.
//!
//! What stays in place while the page moves is dealt with as on the Mac (the matching is the
//! shared code in ui/stitch.rs): a bar at the bottom is kept back and added once at the end, a
//! sidebar shows once at the top, and neither stops the pictures from lining up.

use crate::capture::capture_rect;
use crate::output::{self, Image};
use crate::ui::stitch::{clear_leaving_side, paint_sides, row_bands, settled, shift_bands, still_bottom, still_sides};
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SetCursorPos, WM_APP};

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
    let Some(Done { img, png }) = RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() else {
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
        // (a page taller than the limit is cut there: say so, or it looks like a fault)
        let part = PART.swap(false, Ordering::SeqCst);
        let title = if CUT.swap(false, Ordering::SeqCst) {
            "Saved up to the height limit"
        } else if STOPPED.swap(false, Ordering::SeqCst) {
            "Saved up to where you stopped"
        } else if part {
            "Saved part of the page"
        } else if copied {
            "Page saved and copied"
        } else {
            "Page saved"
        };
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

    let mut prev = capture_rect(l, t, w, h, false)?.px;
    let max_rows = ((MAX_HEIGHT * scale as f64) as usize).min(MAX_BYTES / row);
    // The bottom edge of the area (a window's rounded corners, a bar that stays at the bottom)
    // is kept back while the page moves and added once, at the very end. How high it is shows
    // in the first two pictures: the rows at the bottom that did not move.
    let mut bottom = ((24.0 * scale) as usize).min(hu / 4);
    let mut out: Vec<u8> = Vec::new();
    let mut prev_bands = row_bands(&prev, wu, hu);
    // (a scroll bar is at most this wide)
    let gap = (18.0 * scale) as usize;

    // How far one notch of the wheel moves this page is not known beforehand (it differs from
    // program to program). The first step is a single notch and is measured; after that each
    // step takes as many notches as make about two thirds of the area: few pictures, and two
    // in a row still overlap enough to be lined up.
    let mut notches = 1;
    let mut per_notch = 100.0 * scale as f64;
    // How wide the still sides were in the last step, the width they had in most steps, and
    // where the rows of the last step begin.
    let mut sides = (0usize, 0usize);
    let mut steady = (0usize, 0usize);
    let mut seen: (std::collections::HashMap<usize, u32>, std::collections::HashMap<usize, u32>) = Default::default();
    let mut still: (Option<Vec<u8>>, Option<Vec<u8>>) = (None, None);
    let mut last_at = 0usize;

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
        if out.len() / row + hu >= max_rows {
            log("scroll: stopped at the height limit");
            CUT.store(true, Ordering::SeqCst);
            break;
        }
        let t_step = std::time::Instant::now();
        let mut cur = step(l, t, w, h, notches)?;
        if settled(&cur, &prev, wu) {
            // Nothing moved. Before calling it the end of the page, try once more: the pointer
            // may have been moved off the page in the meantime.
            cur = step(l, t, w, h, notches)?;
            if settled(&cur, &prev, wu) {
                log("scroll: nothing moved twice: the end of the page");
                break;
            }
        }
        let cur_bands = row_bands(&cur, wu, hu);
        if i == 0 {
            bottom = bottom.max(still_bottom(&prev_bands, &cur_bands).min(hu / 3));
            out = prev[..(hu - bottom) * row].to_vec();
            last_at = out.len();
        }
        let near = (per_notch * notches as f64).round() as usize;
        let moved = shift_bands(&prev_bands, &cur_bands, bottom, near);
        log(&format!(
            "scroll: {notches} notch(es), picture {wu}x{hu}, bottom {bottom} px, expected {near} px, content moved {moved:?} px ({:.0} ms)",
            t_step.elapsed().as_secs_f64() * 1000.0
        ));
        let Some(d) = moved else {
            log("scroll: this step could not be lined up with the last one: stopped");
            PART.store(true, Ordering::SeqCst);
            break;
        };
        // The last d rows of the new picture (above its bottom edge) are new. What stands
        // still at their sides was already shown at the top: there it is left plain.
        let content = hu - bottom;
        let at = out.len();
        out.extend_from_slice(&cur[(content - d) * row..content * row]);
        let (left, right) = still_sides(&prev, &cur, wu, content, gap);
        paint_sides(&cur, &mut out[at..], wu, content, left, right);
        // A sidebar that only comes to rest after the first steps (it scrolls with the page
        // until it sticks) was caught on its way by the step before, and would show a second
        // time there. Now that it stands still, it is left plain in those rows too.
        if left > sides.0 || right > sides.1 {
            paint_sides(&cur, &mut out[last_at..at], wu, content, left.max(sides.0), right.max(sides.1));
        }
        // And one that stood still and now leaves (pushed up at the end of the page) is not
        // shown again on its way out.
        match &still.0 {
            Some(pic) if left + 2 < steady.0 => clear_leaving_side(pic, &cur, &mut out[at..], wu, content, d, left, steady.0),
            _ => {}
        }
        match &still.1 {
            Some(pic) if right + 2 < steady.1 => clear_leaving_side(pic, &cur, &mut out[at..], wu, content, d, wu - steady.1, wu - right),
            _ => {}
        }
        log(&format!("scroll: still sides {left} and {right} px (settled at {} and {})", steady.0, steady.1));
        // (the width a side had in most steps: here and there a step finds a wider one by
        // chance, where the page beside it was blank)
        for (width, seen, usual) in [(left, &mut seen.0, &mut steady.0), (right, &mut seen.1, &mut steady.1)] {
            if width > 0 {
                *seen.entry(width / 4).or_insert(0u32) += 1;
                let most = seen.iter().max_by_key(|(k, n)| (**n, **k)).map(|(k, _)| *k).unwrap_or(0);
                if most == width / 4 {
                    *usual = width;
                }
            }
        }
        // (the last picture in which each side stood still at its usual width)
        if left > 0 && left + 2 >= steady.0 {
            still.0 = Some(cur.clone());
        }
        if right > 0 && right + 2 >= steady.1 {
            still.1 = Some(cur.clone());
        }
        sides = (left, right);
        last_at = at;
        // (a step cut short by the end of the page says nothing about the wheel)
        if d as f64 >= per_notch * notches as f64 * 0.6 || i == 0 {
            per_notch = d as f64 / notches as f64;
        }
        notches = ((content as f64 * 0.66 / per_notch).floor() as i32).clamp(1, 40);
        prev = cur;
        prev_bands = cur_bands;
    }
    if out.is_empty() {
        out = prev[..(hu - bottom) * row].to_vec();
    }
    out.extend_from_slice(&prev[(hu - bottom) * row..]);
    let total_h = out.len() / row;
    Some(Image { w: w as u32, h: total_h as u32, px: out })
}
