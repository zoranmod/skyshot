//! Reading the text in a picture, with the text recognition that comes with Windows
//! (Windows.Media.Ocr). Nothing leaves the computer. It reads in the languages Windows has
//! recognition for: a language of the user's profile other than English first (its reader
//! knows the English letters too, and its own besides), then any other reader of Latin script
//! that was installed, then the profile's own choice.
//!
//! With "Sharper text recognition" on (Settings > Capture), the Snipping Tool's engine reads
//! instead when it is on this PC (oneocr.rs); Windows' own when it is not, or fails.

use crate::output::Image;
use crate::ui::words::Word;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::System::UserProfile::GlobalizationPreferences;

pub enum Read {
    /// The words found, each with where it stands in the picture (ui/words.rs puts them into
    /// lines).
    Words(Vec<Word>),
    /// The picture has no text that could be read.
    Nothing,
    /// Windows has no text recognition for any of the user's languages, or it failed.
    Unavailable,
}

/// A border put around the picture before it is read, in its own pixels.
const PAD: usize = 12;

/// (any thread; waits for the result) Reads the text in the picture.
pub fn read(img: Image) -> Read {
    // (a test keeps the picture that was read)
    if let Some(f) = crate::test_env("SKYSHOT_OCR_DUMP") {
        if let Some(d) = crate::output::encode_png(&img) {
            let _ = std::fs::write(f, d);
        }
    }
    let sharper = crate::config::get().sharper_ocr;
    super::oneocr::want(sharper);
    if sharper {
        if let Some(r) = read_sharper(&img, ENLARGED, false) {
            return r;
        }
    }
    // On a thread of its own: the recognition is waited for, and the thread of the windows
    // must not wait on Windows' own machinery.
    std::thread::spawn(move || recognise(&img, ENLARGED).unwrap_or(Read::Unavailable)).join().unwrap_or(Read::Unavailable)
}

/// The most pixels a picture is enlarged to before it is read, when the user asked for its
/// text ("Copy text").
const ENLARGED: usize = 40_000_000;
/// The same for a picture of the clipboard history read in the background: less, so that what
/// is given to the reader is never more than 64 MB (a screenshot of up to 2560 x 1440 is still
/// enlarged; a larger one is read as it is).
#[cfg_attr(test, allow(dead_code))]
const ENLARGED_QUIETLY: usize = 16_000_000;

