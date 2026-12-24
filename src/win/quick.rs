//! Captures taken at once, with no overlay: the area chosen last time again, and the window
//! in front. The picture is copied (into the clipboard history and to the other computers
//! too, as any copied screenshot), and its thumbnail shows in the corner.

use super::{capture, overlay, thumb};
use crate::{config, output};
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// "Repeat last area": the area of the last capture, as the screen is now.
pub fn repeat() {
    // (the last capture that was completed, not whatever was selected when an overlay closed)
    match config::get().last_shot {
        Some([l, t, r, b]) if r > l && b > t => take(l, t, r, b),
        _ => crate::notify("No area to repeat yet", "Capture an area once. This shortcut then takes the same area again."),
    }
}

/// "Active window": the window in front, without its shadow.
pub fn window() {
    match front_window() {
        Some(rc) => take(rc.left, rc.top, rc.right, rc.bottom),
        None => crate::notify("No window to capture", "Click the window you want, then press the shortcut again."),
    }
}

/// Where the window in front is on the screen: its frame as it is seen (not the wider
/// rectangle Windows keeps for its shadow and resize borders), within its screen when it
/// fills the screen. None when nothing is in front but the desktop or the taskbar, or the
/// window is one of Skyshot's own.
fn front_window() -> Option<RECT> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == std::process::id() {
            return None;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return None;
        }
        let mut rc: RECT = zeroed();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut rc as *mut RECT as *mut _, size_of::<RECT>() as u32) != 0 && GetWindowRect(hwnd, &mut rc) == 0 {
            return None;
        }
        // (a window that fills its screen reaches a few pixels past it, onto the next screen)
        if IsZoomed(hwnd) != 0 {
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                rc = within(rc, mi.rcMonitor);
            }
        }
        (rc.right > rc.left && rc.bottom > rc.top).then_some(rc)
    }
}

/// The part of `a` that lies in `b`.
fn within(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) }
}

/// Takes the rectangle (screen coordinates) from the screen as it is now, copies it and shows
/// its thumbnail.
fn take(l: i32, t: i32, r: i32, b: i32) {
    // (an overlay that is open has the screen: its own picture is what is being worked on)
    if overlay::is_open() {
        return;
    }
    let cfg = config::get();
    let img = capture::capture(cfg.capture_cursor).and_then(|shot| output::crop(&shot, l - shot.x, t - shot.y, r - shot.x, b - shot.y, &[]));
    let Some(img) = img else {
        crate::sound::play(crate::sound::Sound::Error);
        crate::notify("Skyshot", "That area is not on a screen now. Capture an area again.");
        return;
    };
    deliver(img, [l, t, r - l, b - t]);
}

/// Copies the picture and shows its thumbnail, flying in from `from`, where it was taken (x, y,
/// width, height on the screen).
fn deliver(img: output::Image, [x, y, w, h]: [i32; 4]) {
    // (one picture for the clipboard history and the card: shared, not copied)
    let img = std::sync::Arc::new(img);
    let copied = overlay::copy_out(img.clone());
    thumb::fly_from(x, y, w, h);
    if !copied {
        // (what was on the screen may be gone, a menu or a tooltip: the card keeps its picture,
        // also with the notes off, as a whole page's does)
        crate::sound::play(crate::sound::Sound::Error);
        thumb::show(crate::ui::thumb::NOT_COPIED, img);
        return;
    }
    config::count(config::Counted::Shot);
    crate::sound::play(crate::sound::Sound::Shutter);
    crate::shot_done("Copied", img);
}

/// The capture's thumbnail, when the notes after copying and saving are on.
pub fn done(label: &str, img: impl Into<std::sync::Arc<output::Image>>) {
    if config::get().toasts {
        thumb::show(label, img);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard that another program never lets go does not lose the picture: its card
    /// keeps it and says so, also with the notes off. (The card at once closed, never seen.)
    #[test]
    fn a_picture_the_clipboard_did_not_take_stays_on_its_card() {
        thumb::test_blind(Some(1.0));
        config::update(|c| c.toasts = false);
        let pic = |c: u8| output::Image { w: 40, h: 30, px: [c, c, c, 255].repeat(40 * 30) };
        deliver(pic(90), [100, 100, 40, 30]);
        assert!(thumb::test_card().is_none(), "a card with the notes off");
        super::super::files::test_held(u32::MAX);
        deliver(pic(120), [100, 100, 40, 30]);
        super::super::files::test_held(0);
        let (said, kept) = thumb::test_card().expect("the picture is lost");
        assert_eq!((said.as_str(), kept.px[0], crate::ui::thumb::failed(&said)), ("Could not copy", 120, true));
        thumb::close();
        config::update(|c| c.toasts = true);
        thumb::test_blind(None);
    }

    #[test]
    fn a_window_past_its_screen_is_cut_to_the_screen() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let r = within(RECT { left: -8, top: -8, right: 1928, bottom: 1088 }, screen);
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 1920, 1080));
        // (a screen to the left of the main one has negative coordinates)
        let left = RECT { left: -2560, top: 0, right: 0, bottom: 1440 };
        let r = within(RECT { left: -2568, top: -8, right: 8, bottom: 1448 }, left);
        assert_eq!((r.left, r.top, r.right, r.bottom), (-2560, 0, 0, 1440));
        // (a window inside its screen stays as it is)
        let r = within(RECT { left: 100, top: 50, right: 900, bottom: 700 }, screen);
        assert_eq!((r.left, r.top, r.right, r.bottom), (100, 50, 900, 700));
    }
}
