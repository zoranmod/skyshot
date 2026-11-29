//! Text on a Mac (see text.rs): Core Text lays out and draws the glyphs into a coverage
//! bitmap, and that coverage is blended into the BGRA buffer.

use super::ffi::*;
use crate::text::Font;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

thread_local! {
    /// The system font by (size in quarter pixels, strong).
    static FONTS: RefCell<HashMap<(i32, bool), Retained<AnyObject>>> = RefCell::new(HashMap::new());
}

/// The system font (San Francisco) at a height in pixels; `strong` is semibold.
fn font(px: f32, strong: bool) -> Retained<AnyObject> {
    let key = ((px * 4.0).round() as i32, strong);
    FONTS.with(|f| {
        f.borrow_mut()
            .entry(key)
            .or_insert_with(|| unsafe {
                let weight: f64 = if strong { 0.3 } else { 0.0 };
                msg_send![class!(NSFont), systemFontOfSize: px as f64, weight: weight]
            })
            .clone()
    })
}

/// The interface fonts, in the same design sizes as on Windows.
fn ui_font(f: Font, scale: f32) -> Retained<AnyObject> {
    let (px, strong) = match f {
        Font::Body => (13.0, false),
        Font::Strong => (13.0, true),
        Font::Small => (11.5, false),
        Font::Title => (15.0, true),
    };
    font(px * scale, strong)
}

/// One laid-out line of text, with its size.
struct Line {
    line: Ref,
    width: f64,
    ascent: f64,
    descent: f64,
}

impl Line {
    fn new(s: &str, font: &AnyObject) -> Line {
        unsafe {
            let text = NSString::from_str(s);
            let attrs: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionaryWithObject: font, forKey: kCTFontAttributeName as *const AnyObject];
            let astr = CFAttributedStringCreate(std::ptr::null(), Retained::as_ptr(&text) as Ref, Retained::as_ptr(&attrs) as Ref);
            if astr.is_null() {
                return Line { line: std::ptr::null(), width: 0.0, ascent: 0.0, descent: 0.0 };
            }
            let line = CTLineCreateWithAttributedString(astr);
            CFRelease(astr);
            if line.is_null() {
                return Line { line, width: 0.0, ascent: 0.0, descent: 0.0 };
            }
            let (mut ascent, mut descent, mut leading) = (0.0, 0.0, 0.0);
            let width = CTLineGetTypographicBounds(line, &mut ascent, &mut descent, &mut leading);
            Line { line, width, ascent, descent }
        }
    }

    fn size(&self) -> (i32, i32) {
        (self.width.ceil() as i32, self.ascent.ceil() as i32 + self.descent.ceil() as i32)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if !self.line.is_null() {
            unsafe { CFRelease(self.line) }
        }
    }
}

fn draw_line(l: &Line, buf: &mut [u8], bw: i32, bh: i32, x: i32, y: i32, rgb: u32, alpha: u8) {
    let (tw, th) = l.size();
    // (a little room on the right for the last glyph's overhang)
    let (w, h) = (tw + 2, th);
    if tw <= 0 || th <= 0 {
        return;
    }
    let mut cov = vec![0u8; (w * h) as usize];
    unsafe {
        let ctx = CGBitmapContextCreate(cov.as_mut_ptr() as *mut c_void, w as usize, h as usize, 8, w as usize, std::ptr::null(), ALPHA_ONLY);
        if ctx.is_null() {
            return;
        }
        // (the context counts from the bottom; the baseline lies a descent above it)
        CGContextSetTextPosition(ctx, 0.0, l.descent.ceil());
        CTLineDraw(l.line, ctx);
        CGContextRelease(ctx);
    }
    let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
    for j in 0..h {
        let dy = y + j;
        if dy < 0 || dy >= bh {
            continue;
        }
        for i in 0..w {
            let dx = x + i;
            if dx < 0 || dx >= bw {
                continue;
            }
            let c = cov[(j * w + i) as usize] as u32;
            if c == 0 {
                continue;
            }
            let a = c * alpha as u32 / 255;
            let inv = 255 - a;
            let at = ((dy * bw + dx) * 4) as usize;
            let d = &mut buf[at..at + 4];
            d[0] = ((b * a + d[0] as u32 * inv) / 255) as u8;
            d[1] = ((g * a + d[1] as u32 * inv) / 255) as u8;
            d[2] = ((r * a + d[2] as u32 * inv) / 255) as u8;
            d[3] = (a + d[3] as u32 * inv / 255).min(255) as u8;
        }
    }
}

/// Width and height of the text in pixels.
pub fn measure(s: &str, font: Font, scale: f32) -> (i32, i32) {
    Line::new(s, &ui_font(font, scale)).size()
}

/// Draws the text with its top-left corner at (x, y) into a BGRA buffer of bw x bh pixels.
pub fn draw(buf: &mut [u8], bw: i32, bh: i32, x: i32, y: i32, s: &str, font: Font, rgb: u32, alpha: u8, scale: f32) {
    draw_line(&Line::new(s, &ui_font(font, scale)), buf, bw, bh, x, y, rgb, alpha);
}

/// The same for text of any height in pixels (the text tool).
pub fn measure_px(s: &str, px: f32) -> (i32, i32) {
    Line::new(s, &font(px.round().clamp(6.0, 240.0), true)).size()
}

pub fn draw_px(buf: &mut [u8], bw: i32, bh: i32, x: i32, y: i32, s: &str, px: f32, rgb: u32) {
    draw_line(&Line::new(s, &font(px.round().clamp(6.0, 240.0), true)), buf, bw, bh, x, y, rgb, 255);
}