/// (any thread; waits for the result) The words on a picture of the clipboard history (its
/// PNG), in reading order with a space between them, for the search of the history's window:
/// empty when it holds none, None when it could not be read. The same recognition as `read`,
/// on a thread that Windows lets run only while nothing else wants the processor or the disk.
/// What was read is told to nobody but the caller: not to a log, not to a file.
#[cfg_attr(test, allow(dead_code))]
pub fn read_quietly(png: &[u8]) -> Option<String> {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    std::thread::scope(|s| {
        s.spawn(|| {
            // SAFETY: the calling thread's own handle, and a priority Windows knows.
            unsafe {
                SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
            }
            let img = crate::output::decode_png(png).filter(|i| i.w > 0 && i.h > 0)?;
            let sharper = if super::oneocr::wanted() { read_sharper(&img, ENLARGED_QUIETLY, true) } else { None };
            match sharper.map_or_else(|| recognise(&img, ENLARGED_QUIETLY).ok(), Some)? {
                Read::Words(words) => Some(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")),
                Read::Nothing => Some(String::new()),
                Read::Unavailable => None,
            }
        })
        .join()
        .ok()
        .flatten()
    })
}

/// How many times larger a picture is given to the sharper engine (it reads screen text well
/// at its own size).
const SHARPER_TIMES: usize = 1;

/// Reads the picture with the Snipping Tool's engine (oneocr.rs): None when it is not there,
/// fails or takes too long, and Windows' own is to read.
pub fn read_sharper(img: &Image, most: usize, quiet: bool) -> Option<Read> {
    let (given, k, pad) = fit(img, super::oneocr::MAX_SIDE, most, super::oneocr::MIN_SIDE, SHARPER_TIMES);
    let words = super::oneocr::words_of(&super::oneocr::read(given, quiet)?, k, pad as f32);
    Some(if words.is_empty() { Read::Nothing } else { Read::Words(words) })
}

/// The reader to use (see the top of this file).
fn engine() -> windows::core::Result<OcrEngine> {
    // Recognition keeps COM factories between reads. Keep their apartment alive
    // even after the last recording worker has called CoUninitialize.
    static MTA: std::sync::Once = std::sync::Once::new();
    MTA.call_once(|| {
        // SAFETY: no arguments. This one reference lasts for the process.
        let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
    });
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

/// Reads the picture; enlarged first where its text is small (`times_for`), while that makes no
/// more than `most` pixels of it.
fn recognise(img: &Image, most: usize) -> windows::core::Result<Read> {
    let engine = engine()?;
    if crate::test_env("SKYSHOT_OCR_LANGS").is_some() {
        let have: Vec<String> = OcrEngine::AvailableRecognizerLanguages()?.into_iter().filter_map(|l| l.LanguageTag().ok()).map(|t| t.to_string()).collect();
        let used = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|t| t.to_string()).unwrap_or_default();
        let text = format!("used {}; available {}", used, have.join(", "));
        return Ok(Read::Words(vec![Word { x: 0.0, y: 0.0, w: 1.0, h: 1.0, text }]));
    }
    let times = crate::test_env("SKYSHOT_OCR_TIMES").and_then(|v| v.parse::<usize>().ok()).map_or_else(|| times_for(img), |t| t.clamp(1, 4));
    recognise_with(&engine, img, most, times)
}

/// Reads the picture with `engine`, enlarged up to `times` as `plan` lets it.
fn recognise_with(engine: &OcrEngine, img: &Image, most: usize, times: usize) -> windows::core::Result<Read> {
    let max = OcrEngine::MaxImageDimension()?.max(1) as usize;
    let (bitmap, k) = match plan(img, max, most, 0, times) {
        (n, Fit::Times(k)) => {
            let (w, h) = ((img.w as usize + 2 * n) * k, (img.h as usize + 2 * n) * k);
            (bitmap(w, h, |out, stride| scale_into(img, n, k, out, stride))?, k as f32)
        }
        // (rare: a picture larger than the reader takes)
        _ => {
            let (given, k, _) = fit(img, max, most, 0, times);
            let row = given.w as usize * 4;
            let copy = |out: &mut [u8], stride: usize| {
                for (to, from) in out.chunks_mut(stride).zip(given.px.chunks_exact(row)) {
                    to[..row].copy_from_slice(from);
                }
            };
            (bitmap(given.w as usize, given.h as usize, copy)?, k)
        }
    };
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut words = Vec::new();
    for line in result.Lines()? {
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let text = word.Text()?.to_string();
            if !text.trim().is_empty() {
                // (back to the picture's own pixels)
                words.push(Word { x: r.X / k - PAD as f32, y: r.Y / k - PAD as f32, w: r.Width / k, h: r.Height / k, text });
            }
        }
    }
    Ok(if words.is_empty() { Read::Nothing } else { Read::Words(words) })
}

