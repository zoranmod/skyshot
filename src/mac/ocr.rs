//! Reading the text in a picture on a Mac, with the system's own text recognition (Vision). It
//! runs on this computer; nothing is sent anywhere.

use super::ffi::*;
use crate::output::Image;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSRect, NSString};

#[link(name = "Vision", kind = "framework")]
extern "C" {}

pub enum Read {
    /// The lines of text found, top to bottom.
    Text(String),
    /// The picture has no text that could be read.
    Nothing,
    /// The text could not be read (the recognition failed).
    Unavailable,
}

/// One line found: where it is (Vision's box: from the bottom left, 0 to 1) and its text.
struct Line {
    x: f64,
    y: f64,
    h: f64,
    text: String,
}

/// Reads the text in a picture (BGRA, top row first). The languages are found by themselves,
/// so text with č, ć, ž, š and đ keeps its letters.
pub fn read(img: Image) -> Read {
    if img.w == 0 || img.h == 0 {
        return Read::Nothing;
    }
    unsafe {
        let Some(cg) = cg_image(&img) else { return Read::Unavailable };
        let none: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
        let handler: Allocated<AnyObject> = msg_send![class!(VNImageRequestHandler), alloc];
        let handler: Retained<AnyObject> = msg_send![handler, initWithCGImage: cg as *const CGImage, options: &*none];
        let req: Retained<AnyObject> = msg_send![class!(VNRecognizeTextRequest), new];
        // (accurate, with the language's own spelling, and the language found by itself)
        let _: () = msg_send![&*req, setRecognitionLevel: 0isize];
        let _: () = msg_send![&*req, setUsesLanguageCorrection: true];
        let auto: bool = msg_send![&*req, respondsToSelector: objc2::sel!(setAutomaticallyDetectsLanguage:)];
        if auto {
            let _: () = msg_send![&*req, setAutomaticallyDetectsLanguage: true];
        }
        let reqs = NSArray::from_retained_slice(&[req.clone()]);
        let ok: bool = msg_send![&*handler, performRequests: &*reqs, error: std::ptr::null_mut::<*mut AnyObject>()];
        CGImageRelease(cg);
        if !ok {
            return Read::Unavailable;
        }
        let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&*req, results];
        let mut lines = Vec::new();
        for obs in results.iter().flat_map(|r| r.iter()) {
            let cands: Retained<NSArray<AnyObject>> = msg_send![&*obs, topCandidates: 1usize];
            let Some(best) = cands.iter().next() else { continue };
            let s: Retained<NSString> = msg_send![&*best, string];
            let text = s.to_string();
            if text.trim().is_empty() {
                continue;
            }
            let b: NSRect = msg_send![&*obs, boundingBox];
            lines.push(Line { x: b.origin.x, y: b.origin.y + b.size.height, h: b.size.height, text });
        }
        if lines.is_empty() {
            return Read::Nothing;
        }
        Read::Text(join(lines))
    }
}

/// The lines in reading order: top to bottom, and left to right where two sit on one line (they
/// are joined with a space then).
fn join(mut lines: Vec<Line>) -> String {
    lines.sort_by(|a, b| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal));
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for l in lines {
        match rows.last_mut() {
            // (on the same line when its top is within half a line of the row's)
            Some(row) if (row[0].y - l.y).abs() < row[0].h.min(l.h) * 0.5 => row.push(l),
            _ => rows.push(vec![l]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
            row.into_iter().map(|l| l.text).collect::<Vec<_>>().join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The picture as a Core Graphics image (the caller releases it).
unsafe fn cg_image(img: &Image) -> Option<Ref> {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut px = img.px.clone();
    // (opaque, whatever the capture left in the fourth byte)
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let ctx = CGBitmapContextCreate(px.as_mut_ptr() as *mut std::ffi::c_void, w, h, 8, w * 4, srgb(), BGRX);
    if ctx.is_null() {
        return None;
    }
    let cg = CGBitmapContextCreateImage(ctx);
    CGContextRelease(ctx);
    (!cg.is_null()).then_some(cg)
}

/// For the tests: `skyshot --selftest-ocr out.txt` reads the PNG named by `SKYSHOT_OCR_IN` and
/// writes what was found (or "(nothing)" / "(unavailable)").
pub fn selftest(out: &str) {
    let Some(img) = std::env::var("SKYSHOT_OCR_IN").ok().and_then(|p| std::fs::read(p).ok()).and_then(|d| crate::output::decode_png(&d)) else { return };
    let t0 = std::time::Instant::now();
    let text = match read(img) {
        Read::Text(t) => t,
        Read::Nothing => "(nothing)".into(),
        Read::Unavailable => "(unavailable)".into(),
    };
    let _ = std::fs::write(out, format!("{text}\n-- {:.0} ms\n", t0.elapsed().as_secs_f64() * 1000.0));
}
