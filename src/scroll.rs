//! Scrolling capture: a picture of a whole page that does not fit on the screen.
//!
//! The chosen area is photographed, the window under it is scrolled down a little with the
//! mouse wheel, and it is photographed again. Each new picture is lined up with the one before
//! by finding how far the content moved, and only the new rows are added at the bottom. It ends
//! when the page stops moving, when Esc is pressed, or at a generous height limit.

use crate::capture::capture_rect;
use crate::output::{self, Image};
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SetCursorPos, WM_APP};

pub const WM_SCROLL_DONE: u32 = WM_APP + 3;
const MAX_HEIGHT: usize = 30_000;
const MAX_STEPS: usize = 120;

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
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
    crate::notify("Scrolling down the page", "Press Esc to stop early.");
    let tray = crate::tray_hwnd() as isize;
    std::thread::spawn(move || {
        let img = run(l, t, w, h);
        let ptr = img.map(|i| Box::into_raw(Box::new(i)) as usize).unwrap_or(0);
        unsafe {
            PostMessageW(tray as HWND, WM_SCROLL_DONE, ptr, 0);
        }
    });
}

/// The capture thread is done (`ptr` carries the picture, or 0): copy it, save it, say so.
pub fn finished(ptr: usize) {
    ACTIVE.store(false, Ordering::SeqCst);
    if ptr == 0 {
        crate::notify("Skyshot", "The page could not be captured.");
        return;
    }
    let img = unsafe { *Box::from_raw(ptr as *mut Image) };
    output::copy_to_clipboard(crate::tray_hwnd(), &img);
    let dir = output::pictures_dir();
    let path = dir.join(output::numbered(&dir, "Screenshot", "png"));
    let ok = output::encode_png(&img).map(|d| std::fs::write(&path, d).is_ok()).unwrap_or(false);
    if ok {
        crate::notify("Page saved and copied", &path.to_string_lossy());
    } else {
        crate::notify("Skyshot", "The page was copied, but could not be saved.");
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

/// One number per row of the picture. The whole width counts except a strip at the right,
/// where a scroll bar would be: it moves differently from the page.
fn row_hashes(px: &[u8], w: usize, h: usize) -> Vec<u64> {
    let (x0, x1) = (0, w - (w / 16).clamp(8, 40).min(w / 2));
    (0..h)
        .map(|y| {
            let row = &px[(y * w + x0) * 4..(y * w + x1) * 4];
            let mut hash = 0xcbf2_9ce4_8422_2325u64;
            for p in row.chunks_exact(4) {
                // (the alpha byte is left out)
                hash = (hash ^ (p[0] as u64 | (p[1] as u64) << 8 | (p[2] as u64) << 16)).wrapping_mul(0x100_0000_01b3);
            }
            hash
        })
        .collect()
}

/// How many rows the content moved up between two pictures, if they line up.
///
/// Row y of the new picture should equal row y + d of the old one. The top fifth is left out
/// (headers that stay in place), and rows that look like their neighbour (blank space) do not
/// count as evidence, so an empty stretch cannot fake a match.
fn shift(a: &[u64], b: &[u64]) -> Option<usize> {
    let h = a.len();
    let y0 = h / 5;
    let mut best: Option<(usize, usize)> = None; // (d, rows of evidence)
    for d in 1..h.saturating_sub(y0 + 16) {
        let (mut same, mut total, mut evidence) = (0usize, 0usize, 0usize);
        for y in y0..h - d {
            total += 1;
            if b[y] == a[y + d] {
                same += 1;
                if y > 0 && b[y] != b[y - 1] {
                    evidence += 1;
                }
            }
        }
        if total >= 16 && same * 100 >= total * 94 && evidence >= 6 && best.map(|(_, e)| evidence > e).unwrap_or(true) {
            best = Some((d, evidence));
        }
    }
    best.map(|(d, _)| d)
}

/// Scrolls the page down a little and returns its picture once it has come to rest.
fn step(l: i32, t: i32, w: i32, h: i32, notches: i32) -> Option<Vec<u8>> {
    // The wheel goes to the window under the pointer, so the pointer is put back over the page
    // every time.
    unsafe {
        SetCursorPos(l + w / 2, t + h / 2);
    }
    wheel(notches);
    // Smooth scrolling has settled when two pictures in a row are the same.
    std::thread::sleep(Duration::from_millis(260));
    let mut cur = capture_rect(l, t, w, h, false)?.px;
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(110));
        let again = capture_rect(l, t, w, h, false)?.px;
        let settled = again == cur;
        cur = again;
        if settled {
            break;
        }
    }
    Some(cur)
}

fn run(l: i32, t: i32, w: i32, h: i32) -> Option<Image> {
    let (wu, hu) = (w as usize, h as usize);
    // Let the overlay leave the screen, then park the pointer over the page: the wheel goes to
    // the window under it.
    std::thread::sleep(Duration::from_millis(300));
    unsafe {
        SetCursorPos(l + w / 2, t + h / 2);
    }
    std::thread::sleep(Duration::from_millis(120));

    let mut prev = capture_rect(l, t, w, h, false)?.px;
    let mut out = prev.clone();
    let notches = if h < 400 { 1 } else if h < 900 { 2 } else { 3 };

    for _ in 0..MAX_STEPS {
        if esc_down() || out.len() / (wu * 4) >= MAX_HEIGHT {
            break;
        }
        let mut cur = step(l, t, w, h, notches)?;
        if cur == prev {
            // Nothing moved. Before calling it the end of the page, try once more: the pointer
            // may have been moved off the page in the meantime.
            cur = step(l, t, w, h, notches)?;
            if cur == prev {
                break;
            }
        }
        let Some(d) = shift(&row_hashes(&prev, wu, hu), &row_hashes(&cur, wu, hu)) else { break };
        // The last d rows of the new picture are new.
        out.extend_from_slice(&cur[(hu - d) * wu * 4..]);
        prev = cur;
    }
    let total_h = out.len() / (wu * 4);
    Some(Image { w: w as u32, h: total_h as u32, px: out })
}