/// A bitmap of `w` x `h` for Windows' own reader, its pixels written by `fill` straight into the
/// bitmap's own memory (rows `stride` bytes apart). Through a DataWriter the picture was copied
/// twice more on the way, each copy as large as the enlarged picture (135 MB for 4K).
fn bitmap(w: usize, h: usize, fill: impl FnOnce(&mut [u8], usize)) -> windows::core::Result<SoftwareBitmap> {
    use windows::core::Interface;
    use windows::Win32::System::WinRT::IMemoryBufferByteAccess;
    let bmp = SoftwareBitmap::CreateWithAlpha(BitmapPixelFormat::Bgra8, w as i32, h as i32, BitmapAlphaMode::Ignore)?;
    let locked = bmp.LockBuffer(BitmapBufferAccessMode::Write)?;
    let plane = locked.GetPlaneDescription(0)?;
    let reference = locked.CreateReference()?;
    let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
    // SAFETY: two places for the answer, which is checked below before it is used.
    unsafe { reference.cast::<IMemoryBufferByteAccess>()?.GetBuffer(&mut data, &mut len)? };
    let (start, stride) = (plane.StartIndex.max(0) as usize, plane.Stride.max(0) as usize);
    let end = start + stride * h.saturating_sub(1) + w * 4;
    if data.is_null() || w == 0 || h == 0 || stride < w * 4 || (len as usize) < end {
        return Err(windows::Win32::Foundation::E_UNEXPECTED.into());
    }
    // SAFETY: the bitmap's own memory (`len` bytes, of which these are its rows), ours alone to
    // write while it is locked: until `reference` and `locked` are closed below.
    fill(unsafe { std::slice::from_raw_parts_mut(data.add(start), end - start) }, stride);
    reference.Close()?;
    locked.Close()?;
    Ok(bmp)
}

/// How many times larger Windows' own is given the picture, by how high its lines of text are
/// (`line_height`). Measured on made-up pictures of text of 8 to 32 pixels, light and dark
/// (`tests::sizes`, 18 Dec 2026): text of up to 12 pixels reads far better at three times its
/// size than at twice (10 pixels: 0.69 of the words instead of 0.39); 13 to 17 as well or
/// better at twice; 18 and more as well or better as it is, in half the time and a quarter of
/// the memory. Where no lines are found it is twice, as it always was.
fn times_for(img: &Image) -> usize {
    match line_height(img) {
        Some(h) if h <= 12 && (img.w as usize) * (img.h as usize) * 9 <= THRICE_MOST => 3,
        Some(h) if h >= 18 => 1,
        _ => 2,
    }
}

/// The most pixels a picture is enlarged to three times: 1200 x 800 of small print is read that
/// way in 0.37 s (0.3 s at twice, with a third fewer of its words); a whole screen of it would
/// be 19 million pixels, and is read at twice.
const THRICE_MOST: usize = 12_000_000;

/// How high the lines of text in the picture mostly are, in its pixels (from the tops of its
/// tall letters to the bottoms of its low ones), or None where it finds no lines. Quick (6 ms
/// for 4K), without reading: in each strip of the picture a row is inked where two pixels side
/// by side differ clearly, and a run of inked rows between blank ones is a line (a run cut off
/// by the picture's edge, a rule, a photo's rows are not).
fn line_height(img: &Image) -> Option<usize> {
    const STRIP: usize = 128;
    // (in r + 2g + b, of 1020: about a sixth of the way from black to white)
    const EDGE: i32 = 160;
    let (w, h) = (img.w as usize, img.h as usize);
    if w < 2 || img.px.len() < w * h * 4 {
        return None;
    }
    let mut heights: Vec<usize> = Vec::new();
    for x0 in (0..w - 1).step_by(STRIP) {
        let x1 = (x0 + STRIP).min(w - 1);
        let (mut run, mut cut) = (0, true);
        for y in 0..h {
            let row = &img.px[(y * w + x0) * 4..(y * w + x1 + 1) * 4];
            let luma = |p: &[u8]| p[0] as i32 + 2 * p[1] as i32 + p[2] as i32;
            let inked = row.chunks_exact(4).zip(row.chunks_exact(4).skip(1)).any(|(a, b)| (luma(a) - luma(b)).abs() > EDGE);
            if inked {
                run += 1;
            } else {
                if (4..=96).contains(&run) && !cut {
                    heights.push(run);
                }
                (run, cut) = (0, false);
            }
        }
    }
    if heights.len() < 3 {
        return None;
    }
    // (three quarters of the way up: a strip of a line without tall or low letters is lower)
    let at = heights.len() * 3 / 4;
    Some(*heights.select_nth_unstable(at).1)
}

/// How the picture is given to a reader (`plan`).
enum Fit {
    /// With its border, at this many times its size.
    Times(usize),
    /// With its border, made smaller to fit the reader.
    Smaller,
}

