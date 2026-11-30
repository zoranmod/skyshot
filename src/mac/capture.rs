//! Screen capture on a Mac, into a plain BGRA buffer in sRGB.
//!
//! Places on screen are in points, counted from the top-left corner of the main screen (as
//! Core Graphics counts them). A Retina screen has two pixels to the point, so a picture of
//! it is twice as large as its rectangle.

use super::ffi::*;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};
use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

#[link(name = "ScreenCaptureKit", kind = "framework")]
extern "C" {}

/// One screen: where it is (points, from the top-left of the main screen) and how many
/// pixels it has to the point.
#[derive(Clone, Copy)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
    /// The display's number, as Core Graphics knows it.
    pub id: u32,
    /// Its visible part (without the menu bar and the Dock), in the same coordinates.
    pub visible: (f64, f64, f64, f64),
}

/// Every screen, the main one first.
pub fn screens() -> Vec<Screen> {
    unsafe {
        let list: Retained<NSArray<AnyObject>> = msg_send![class!(NSScreen), screens];
        let mut main_h = 0.0;
        let mut out = Vec::new();
        for (i, s) in list.iter().enumerate() {
            let f: NSRect = msg_send![&*s, frame];
            let v: NSRect = msg_send![&*s, visibleFrame];
            let scale: f64 = msg_send![&*s, backingScaleFactor];
            if i == 0 {
                main_h = f.size.height;
            }
            let desc: Retained<AnyObject> = msg_send![&*s, deviceDescription];
            let num: Option<Retained<AnyObject>> = msg_send![&*desc, objectForKey: &*objc2_foundation::NSString::from_str("NSScreenNumber")];
            let id: u32 = num.map(|n| msg_send![&*n, unsignedIntValue]).unwrap_or(0);
            // (AppKit counts from the bottom-left corner of the main screen)
            let top = |r: NSRect| main_h - (r.origin.y + r.size.height);
            out.push(Screen { x: f.origin.x, y: top(f), w: f.size.width, h: f.size.height, scale, id, visible: (v.origin.x, top(v), v.size.width, v.size.height) });
        }
        out
    }
}

/// Where the mouse is, in points from the top-left of the main screen.
pub fn mouse() -> (f64, f64) {
    unsafe {
        let e = CGEventCreate(std::ptr::null());
        // (no event could be made: the middle of the main screen, rather than a crash)
        if e.is_null() {
            return screens().first().map(|s| (s.x + s.w / 2.0, s.y + s.h / 2.0)).unwrap_or((0.0, 0.0));
        }
        let p = CGEventGetLocation(e);
        CFRelease(e);
        (p.x, p.y)
    }
}

/// The screen a point is on (the main one when it is on none).
pub fn screen_at(x: f64, y: f64) -> Option<Screen> {
    let all = screens();
    all.iter().copied().find(|s| x >= s.x && x < s.x + s.w && y >= s.y && y < s.y + s.h).or(all.first().copied())
}

/// Whether macOS lets Skyshot see the screen (Screen Recording, in Privacy & Security).
pub fn allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Asks macOS for it: the first time this shows the system's own question.
pub fn ask() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

/// A picture of a rectangle of the screen (points), as (width, height, BGRA pixels).
pub fn capture_points(x: f64, y: f64, w: f64, h: f64) -> Option<(i32, i32, Vec<u8>)> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (tx, rx) = mpsc::channel::<Option<Owned>>();
    let done = RcBlock::new(move |image: *mut c_void, _err: *mut AnyObject| {
        // (the picture is only lent for the length of this call: keep it; when nobody waits
        // for it any more, the send fails and it is let go)
        let _ = tx.send(Owned::retain(image as Ref));
    });
    let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
    unsafe {
        let _: () = msg_send![class!(SCScreenshotManager), captureImageInRect: rect, completionHandler: &*done];
    }
    let held = rx.recv_timeout(Duration::from_secs(3)).ok()??;
    to_bgra(held)
}

