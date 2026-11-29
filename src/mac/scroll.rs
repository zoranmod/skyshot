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
use crate::ui::stitch::{row_bands, shift_bands, still_bottom};
use objc2_foundation::NSPoint;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The tallest picture, in points (a Retina screen has two pixels to the point): about sixty
/// screens of page.
const MAX_HEIGHT: f64 = 60_000.0;
const MAX_STEPS: usize = 400;

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the last capture ended at the height limit instead of at the end of the page.
static CUT: AtomicBool = AtomicBool::new(false);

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
        let t0 = std::time::Instant::now();
        let png = run(x, y, w, h).and_then(|img| {
            super::log(&format!("scroll: {} x {} px captured in {:.1} s", img.w, img.h, t0.elapsed().as_secs_f64()));
            output::encode_png(&img)
        });
        super::log(&format!("scroll: done in {:.1} s", t0.elapsed().as_secs_f64()));
        let ptr = png.map(|p| Box::into_raw(Box::new(p)) as usize).unwrap_or(0);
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
    // (packed as a PNG once, on the capture's own thread: the clipboard and the file share it)
    let png = unsafe { *Box::from_raw(ptr as *mut Vec<u8>) };
    let t0 = std::time::Instant::now();
    output::copy_png(&png);
    super::log(&format!("scroll: {} MB on the clipboard in {:.0} ms", png.len() / 1_000_000, t0.elapsed().as_secs_f64() * 1000.0));
    let dir = output::pictures_dir();
    let path = dir.join(output::numbered(&dir, "Screenshot", "png"));
    let written = std::fs::write(&path, &png).is_ok();
    super::log(&format!("scroll: file written {:.0} ms after the capture ended", t0.elapsed().as_secs_f64() * 1000.0));
    if written {
        // (a page taller than the limit is cut there: say so, or it looks like a fault)
        let title = if CUT.swap(false, Ordering::SeqCst) { "Saved up to the height limit" } else { "Page saved and copied" };
        crate::notify(title, &path.to_string_lossy());
    } else {
        crate::notify("Skyshot", "The page was copied, but could not be saved.");
    }
}

/// For the test: scrolls the window at (x, y) back to its top.
pub fn test_to_top(x: f64, y: f64) {
    park(x, y);
    for _ in 0..60 {
        wheel(x, y, -4000);
        std::thread::sleep(Duration::from_millis(15));
    }
    std::thread::sleep(Duration::from_millis(800));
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

/// Paints over what stood still at the sides of the area while the page moved (a sidebar, the
/// window's own edges) in the rows just added from `cur`, so that it shows once, at the top,
/// instead of over and over down the picture. `rows` is the height of the part that moves;
/// `gap` is how wide a stretch that does move (a scroll bar at the very edge) may be without
/// ending a side.
fn clear_sides(prev: &[u8], cur: &[u8], added: &mut [u8], w: usize, rows: usize, gap: usize) {
    // Which columns stood still: at most four rows in a hundred changed (a sidebar that marks
    // where the reader is changes a little).
    let mut changed = vec![0u32; w];
    for y in 0..rows {
        let (ra, rb) = (&prev[y * w * 4..(y + 1) * w * 4], &cur[y * w * 4..(y + 1) * w * 4]);
        for (x, (p, q)) in ra.chunks_exact(4).zip(rb.chunks_exact(4)).enumerate() {
            changed[x] += (p[..3] != q[..3]) as u32;
        }
    }
    let still: Vec<bool> = changed.iter().map(|n| *n as usize * 25 <= rows).collect();
    // How far the still part reaches in from each edge.
    let reach = |cols: &mut dyn Iterator<Item = usize>| -> usize {
        let (mut reach, mut moving, mut n) = (0, 0, 0);
        for x in cols {
            n += 1;
            if still[x] {
                reach = n;
                moving = 0;
            } else {
                moving += 1;
                if moving > gap {
                    break;
                }
            }
        }
        reach
    };
    // A side has to end in a clean gutter: a stretch where nothing changed at all. Without
    // this the ends of the page's own lines of text, which change only here and there, would
    // count as part of the side and be painted over.
    let clean = |n: usize, col: &dyn Fn(usize) -> usize| -> usize {
        let mut n = n;
        while n > 0 && !(n >= 16 && (n - 16..n).all(|i| changed[col(i)] == 0)) {
            n -= 1;
        }
        n
    };
    let left = clean(reach(&mut (0..w)), &|i| i);
    let right = clean(reach(&mut (0..w).rev()), &|i| w - 1 - i);
    // (a page that did not move at all has no sides; a few pixels of edge are not worth it)
    if left + right >= w {
        return;
    }
    let (left, right) = (if left >= 40 { left } else { 0 }, if right >= 40 { right } else { 0 });
    for x in (0..left).chain(w - right..w) {
        // The colour most of the column has: its background. (Every fourth row is plenty.)
        let mut seen: std::collections::HashMap<[u8; 3], u32> = std::collections::HashMap::new();
        for y in (0..rows).step_by(4) {
            let i = (y * w + x) * 4;
            *seen.entry([cur[i], cur[i + 1], cur[i + 2]]).or_insert(0) += 1;
        }
        let c = seen.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c).unwrap_or([255; 3]);
        for row in added.chunks_exact_mut(w * 4) {
            row[x * 4..x * 4 + 3].copy_from_slice(&c);
        }
    }
}