/// The border the picture is given (`PAD`, or more where a side would be less than `least`), and
/// whether it is then enlarged up to `times` (while no side is more than `max` and the whole no
/// more than `most` pixels), kept as it is, or made smaller where a side is more than `max`.
fn plan(img: &Image, max: usize, most: usize, least: usize, times: usize) -> (usize, Fit) {
    // Letters that touch the edge of the picture are misread: the picture gets a border, each
    // side continued outwards.
    let n = PAD.max(least.saturating_sub(img.w.min(img.h) as usize).div_ceil(2));
    let (pw, ph) = (img.w as usize + 2 * n, img.h as usize + 2 * n);
    // (the most times that fits, down to as it is)
    if let Some(t) = (2..=times).rev().find(|t| pw.max(ph) * t <= max && pw * ph * t * t <= most) {
        (n, Fit::Times(t))
    } else if pw.max(ph) > max {
        (n, Fit::Smaller)
    } else {
        (n, Fit::Times(1))
    }
}

/// The picture as a reader is given it (`plan`), and how many pixels of it there are to one of
/// the picture (`k`), and how wide its border is.
fn fit(img: &Image, max: usize, most: usize, least: usize, times: usize) -> (Image, f32, usize) {
    match plan(img, max, most, least, times) {
        (n, Fit::Times(k)) => (scaled(img, n, k), k as f32, n),
        (n, Fit::Smaller) => {
            let padded = scaled(img, n, 1);
            let small = crate::output::shrink(&padded, max as u32, max as u32);
            let k = small.w as f32 / padded.w as f32;
            (small, k, n)
        }
    }
}

/// The picture with `n` more pixels on every side (each the nearest pixel of the picture), at
/// `k` times its size.
fn scaled(img: &Image, n: usize, k: usize) -> Image {
    let (w, h) = ((img.w as usize + 2 * n) * k, (img.h as usize + 2 * n) * k);
    let mut px = vec![0u8; w * h * 4];
    scale_into(img, n, k, &mut px, w * 4);
    Image { w: w as u32, h: h as u32, px }
}