/// A whole screen for a screenshot, with the pointer in it when `cursor` (the "Capture the
/// cursor in screenshots" switch). Taken through a filter for that display, whose settings
/// say whether the pointer is drawn; None when that cannot be done.
pub fn capture_screen(screen: &Screen, cursor: bool) -> Option<(i32, i32, Vec<u8>)> {
    let display = display_of(screen)?;
    let (pw, ph) = ((screen.w * screen.scale).round() as usize, (screen.h * screen.scale).round() as usize);
    let (tx, rx) = mpsc::channel::<Option<Owned>>();
    let done = RcBlock::new(move |image: *mut c_void, _err: *mut AnyObject| {
        let _ = tx.send(Owned::retain(image as Ref));
    });
    unsafe {
        let none: Retained<NSArray<AnyObject>> = NSArray::new();
        let filter: objc2::rc::Allocated<AnyObject> = msg_send![class!(SCContentFilter), alloc];
        let filter: Retained<AnyObject> = msg_send![filter, initWithDisplay: &*display, excludingWindows: &*none];
        let cfg: Retained<AnyObject> = msg_send![class!(SCStreamConfiguration), new];
        let _: () = msg_send![&*cfg, setWidth: pw];
        let _: () = msg_send![&*cfg, setHeight: ph];
        let _: () = msg_send![&*cfg, setShowsCursor: cursor];
        let _: () = msg_send![&*cfg, setPixelFormat: u32::from_be_bytes(*b"BGRA")];
        let _: () = msg_send![&*cfg, setColorSpaceName: kCGColorSpaceSRGB as *const CFString];
        let _: () = msg_send![class!(SCScreenshotManager), captureImageWithFilter: &*filter, configuration: &*cfg, completionHandler: &*done];
    }
    let held = rx.recv_timeout(Duration::from_secs(3)).ok()??;
    to_bgra(held)
}

/// The display of a screen, as ScreenCaptureKit knows it.
fn display_of(screen: &Screen) -> Option<Retained<AnyObject>> {
    let (tx, rx) = mpsc::channel::<Option<SendObj>>();
    let done = RcBlock::new(move |content: *mut AnyObject, _err: *mut AnyObject| {
        let _ = tx.send(unsafe { Retained::retain(content) }.map(SendObj));
    });
    unsafe {
        let _: () = msg_send![class!(SCShareableContent), getShareableContentExcludingDesktopWindows: false, onScreenWindowsOnly: true, completionHandler: &*done];
    }
    let content = rx.recv_timeout(Duration::from_secs(3)).ok()??.0;
    unsafe {
        let displays: Retained<NSArray<AnyObject>> = msg_send![&*content, displays];
        displays.iter().find(|d| {
            let id: u32 = msg_send![&**d, displayID];
            id == screen.id
        })
    }
}

/// An Objective-C object handed from the framework's queue to the waiting thread.
struct SendObj(Retained<AnyObject>);
unsafe impl Send for SendObj {}

/// A captured picture as BGRA pixels in sRGB.
fn to_bgra(held: Owned) -> Option<(i32, i32, Vec<u8>)> {
    let image = held.0;
    unsafe {
        let (pw, ph) = (CGImageGetWidth(image), CGImageGetHeight(image));
        let mut px = vec![0u8; pw * ph * 4];
        let ctx = CGBitmapContextCreate(px.as_mut_ptr() as *mut c_void, pw, ph, 8, pw * 4, srgb(), BGRX);
        if ctx.is_null() {
            return None;
        }
        CGContextSetBlendMode(ctx, 17 /* copy */);
        CGContextDrawImage(ctx, NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(pw as f64, ph as f64)), image);
        CGContextRelease(ctx);
        drop(held);
        // (the spare byte is the alpha channel of the buffers this goes into)
        for p in px.chunks_exact_mut(4) {
            p[3] = 255;
        }
        Some((pw as i32, ph as i32, px))
    }
}
