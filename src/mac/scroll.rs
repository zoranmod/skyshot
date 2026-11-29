//! Scrolling capture on a Mac: a picture of a whole page that does not fit on the screen.
//!
//! The chosen area is photographed, the window under it is scrolled down a little, and it is
//! photographed again. Each new picture is lined up with the one before by finding how far the
//! content moved, and only the new rows are added at the bottom. It ends when the page stops
//! moving, when Esc is pressed, or at a generous height limit. Scrolling another app's window
//! needs the Accessibility permission.

use super::capture::capture_points;
use super::ffi::*;
use crate::output::{self, Image};
use crate::ui::stitch::{row_bands, shift_bands};
use objc2_foundation::NSPoint;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MAX_HEIGHT: usize = 30_000;
const MAX_STEPS: usize = 120;

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Starts a scrolling capture of the rectangle (points on the screen).
pub fn start(x: f64, y: f64, w: f64, h: f64, scale: f64) {
    if w < 60.0 || h < 120.0 {
        crate::notify("Skyshot", "Select a taller area of the page to scroll through.");
        return;
    }
    if !unsafe { AXIsProcessTrusted() } {
        // (macOS shows where to allow it)
        unsafe {
            let key = kAXTrustedCheckOptionPrompt as *const objc2::runtime::AnyObject;
            let yes: objc2::rc::Retained<objc2::runtime::AnyObject> = objc2::msg_send![objc2::class!(NSNumber), numberWithBool: true];
            let opts: objc2::rc::Retained<objc2::runtime::AnyObject> = objc2::msg_send![objc2::class!(NSDictionary), dictionaryWithObject: &*yes, forKey: key];
            AXIsProcessTrustedWithOptions(objc2::rc::Retained::as_ptr(&opts) as Ref);
        }
        // (macOS only puts its question once: after that the settings page is opened here)
        let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").spawn();
        crate::notify("Skyshot needs permission", "Allow it under Accessibility to scroll pages");
        return;
    }
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    output::PNG_SCALE.store((scale * 100.0).round() as u32, Ordering::Relaxed);
    crate::notify("Scrolling down the page", "Press Esc to stop early.");
    std::thread::spawn(move || {
        let img = run(x, y, w, h);
        let ptr = img.map(|i| Box::into_raw(Box::new(i)) as usize).unwrap_or(0);
        super::scroll_done(ptr);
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
    output::copy_to_clipboard(&img);
    let dir = output::pictures_dir();
    let path = dir.join(output::numbered(&dir, "Screenshot", "png"));
    let ok = output::encode_png(&img).map(|d| std::fs::write(&path, d).is_ok()).unwrap_or(false);
    if ok {
        crate::notify("Page saved and copied", &path.to_string_lossy());
    } else {
        crate::notify("Skyshot", "The page was copied, but could not be saved.");
    }
}

/// Scrolls the window at (x, y) down by `points`.
fn wheel(x: f64, y: f64, points: i32) {
    unsafe {
        // (in pixels, on one axis; down is negative)
        let e = CGEventCreateScrollWheelEvent(std::ptr::null(), 0, 1, -points);
        if !e.is_null() {
            // The event says where it happens: the system sends it to the window there.
            CGEventSetLocation(e, NSPoint::new(x, y));
            // (posted into the login session: from the hardware's end of the line, a scroll
            // made up by a program is not handed to the window)
            CGEventPost(1, e);
            CFRelease(e);
        }
    }
}

/// Puts the pointer over the page, and tells the system it moved there (a pointer that is
/// only put somewhere does not count as being over that window yet).
fn park(x: f64, y: f64) {
    unsafe {
        CGWarpMouseCursorPosition(NSPoint::new(x, y));
        let e = CGEventCreateMouseEvent(std::ptr::null(), 5 /* mouse moved */, NSPoint::new(x, y), 0);
        if !e.is_null() {
            CGEventPost(1, e);
            CFRelease(e);
        }
    }
}

fn esc_down() -> bool {
    unsafe { CGEventSourceKeyState(0, 53) }
}

/// Scrolls the page down a little and returns its picture once it has come to rest.
fn step(x: f64, y: f64, w: f64, h: f64, by: i32) -> Option<Vec<u8>> {
    // The wheel goes to the window under the pointer, so the pointer is put back over the page
    // every time.
    park(x + w / 2.0, y + h / 2.0);
    wheel(x + w / 2.0, y + h / 2.0, by);
    // Smooth scrolling has settled when two pictures in a row are the same.
    std::thread::sleep(Duration::from_millis(260));
    let mut cur = capture_points(x, y, w, h)?.2;
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(110));
        let again = capture_points(x, y, w, h)?.2;
        let settled = again == cur;
        cur = again;
        if settled {
            break;
        }
    }
    Some(cur)
}

fn run(x: f64, y: f64, w: f64, h: f64) -> Option<Image> {
    // Let the overlay leave the screen, then park the pointer over the page: the wheel goes to
    // the window under it.
    std::thread::sleep(Duration::from_millis(300));
    park(x + w / 2.0, y + h / 2.0);
    std::thread::sleep(Duration::from_millis(120));

    let (pw, ph, mut prev) = capture_points(x, y, w, h)?;
    let (wu, hu) = (pw as usize, ph as usize);
    // The bottom edge of the area (a window's rounded corners, a bar that stays at the bottom)
    // is kept back while the page moves and added once, at the very end.
    let scale = pw as f64 / w;
    let m = (((24.0 * scale) as usize).min(hu / 4)) * wu * 4;
    let mut out = prev[..prev.len() - m].to_vec();
    // (a third of the area at a time, so two pictures in a row always overlap well)
    let by = ((h / 3.0) as i32).clamp(60, 360);

    for _ in 0..MAX_STEPS {
        if esc_down() || out.len() / (wu * 4) >= MAX_HEIGHT {
            break;
        }
        let mut cur = step(x, y, w, h, by)?;
        if cur.len() != prev.len() {
            break;
        }
        if cur == prev {
            // Nothing moved. Before calling it the end of the page, try once more: the pointer
            // may have been moved off the page in the meantime.
            cur = step(x, y, w, h, by)?;
            if cur == prev {
                super::log("scroll: nothing moved twice: the end of the page");
                break;
            }
        }
        let moved = shift_bands(&row_bands(&prev, wu, hu), &row_bands(&cur, wu, hu));
        super::log(&format!("scroll: step by {by} pt, picture {wu}x{hu}, content moved {moved:?} px"));
        if moved.is_none() && std::env::var_os("SKYSHOT_LOG").is_some() {
            // (the two pictures that would not line up, for looking into it)
            for (name, px) in [("scroll-a.png", &prev), ("scroll-b.png", &cur)] {
                let img = Image { w: pw as u32, h: ph as u32, px: px.clone() };
                let _ = std::fs::write(output::pictures_dir().join(name), output::encode_png(&img).unwrap_or_default());
            }
        }
        let Some(d) = moved else { break };
        // The last d rows of the new picture (above its bottom edge) are new.
        out.extend_from_slice(&cur[(hu - d) * wu * 4 - m..cur.len() - m]);
        prev = cur;
    }
    out.extend_from_slice(&prev[prev.len() - m..]);
    let total_h = out.len() / (wu * 4);
    Some(Image { w: pw as u32, h: total_h as u32, px: out })
}