/// Writes the picture with `n` more pixels on every side (each the nearest pixel of the picture)
/// at `k` times its size, smoothly (each new pixel between its neighbours), into `out`, its rows
/// `stride` bytes apart. In bands of rows, each on a thread of its own: on one, enlarging a 4K
/// picture took a good part of the reading's time.
fn scale_into(img: &Image, n: usize, k: usize, out: &mut [u8], stride: usize) {
    let (w, h) = (img.w as usize, img.h as usize);
    let (nw, nh) = ((w + 2 * n) * k, (h + 2 * n) * k);
    // (the two pixels of the picture a new one stands between, along one side of `len`, and how
    // far it is from the first; between two of the border, both are its nearest of the picture)
    let near = |i: usize, len: usize| {
        let f = ((i as f32 + 0.5) / k as f32 - 0.5).max(0.0);
        let (i0, t) = (f as usize, f.fract());
        let i1 = (i0 + 1).min(len + 2 * n - 1);
        let src = |p: usize| p.saturating_sub(n).min(len - 1);
        (src(i0), src(i1), t)
    };
    let cols: Vec<(usize, usize, f32)> = (0..nw).map(|x| near(x, w)).collect();
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get()).min(nh.div_ceil(64)).max(1);
    let band = nh.div_ceil(threads);
    std::thread::scope(|s| {
        for (b, part) in out.chunks_mut(band * stride).enumerate() {
            let cols = &cols;
            s.spawn(move || {
                for (j, row) in part.chunks_mut(stride).enumerate() {
                    let (y0, y1, ty) = near(b * band + j, h);
                    let (r0, r1) = (&img.px[y0 * w * 4..(y0 + 1) * w * 4], &img.px[y1 * w * 4..(y1 + 1) * w * 4]);
                    for (o, &(x0, x1, tx)) in row[..nw * 4].chunks_exact_mut(4).zip(cols) {
                        for c in 0..3 {
                            let (a, b) = (r0[x0 * 4 + c] as f32, r0[x1 * 4 + c] as f32);
                            let (d, e) = (r1[x0 * 4 + c] as f32, r1[x1 * 4 + c] as f32);
                            let (top, bot) = (a + (b - a) * tx, d + (e - d) * tx);
                            o[c] = (top + (bot - top) * ty).round() as u8;
                        }
                        o[3] = 255;
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reader can be first used while another thread owns COM. Exercise that order
    /// in a fresh test process so another test cannot keep the apartment alive.
    #[test]
    fn text_can_be_read_after_the_film_thread_ends() {
        const CHILD: &str = "SKYSHOT_TEST_OCR_LIFETIME";
        if std::env::var_os(CHILD).is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "win::ocr::tests::text_can_be_read_after_the_film_thread_ends", "--quiet"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && log.contains("1 passed"), "reader process ended with {}: {log}", result.status);
            return;
        }
        for _ in 0..3 {
            std::thread::spawn(|| {
                let _com = super::super::film::Com::start();
                std::thread::spawn(|| {
                    engine().expect("the reader is still available");
                }).join().unwrap();
            }).join().unwrap();
        }
    }

    /// A made-up picture of `w` x `h`: black lines of text on white, drawn by Skyshot's own text
    /// (never the screen), and the words on it.
    fn page(w: u32, h: u32, px: f32) -> (Image, Vec<String>) {
        let mut img = Image { w, h, px: vec![255; (w * h * 4) as usize] };
        let lines = ["The quick brown fox jumps over the lazy dog", "Sharper text recognition reads 1234 words", "Copy text from a screenshot with Skyshot"];
        let mut said = Vec::new();
        let (mut y, step) = (20, (px * 1.8) as i32);
        while y + step < h as i32 - 20 {
            let line = lines[said.len() / 8 % lines.len()];
            crate::text::draw_px(&mut img.px, w as i32, h as i32, 24, y, line, px, 0x101010);
            said.extend(line.split(' ').map(String::from));
            y += step;
        }
        (img, said)
    }

    /// The share of the words drawn that were read back.
    fn share(read: &Read, said: &[String]) -> f32 {
        let Read::Words(words) = read else { return 0.0 };
        let mut left: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        let hits = said.iter().filter(|s| left.iter().position(|w| w == s).map(|i| left.swap_remove(i)).is_some()).count();
        hits as f32 / said.len() as f32
    }

    /// With the Snipping Tool's engine on this PC (else nothing to see), it reads a made-up
    /// picture of text: the words come back where they were drawn, in the picture's pixels,
    /// in reading order; a blank picture is "nothing". Also how long both engines take for a
    /// 1920 x 1080 picture full of text (`cargo test --release -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn the_sharper_engine_reads_a_made_up_picture() {
        let (small, said) = page(640, 120, 18.0);
        let t = std::time::Instant::now();
        let Some(read) = read_sharper(&small, ENLARGED, false) else {
            // (also where its files are in a package that Windows will not load them from:
            // `SKYSHOT_TESTS=1 SKYSHOT_ONEOCR_DIR=folder` with the three files tries them)
            eprintln!("the Snipping Tool's engine cannot be used on this PC: nothing to test");
            return;
        };
        let first = t.elapsed();
        assert!(share(&read, &said) > 0.95, "{:.2} of {said:?}", share(&read, &said));
        let Read::Words(words) = &read else { unreachable!() };
        // (the first word stands where it was drawn: at x 24, in the first line)
        let w0 = words.iter().find(|w| w.text == "The").expect("The");
        assert!((w0.x - 24.0).abs() < 6.0 && w0.y > 10.0 && w0.y < 40.0 && w0.h > 8.0 && w0.h < 30.0, "{w0:?}");
        assert_eq!(crate::ui::words::Words::arrange(words.clone()).all().lines().next(), Some("The quick brown fox jumps over the lazy dog"));
        let blank = Image { w: 300, h: 80, px: vec![255; 300 * 80 * 4] };
        assert!(matches!(read_sharper(&blank, ENLARGED, false), Some(Read::Nothing)));
        // (a tiny picture gets a wider border, and is read all the same)
        let (tiny, _) = page(200, 30, 14.0);
        assert!(read_sharper(&tiny, ENLARGED, false).is_some());

        let (full, said) = page(1920, 1080, 16.0);
        let t = std::time::Instant::now();
        let sharp = read_sharper(&full, ENLARGED, false).expect("the engine reads");
        let sharp_ms = t.elapsed().as_secs_f32() * 1000.0;
        let t = std::time::Instant::now();
        let own = recognise(&full, ENLARGED).unwrap_or(Read::Unavailable);
        let own_ms = t.elapsed().as_secs_f32() * 1000.0;
        let t = std::time::Instant::now();
        let quiet = recognise(&full, ENLARGED_QUIETLY).unwrap_or(Read::Unavailable);
        let quiet_ms = t.elapsed().as_secs_f32() * 1000.0;
        let t = std::time::Instant::now();
        let quiet_sharp = read_sharper(&full, ENLARGED_QUIETLY, true).expect("the engine reads");
        let quiet_sharp_ms = t.elapsed().as_secs_f32() * 1000.0;
        eprintln!("sharper: load and a small picture {:.0} ms; 1920 x 1080 {sharp_ms:.0} ms ({:.3} of the words), quietly {quiet_sharp_ms:.0} ms ({:.3})", first.as_secs_f32() * 1000.0, share(&sharp, &said), share(&quiet_sharp, &said));
        eprintln!("Windows' own: 1920 x 1080 {own_ms:.0} ms ({:.3} of the words), quietly {quiet_ms:.0} ms ({:.3})", share(&own, &said), share(&quiet, &said));
        assert!(share(&sharp, &said) > 0.95);
    }

    /// The picture with its border, enlarged on threads of their own, is the same, pixel for
    /// pixel, as it was made before on one (the first made bordered, then enlarged), also with
    /// rows further apart than they are wide (as in a bitmap's memory).
    #[test]
    fn the_picture_given_is_the_same_as_before() {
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
        fn enlarge(img: &Image, k: usize) -> Image {
            let (w, h) = (img.w as usize, img.h as usize);
            let (nw, nh) = (w * k, h * k);
            let mut px = vec![255u8; nw * nh * 4];
            for y in 0..nh {
                let fy = ((y as f32 + 0.5) / k as f32 - 0.5).max(0.0);
                let (y0, ty) = (fy as usize, fy.fract());
                let y1 = (y0 + 1).min(h - 1);
                for x in 0..nw {
                    let fx = ((x as f32 + 0.5) / k as f32 - 0.5).max(0.0);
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
        let (w, h) = (53u32, 300u32);
        let mut seed = 7u32;
        let px = (0..w * h * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as u8
            })
            .collect();
        let img = Image { w, h, px };
        for (n, k) in [(PAD, 1), (PAD, 2), (PAD, 3), (20, 2), (0, 4)] {
            let before = enlarge(&pad(&img, n), k);
            let now = scaled(&img, n, k);
            assert_eq!((now.w, now.h), (before.w, before.h));
            assert!(now.px == before.px, "border {n}, {k} times");
            // (rows 40 bytes further apart: each lands where it is to, and the gaps stay)
            let (row, stride) = (now.w as usize * 4, now.w as usize * 4 + 40);
            let mut out = vec![7u8; stride * (now.h as usize - 1) + row];
            scale_into(&img, n, k, &mut out, stride);
            for (y, want) in before.px.chunks_exact(row).enumerate() {
                assert!(out[y * stride..y * stride + row] == *want, "row {y}");
                assert!(out.get(y * stride + row..(y + 1) * stride).is_none_or(|gap| gap.iter().all(|&b| b == 7)));
            }
        }
    }

    /// How high the lines of text are is found without reading, and decides how much larger the
    /// picture is given: small print three times (twice where that would make too large a
    /// picture), ordinary text twice, large text as it is; twice also where no lines are found
    /// (a blank picture, a single line cut off at both edges).
    #[test]
    fn small_print_is_enlarged_and_large_text_is_not() {
        for dark in [false, true] {
            for (px, times) in [(9.0, 3), (10.0, 3), (11.0, 3), (14.0, 2), (16.0, 2), (20.0, 1), (24.0, 1), (32.0, 1)] {
                let (img, _) = sheet(900, 400, px, dark);
                let h = line_height(&img).expect("lines found") as f32;
                assert!((h - px).abs() <= 2.0, "{px} px text: lines of {h}");
                assert_eq!(times_for(&img), times, "{px} px text, dark {dark}");
            }
        }
        // (a whole screen of small print: three times would be 19 million pixels)
        assert_eq!(times_for(&sheet(1920, 1080, 10.0, false).0), 2);
        let blank = Image { w: 900, h: 400, px: vec![255; 900 * 400 * 4] };
        assert_eq!((line_height(&blank), times_for(&blank)), (None, 2));
        let mut line = Image { w: 900, h: 14, px: vec![255; 900 * 14 * 4] };
        crate::text::draw(&mut line.px, 900, 14, 4, -4, "The quick brown fox jumps over the lazy dog", crate::text::Font::Body, 0x202020, 255, 24.0 / 13.0);
        assert_eq!((line_height(&line), times_for(&line)), (None, 2));
        // (enlarged no further than the reader takes, nor than the most pixels asked for)
        let big = Image { w: 4000, h: 2000, px: vec![255; 4000 * 2000 * 4] };
        assert!(matches!(plan(&big, 10_000, ENLARGED, 0, 3), (PAD, Fit::Times(2))));
        assert!(matches!(plan(&big, 10_000, ENLARGED_QUIETLY, 0, 3), (PAD, Fit::Times(1))));
        assert!(matches!(plan(&big, 3_000, ENLARGED, 0, 2), (PAD, Fit::Smaller)));
        assert!(matches!(plan(&sheet(900, 400, 10.0, false).0, 10_000, ENLARGED, 0, 3), (PAD, Fit::Times(3))));
    }

    /// Windows' own reads small print at least as well as when every picture was read at twice
    /// its size, and ordinary and large text too (made-up pictures of text, light and dark).
    /// Where Windows has no recognition for the user's languages there is nothing to test.
    #[test]
    fn small_print_reads_at_least_as_well_as_before() {
        let Ok(engine) = engine() else {
            eprintln!("Windows has no text recognition here: nothing to test");
            return;
        };
        for dark in [false, true] {
            for px in [9.0, 10.0, 11.0, 16.0, 24.0] {
                let (img, said) = sheet(900, 300, px, dark);
                let read = |t: usize| share(&recognise_with(&engine, &img, ENLARGED, t).unwrap_or(Read::Unavailable), &said);
                let (now, before) = (read(times_for(&img)), read(2));
                assert!(now >= before, "{px} px text, dark {dark}: {now:.3} of the words, before {before:.3}");
            }
        }
    }

    /// A made-up screen of `w` x `h` filled with text of `px` (the regular weight, as on a
    /// screen), in as many columns as fit, and the words on it; `dark`: light grey text on a dark
    /// ground.
    fn sheet(w: u32, h: u32, px: f32, dark: bool) -> (Image, Vec<String>) {
        const LINES: [&str; 8] = [
            "The quick brown fox jumps over the lazy dog",
            "Sharper text recognition reads 1234 words",
            "Copy text from a screenshot with Skyshot",
            "Pack my box with five dozen liquor jugs",
            "Settings Capture History Shortcuts About",
            "Every window remembers where it was left",
            "Invoice 2026 total amount due on delivery",
            "Meeting notes moved to Thursday afternoon",
        ];
        let (ground, ink) = if dark { (0x1e, 0xd8d8d8) } else { (0xff, 0x202020) };
        let mut img = Image { w, h, px: vec![ground; (w * h * 4) as usize] };
        let widest = LINES.iter().map(|l| crate::text::measure_px(l, px).0).max().unwrap_or(0);
        let (col, step) = (widest + (px * 3.0) as i32, (px * 1.6).ceil() as i32);
        let (mut said, mut i) = (Vec::new(), 0);
        let mut x = 24;
        while x == 24 || x + col <= w as i32 {
            let mut y = 20;
            while y + step < h as i32 - 20 {
                let line = LINES[i % LINES.len()];
                crate::text::draw(&mut img.px, w as i32, h as i32, x, y, line, crate::text::Font::Body, ink, 255, px / 13.0);
                said.extend(line.split(' ').map(String::from));
                (i, y) = (i + 3, y + step);
            }
            x += col;
        }
        (img, said)
    }

    /// This process's private memory now and at most so far, in MB.
    fn private_mb() -> (f64, f64) {
        let pid = std::process::id();
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &format!("$p=Get-Process -Id {pid}; '{{0}} {{1}}' -f $p.PrivateMemorySize64, $p.PeakPagedMemorySize64")])
            .output()
            .unwrap();
        let s = String::from_utf8_lossy(&out.stdout);
        let mut n = s.split_whitespace().map(|v| v.parse::<f64>().unwrap_or(0.0) / 1048576.0);
        (n.next().unwrap_or(0.0), n.next().unwrap_or(0.0))
    }

    /// (by hand, one case a run: the peak is the process's) How long Windows' own takes for a
    /// made-up screen full of text and how much memory it needs at most.
    /// `SKYSHOT_TESTS=1 OCR_BENCH=1080|1080-small|dialog-small|4k|4k-small cargo test --release
    /// tests::bench -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench() {
        let case = std::env::var("OCR_BENCH").unwrap_or_else(|_| "1080".into());
        let (w, h, px) = match case.as_str() {
            "4k" => (3840, 2160, 24.0),
            "4k-small" => (3840, 2160, 12.0),
            "dialog-small" => (1200, 800, 11.0),
            "1080-small" => (1920, 1080, 11.0),
            _ => (1920, 1080, 16.0),
        };
        let (img, said) = sheet(w, h, px, false);
        // (the engine made and warmed on a small picture first, as a second reading finds it)
        let _ = recognise(&sheet(300, 60, 16.0, false).0, ENLARGED);
        let (before, _) = private_mb();
        let t = std::time::Instant::now();
        let r = recognise(&img, ENLARGED).unwrap_or(Read::Unavailable);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let (_, peak) = private_mb();
        eprintln!("{case} ({w} x {h}, text {px} px): {ms:.0} ms, {:.3} of {} words; private {before:.0} MB before, peak {peak:.0} MB", share(&r, &said), said.len());
        let t = std::time::Instant::now();
        let times = times_for(&img);
        eprintln!("(read at {times} times, chosen in {:.1} ms)", t.elapsed().as_secs_f32() * 1000.0);
    }

    /// (by hand) How much of the text Windows' own reads at each size of text, as it is, twice
    /// and three times as large, and which `times_for` picks.
    /// `cargo test --release sizes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn sizes() {
        let engine = engine().expect("Windows' own recognition");
        for dark in [false, true] {
            for px in [8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 20.0, 24.0, 32.0] {
                let (img, said) = sheet(1400, 600, px, dark);
                let at = |t: usize| {
                    let s = std::time::Instant::now();
                    let r = share(&recognise_with(&engine, &img, ENLARGED, t).unwrap_or(Read::Unavailable), &said);
                    format!("{r:.3} {:.0} ms", s.elapsed().as_secs_f32() * 1000.0)
                };
                let s = std::time::Instant::now();
                let lh = line_height(&img);
                let est = s.elapsed().as_secs_f32() * 1000.0;
                eprintln!("{}{px:>4} px: lines {lh:?} ({est:.1} ms), picks {}; as it is {}, twice {}, three times {} ({} words)", if dark { "dark " } else { "" }, times_for(&img), at(1), at(2), at(3), said.len());
            }
        }
    }
}
