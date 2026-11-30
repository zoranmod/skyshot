//! Reading the text in a picture, with the text recognition that comes with Windows
//! (Windows.Media.Ocr). Nothing leaves the computer. It reads in the languages Windows has
//! recognition for: a language of the user's profile other than English first (its reader
//! knows the English letters too, and its own besides), then any other reader of Latin script
//! that was installed, then the profile's own choice.

use crate::output::Image;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::System::UserProfile::GlobalizationPreferences;

pub enum Read {
    /// The lines of text found, top to bottom.
    Text(String),
    /// The picture has no text that could be read.
    Nothing,
    /// Windows has no text recognition for any of the user's languages, or it failed.
    Unavailable,
}

/// (any thread; waits for the result) Reads the text in the picture.
pub fn read(img: Image) -> Read {
    // On a thread of its own: the recognition is waited for, and the thread of the windows
    // must not wait on Windows' own machinery.
    std::thread::spawn(move || recognise(&img).unwrap_or(Read::Unavailable)).join().unwrap_or(Read::Unavailable)
}

/// The reader to use (see the top of this file).
fn engine() -> windows::core::Result<OcrEngine> {
    let english = |l: &Language| l.LanguageTag().map(|t| t.to_string().to_lowercase().starts_with("en")).unwrap_or(true);
    if let Ok(tags) = GlobalizationPreferences::Languages() {
        for tag in tags {
            let Ok(l) = Language::CreateLanguage(&tag) else { continue };
            if !english(&l) && OcrEngine::IsLanguageSupported(&l).unwrap_or(false) {
                if let Ok(e) = OcrEngine::TryCreateFromLanguage(&l) {
                    return Ok(e);
                }
            }
        }
    }
    if let Ok(have) = OcrEngine::AvailableRecognizerLanguages() {
        for l in have {
            if !english(&l) && l.Script().map(|s| s == "Latn").unwrap_or(false) {
                if let Ok(e) = OcrEngine::TryCreateFromLanguage(&l) {
                    return Ok(e);
                }
            }
        }
    }
    OcrEngine::TryCreateFromUserProfileLanguages()
}

fn recognise(img: &Image) -> windows::core::Result<Read> {
    let engine = engine()?;
    let max = OcrEngine::MaxImageDimension()?.max(1);
    // Small print reads far better at twice its size (text on a screen is small for a reader
    // made for scans); a picture too large for the reader is made smaller instead.
    // Letters that touch the edge of the picture are misread: the picture gets a border, each
    // side continued outwards.
    let padded = pad(img, 12);
    let img = &padded;
    let img2;
    let plain = crate::test_env("SKYSHOT_OCR_PLAIN").is_some();
    let img = if !plain && img.w.max(img.h) * 2 <= max && (img.w as u64) * (img.h as u64) <= 6_000_000 {
        img2 = twice(img);
        &img2
    } else if img.w.max(img.h) > max {
        img2 = crate::output::shrink(img, max, max);
        &img2
    } else {
        img
    };
    let writer = DataWriter::new()?;
    writer.WriteBytes(&img.px)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buffer, BitmapPixelFormat::Bgra8, img.w as i32, img.h as i32, BitmapAlphaMode::Ignore)?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    // Every word with where it stands. The reader's own lines are not kept: it cuts a line in
    // two at a wide gap or at a row of dashes. Words that stand at the same height are one line.
    let mut words: Vec<(f32, f32, f32, f32, String)> = Vec::new();
    for line in result.Lines()? {
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let t = word.Text()?.to_string();
            if !t.trim().is_empty() {
                words.push((r.X, r.Y, r.Width, r.Height, t));
            }
        }
    }
    if crate::test_env("SKYSHOT_OCR_LANGS").is_some() {
        let have: Vec<String> = OcrEngine::AvailableRecognizerLanguages()?.into_iter().filter_map(|l| l.LanguageTag().ok()).map(|t| t.to_string()).collect();
        let used = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|t| t.to_string()).unwrap_or_default();
        return Ok(Read::Text(format!("used {}; available {}", used, have.join(", "))));
    }
    Ok(if words.is_empty() { Read::Nothing } else { Read::Text(lines(words)) })
}

/// Words (x, y, width, height, text) put into lines, top to bottom and left to right.
fn lines(mut words: Vec<(f32, f32, f32, f32, String)>) -> String {
    words.sort_by(|a, b| (a.1 + a.3 / 2.0).total_cmp(&(b.1 + b.3 / 2.0)));
    // (a line: its middle, its height, its words)
    let mut rows: Vec<(f32, f32, Vec<(f32, f32, String)>)> = Vec::new();
    for (x, y, w, h, t) in words {
        let mid = y + h / 2.0;
        match rows.last_mut() {
            Some((m, rh, row)) if (mid - *m).abs() < rh.max(h) * 0.5 => {
                // (a dash is low and thin: the line keeps the height of its tallest word)
                if h > *rh {
                    (*m, *rh) = (mid, h);
                }
                row.push((x, w, t));
            }
            _ => rows.push((mid, h, vec![(x, w, t)])),
        }
    }
    let mut out = Vec::new();
    for (_, h, mut row) in rows {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut line = String::new();
        let mut end = f32::MIN;
        for (x, w, t) in row {
            // Dashes the reader took apart ("-" "-release") go back together when they touch.
            let touching = x - end < h * 0.32 && (line.ends_with('-') || t.starts_with('-'));
            if !line.is_empty() && !touching {
                line.push(' ');
            }
            line.push_str(&t);
            end = x + w;
        }
        out.push(line);
    }
    out.join("\n")
}

/// The picture with `n` more pixels on every side, each the nearest pixel of the picture.
fn pad(img: &Image, n: usize) -> Image {
    let (w, h) = (img.w as usize, img.h as usize);
    let (nw, nh) = (w + 2 * n, h + 2 * n);
    let mut px = vec![255u8; nw * nh * 4];
    for y in 0..nh {
        let sy = y.saturating_sub(n).min(h - 1);
        for x in 0..nw {
            let sx = x.saturating_sub(n).min(w - 1);
            let (o, i) = ((y * nw + x) * 4, (sy * w + sx) * 4);
            px[o..o + 3].copy_from_slice(&img.px[i..i + 3]);
        }
    }
    Image { w: nw as u32, h: nh as u32, px }
}

/// The picture at twice its size, smoothly (each new pixel between its neighbours).
fn twice(img: &Image) -> Image {
    let (w, h) = (img.w as usize, img.h as usize);
    let (nw, nh) = (w * 2, h * 2);
    let mut px = vec![255u8; nw * nh * 4];
    for y in 0..nh {
        // (the centre of the new pixel, in the old picture)
        let fy = ((y as f32 + 0.5) / 2.0 - 0.5).max(0.0);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..nw {
            let fx = ((x as f32 + 0.5) / 2.0 - 0.5).max(0.0);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            let o = (y * nw + x) * 4;
            for c in 0..3 {
                let p = |xx: usize, yy: usize| img.px[(yy * w + xx) * 4 + c] as f32;
                let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * tx;
                let bot = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * tx;
                px[o + c] = (top + (bot - top) * ty).round() as u8;
            }
        }
    }
    Image { w: nw as u32, h: nh as u32, px }
}