/// Whether two pictures are the same but for a few rows (a blinking caret, a spinner).
fn settled(a: &[u8], b: &[u8], w: usize) -> bool {
    let row = w * 4;
    let rows = a.len() / row;
    a.len() == b.len() && a.chunks_exact(row).zip(b.chunks_exact(row)).filter(|(p, q)| p != q).count() * 50 <= rows
}

/// Scrolls the page down a little and returns its picture once it has come to rest.
fn step(x: f64, y: f64, w: f64, h: f64, by: i32) -> Option<Vec<u8>> {
    // The wheel goes to the window under the pointer, so the pointer is put back over the page
    // every time.
    park(x + w / 2.0, y + h / 2.0);
    wheel(x + w / 2.0, y + h / 2.0, by);
    // Smooth scrolling has settled when two pictures in a row are (all but) the same.
    // (at most three looks: a page with something that never stops moving, a spinner or a
    // film, must not hold every step up)
    std::thread::sleep(Duration::from_millis(120));
    let (pw, _, mut cur) = capture_points(x, y, w, h)?;
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(50));
        let again = capture_points(x, y, w, h)?.2;
        let done = settled(&again, &cur, pw as usize);
        cur = again;
        if done {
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
    let row = wu * 4;
    let scale = pw as f64 / w;
    // (two thirds of the area at a time: few pictures, and two in a row still overlap enough
    // to be lined up)
    let by = ((h * 0.66) as i32).clamp(60, 800);
    // The bottom edge of the area (a window's rounded corners, a bar that stays at the bottom)
    // is kept back while the page moves and added once, at the very end. How high it is shows
    // in the first two pictures: the rows at the bottom that did not move.
    let mut bottom = ((24.0 * scale) as usize).min(hu / 4);
    let mut out: Vec<u8> = Vec::new();
    let mut prev_bands = row_bands(&prev, wu, hu);
    // (a scroll bar is at most this wide)
    let gap = (18.0 * scale) as usize;

    for i in 0..MAX_STEPS {
        if esc_down() {
            super::log("scroll: stopped by Esc");
            break;
        }
        if out.len() / row >= (MAX_HEIGHT * scale) as usize {
            super::log("scroll: stopped at the height limit");
            CUT.store(true, Ordering::SeqCst);
            break;
        }
        let t_step = std::time::Instant::now();
        let mut cur = step(x, y, w, h, by)?;
        if cur.len() != prev.len() {
            break;
        }
        let t_shot = t_step.elapsed();
        if settled(&cur, &prev, wu) {
            // Nothing moved. Before calling it the end of the page, try once more: the pointer
            // may have been moved off the page in the meantime.
            cur = step(x, y, w, h, by)?;
            if cur.len() != prev.len() || settled(&cur, &prev, wu) {
                super::log("scroll: nothing moved twice: the end of the page");
                break;
            }
        }
        let cur_bands = row_bands(&cur, wu, hu);
        if i == 0 {
            bottom = bottom.max(still_bottom(&prev_bands, &cur_bands).min(hu / 3));
            out = prev[..(hu - bottom) * row].to_vec();
        }
        let moved = shift_bands(&prev_bands, &cur_bands, bottom, (by as f64 * scale).round() as usize);
        super::log(&format!("scroll: step by {by} pt, picture {wu}x{hu}, bottom {bottom} px, content moved {moved:?} px ({:.0} ms to scroll and settle, {:.0} ms in all)", t_shot.as_secs_f64() * 1000.0, t_step.elapsed().as_secs_f64() * 1000.0));
        if moved.is_none() && std::env::var_os("SKYSHOT_LOG").is_some() {
            // (the two pictures that would not line up, for looking into it)
            for (name, px) in [("scroll-a.png", &prev), ("scroll-b.png", &cur)] {
                let img = Image { w: pw as u32, h: ph as u32, px: px.clone() };
                let _ = std::fs::write(output::pictures_dir().join(name), output::encode_png(&img).unwrap_or_default());
            }
        }
        let Some(d) = moved else { break };
        // The last d rows of the new picture (above its bottom edge) are new. What stands
        // still at their sides was already shown at the top: there it is left plain.
        let content = hu - bottom;
        let at = out.len();
        out.extend_from_slice(&cur[(content - d) * row..content * row]);
        clear_sides(&prev, &cur, &mut out[at..], wu, content, gap);
        prev = cur;
        prev_bands = cur_bands;
    }
    if out.is_empty() {
        out = prev[..(hu - bottom) * row].to_vec();
    }
    out.extend_from_slice(&prev[(hu - bottom) * row..]);
    let total_h = out.len() / row;
    Some(Image { w: pw as u32, h: total_h as u32, px: out })
}
