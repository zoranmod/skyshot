//! Trimming a recording: what both systems share. A recording is cut without being encoded
//! again, so nothing of its picture changes; a cut can therefore fall only where the film can
//! begin (a key frame of an MP4, any frame of a GIF). The trimmed film is a new file beside
//! the recording, which stays as it is. How its window looks: ui/trim.rs. Reading and cutting
//! an MP4 is each system's own; a GIF is read and cut here.

use crate::output::Image;
use std::path::{Path, PathBuf};

/// What is known of a recording before it is trimmed.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub len_ms: u64,
    pub w: u32,
    pub h: u32,
    /// The moments a cut may fall on, in milliseconds, rising, the first one 0. (The end of
    /// the film is one more, and is not listed.)
    pub keys: Vec<u64>,
}

impl Clip {
    /// Every moment a handle may stand on: the keys and the end.
    pub fn stops(&self) -> Vec<u64> {
        let mut v: Vec<u64> = self.keys.iter().copied().filter(|k| *k < self.len_ms).collect();
        if v.first() != Some(&0) {
            v.insert(0, 0);
        }
        v.push(self.len_ms);
        v.dedup();
        v
    }
}

/// The stop nearest to `ms`.
pub fn snap(ms: u64, stops: &[u64]) -> u64 {
    stops.iter().copied().min_by_key(|k| k.abs_diff(ms)).unwrap_or(0)
}

/// A moment as the window says it: "0:03.2", "12:40.0".
pub fn clock(ms: u64) -> String {
    let tenths = (ms + 50) / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// A length as the window says it: "8.8 s", "1:12.4".
pub fn length(ms: u64) -> String {
    let tenths = (ms + 50) / 100;
    if tenths < 600 {
        format!("{}.{} s", tenths / 10, tenths % 10)
    } else {
        clock(ms)
    }
}

/// Where the trimmed film goes: beside the recording, "Recording 1 (trimmed).mp4", then
/// "(trimmed 2)" and so on; never a name that is taken.
pub fn out_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem} (trimmed){ext}") } else { format!("{stem} (trimmed {n}){ext}") };
        let to = path.with_file_name(name);
        if !to.exists() || n >= 10_000 {
            return to;
        }
        n += 1;
    }
}

/// Whether the file is a GIF by its name.
pub fn is_gif(path: &Path) -> bool {
    path.extension().map(|e| e.to_string_lossy().eq_ignore_ascii_case("gif")).unwrap_or(false)
}

fn gif_reader(path: &Path, output: gif::ColorOutput, skip: bool) -> Option<gif::Decoder<std::io::BufReader<std::fs::File>>> {
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(output);
    o.skip_frame_decoding(skip);
    o.read_info(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()
}

/// How long a frame shows, in milliseconds (a frame that names no time shows a tenth of a
/// second, as browsers show it).
fn shows(delay: u16) -> u64 {
    if delay == 0 {
        100
    } else {
        delay as u64 * 10
    }
}

/// A GIF's length, size and the start of each of its frames. None when it cannot be read or
/// has no frame.
pub fn gif_clip(path: &Path) -> Option<Clip> {
    let mut d = gif_reader(path, gif::ColorOutput::Indexed, true)?;
    let (w, h) = (d.width() as u32, d.height() as u32);
    let (mut at, mut keys) = (0u64, Vec::new());
    while let Some(f) = d.read_next_frame().ok()? {
        keys.push(at);
        at += shows(f.delay);
    }
    (!keys.is_empty() && w > 0 && h > 0).then_some(Clip { len_ms: at, w, h, keys })
}

/// The picture a GIF shows at `ms`.
pub fn gif_frame(path: &Path, ms: u64) -> Option<Image> {
    let mut d = gif_reader(path, gif::ColorOutput::RGBA, false)?;
    let (w, h) = (d.width() as usize, d.height() as usize);
    let mut px = vec![0u8; w * h * 4];
    let (mut at, mut any) = (0u64, false);
    while let Some(f) = d.read_next_frame().ok()? {
        // (each frame lies over what was shown before it, where it is not see-through)
        let (fw, fh, l, t) = (f.width as usize, f.height as usize, f.left as usize, f.top as usize);
        for y in 0..fh.min(h.saturating_sub(t)) {
            for x in 0..fw.min(w.saturating_sub(l)) {
                let s = &f.buffer[(y * fw + x) * 4..(y * fw + x) * 4 + 4];
                if s[3] != 0 {
                    let i = ((t + y) * w + l + x) * 4;
                    px[i..i + 4].copy_from_slice(&[s[2], s[1], s[0], 255]);
                }
            }
        }
        any = true;
        at += shows(f.delay);
        if at > ms {
            break;
        }
    }
    any.then_some(Image { w: w as u32, h: h as u32, px })
}

/// Plays a GIF from `start_ms` to `end_ms`: each of its pictures in that part, as it is shown
/// (each laid over the ones before it), with the moment it begins, at its own time. Stops when
/// `stop` is set, or when `each` says false.
pub fn gif_play(path: &Path, start_ms: u64, end_ms: u64, stop: &std::sync::atomic::AtomicBool, mut each: impl FnMut(u64, Image) -> bool) {
    use std::sync::atomic::Ordering;
    let Some(mut d) = gif_reader(path, gif::ColorOutput::RGBA, false) else { return };
    let (w, h) = (d.width() as usize, d.height() as usize);
    let mut px = vec![0u8; w * h * 4];
    let t0 = std::time::Instant::now();
    let mut at = 0u64;
    while let Ok(Some(f)) = d.read_next_frame() {
        if stop.load(Ordering::SeqCst) || at >= end_ms {
            return;
        }
        let (fw, fh, l, t) = (f.width as usize, f.height as usize, f.left as usize, f.top as usize);
        for y in 0..fh.min(h.saturating_sub(t)) {
            for x in 0..fw.min(w.saturating_sub(l)) {
                let s = &f.buffer[(y * fw + x) * 4..(y * fw + x) * 4 + 4];
                if s[3] != 0 {
                    let i = ((t + y) * w + l + x) * 4;
                    px[i..i + 4].copy_from_slice(&[s[2], s[1], s[0], 255]);
                }
            }
        }
        let begins = at;
        at += shows(f.delay);
        if at <= start_ms {
            continue;
        }
        // (at its own time, counted from where the part begins)
        let due = std::time::Duration::from_millis(begins.max(start_ms) - start_ms);
        if let Some(wait) = due.checked_sub(t0.elapsed()) {
            std::thread::sleep(wait);
        }
        if !each(begins.max(start_ms), Image { w: w as u32, h: h as u32, px: px.clone() }) {
            return;
        }
    }
}

/// Writes the frames of a GIF that begin in [start_ms, end_ms) into a new GIF, as they are:
/// their data is copied, not read and made again, so not a pixel and not a colour changes.
/// Only a first frame that holds part of the picture (a Skyshot recording writes only what
/// changed) is made again: the whole picture as it showed there, matched to a palette of its
/// own. False when it could not be done; then no file is left. A file that already has the
/// name is somebody's: it is never written over or removed.
pub fn gif_cut(from: &Path, to: &Path, start_ms: u64, end_ms: u64) -> bool {
    let Ok(file) = std::fs::OpenOptions::new().write(true).create_new(true).open(to) else { return false };
    let done = (|| -> Option<()> {
        let mut d = gif_reader(from, gif::ColorOutput::Indexed, true)?;
        let (w, h) = (d.width(), d.height());
        let global: Vec<u8> = d.global_palette().map(|p| p.to_vec()).unwrap_or_default();
        let file = std::io::BufWriter::new(file);
        let mut e = gif::Encoder::new(file, w, h, &global).ok()?;
        e.set_repeat(gif::Repeat::Infinite).ok()?;
        let (mut at, mut kept) = (0u64, 0u32);
        while let Some(f) = d.read_next_frame().ok()? {
            let begins = at;
            at += shows(f.delay);
            if begins < start_ms {
                continue;
            }
            if begins >= end_ms {
                break;
            }
            if kept == 0 && (f.left != 0 || f.top != 0 || f.width != w || f.height != h || f.transparent.is_some()) {
                // (the picture as it shows there: this frame laid over those before it)
                let img = gif_frame(from, begins)?;
                let px = img.px.chunks_exact(4).map(|p| (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32).collect();
                let (whole, _) = crate::gifenc::Maker::new(w as usize, h as usize).frame(px);
                let mut whole = whole?;
                whole.delay = f.delay;
                e.write_frame(&whole).ok()?;
            } else {
                e.write_lzw_pre_encoded_frame(f).ok()?;
            }
            kept += 1;
        }
        if kept == 0 {
            return None;
        }
        let file = e.into_inner().ok()?.into_inner().ok()?;
        file.sync_all().ok()
    })();
    if done.is_none() {
        let _ = std::fs::remove_file(to);
    }
    done.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("skyshot-trim-tests-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A GIF of `n` frames, w x h, each one a single colour of its own, each shown `delay`
    /// hundredths of a second.
    fn film(path: &Path, n: u8, w: u16, h: u16, delay: u16) {
        let mut e = gif::Encoder::new(std::fs::File::create(path).unwrap(), w, h, &[]).unwrap();
        e.set_repeat(gif::Repeat::Infinite).unwrap();
        for i in 0..n {
            let mut rgba: Vec<u8> = [10 + i * 20, 200 - i * 15, 40 + i * 7, 255].repeat(w as usize * h as usize);
            let mut f = gif::Frame::from_rgba_speed(w, h, &mut rgba, 20);
            f.delay = delay;
            e.write_frame(&f).unwrap();
        }
    }

    fn colour(img: &Image) -> [u8; 3] {
        [img.px[2], img.px[1], img.px[0]]
    }

    #[test]
    fn a_moment_and_a_length_are_said_in_tenths() {
        assert_eq!(clock(0), "0:00.0");
        assert_eq!(clock(3_240), "0:03.2");
        assert_eq!(clock(59_960), "1:00.0");
        assert_eq!(clock(760_000), "12:40.0");
        assert_eq!(length(8_800), "8.8 s");
        assert_eq!(length(72_400), "1:12.4");
    }

    #[test]
    fn a_handle_stands_on_the_nearest_stop() {
        let c = Clip { len_ms: 3_500, w: 10, h: 10, keys: vec![0, 1_000, 2_000, 3_000] };
        let stops = c.stops();
        assert_eq!(stops, vec![0, 1_000, 2_000, 3_000, 3_500]);
        assert_eq!(snap(0, &stops), 0);
        assert_eq!(snap(499, &stops), 0);
        assert_eq!(snap(501, &stops), 1_000);
        assert_eq!(snap(3_300, &stops), 3_500);
        assert_eq!(snap(99_999, &stops), 3_500);
        // (keys that do not start at 0, or reach the end, still give 0 and the end once)
        let c = Clip { len_ms: 2_000, w: 1, h: 1, keys: vec![500, 2_000] };
        assert_eq!(c.stops(), vec![0, 500, 2_000]);
    }

    #[test]
    fn the_trimmed_film_gets_a_name_of_its_own() {
        let d = folder("names");
        let rec = d.join("Recording 1.mp4");
        std::fs::write(&rec, b"x").unwrap();
        let a = out_path(&rec);
        assert_eq!(a.file_name().unwrap().to_string_lossy(), "Recording 1 (trimmed).mp4");
        std::fs::write(&a, b"x").unwrap();
        let b = out_path(&rec);
        assert_eq!(b.file_name().unwrap().to_string_lossy(), "Recording 1 (trimmed 2).mp4");
        std::fs::write(&b, b"x").unwrap();
        assert_eq!(out_path(&rec).file_name().unwrap().to_string_lossy(), "Recording 1 (trimmed 3).mp4");
        // (a name without an ending)
        assert_eq!(out_path(&d.join("film")).file_name().unwrap().to_string_lossy(), "film (trimmed)");
        assert!(is_gif(&d.join("a.GIF")) && !is_gif(&rec) && !is_gif(&d.join("gif")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_gif_says_its_length_and_where_each_frame_begins() {
        let d = folder("clip");
        let p = d.join("a.gif");
        film(&p, 6, 40, 30, 25);
        let c = gif_clip(&p).expect("read");
        assert_eq!((c.w, c.h, c.len_ms), (40, 30, 1_500));
        assert_eq!(c.keys, vec![0, 250, 500, 750, 1_000, 1_250]);
        assert!(gif_clip(&d.join("none.gif")).is_none());
        std::fs::write(d.join("bad.gif"), b"not a gif").unwrap();
        assert!(gif_clip(&d.join("bad.gif")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_gif_shows_the_frame_of_its_moment() {
        let d = folder("frame");
        let p = d.join("a.gif");
        film(&p, 4, 8, 6, 50);
        let at = |ms| colour(&gif_frame(&p, ms).unwrap());
        assert_ne!(at(0), at(500));
        assert_eq!(at(0), at(499));
        assert_eq!(at(500), at(999));
        assert_ne!(at(1_000), at(1_500));
        // (past the end: the last frame)
        assert_eq!(at(1_500), at(60_000));
        let i = gif_frame(&p, 0).unwrap();
        assert_eq!((i.w, i.h, i.px.len()), (8, 6, 8 * 6 * 4));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_gif_plays_its_part_in_order_and_on_time() {
        let d = folder("play");
        let p = d.join("a.gif");
        film(&p, 8, 6, 4, 5);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let t0 = std::time::Instant::now();
        let mut seen = Vec::new();
        gif_play(&p, 100, 300, &stop, |ms, img| {
            seen.push((ms, img.w, t0.elapsed().as_millis()));
            true
        });
        assert_eq!(seen.iter().map(|s| s.0).collect::<Vec<_>>(), vec![100, 150, 200, 250]);
        assert!(seen.iter().all(|s| s.1 == 6));
        // (the last is shown about 150 ms after the first)
        assert!(seen[3].2 >= 120, "{seen:?}");
        // (stopped: nothing more)
        let mut n = 0;
        gif_play(&p, 0, 400, &stop, |_, _| {
            n += 1;
            n < 2
        });
        assert_eq!(n, 2);
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        gif_play(&p, 0, 400, &stop, |_, _| panic!("played while stopped"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A recording's GIF holds whole pictures only now and then (each frame is what changed):
    /// a cut beginning at a frame of part of the picture begins with the whole picture as it
    /// showed there, and every frame after it shows as it did.
    #[test]
    fn a_cut_gif_that_begins_on_part_of_the_picture_shows_it_whole() {
        let d = folder("cut-part");
        let (p, out) = (d.join("a.gif"), d.join("a (trimmed).gif"));
        let (w, h) = (96usize, 64usize);
        let mut rec = crate::gifenc::Recorder::new(std::fs::File::create(&p).unwrap(), w as u16, h as u16).unwrap();
        let mut pic = vec![0x20_40_80u32; w * h];
        for k in 0..8usize {
            // (a square moving over a still background: every frame after the first is a part)
            for y in 10..30 {
                for x in k * 8..k * 8 + 20 {
                    pic[y * w + x] = [0xff_c0_00, 0x00_c0_ff][k % 2];
                }
            }
            let mut q = rec.picture(true).unwrap();
            q.copy_from_slice(&pic);
            assert!(rec.push(q, std::time::Duration::from_millis(k as u64 * 200)));
        }
        rec.finish(std::time::Duration::from_millis(1_600)).unwrap();
        assert!(gif_cut(&p, &out, 600, 1_400));
        let c = gif_clip(&out).expect("the cut film reads");
        assert_eq!(c.keys, [0, 200, 400, 600]);
        for i in 0..4 {
            let (a, b) = (gif_frame(&out, i * 200).unwrap(), gif_frame(&p, 600 + i * 200).unwrap());
            assert!(a.px == b.px, "frame {i} differs");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_cut_gif_holds_exactly_the_frames_asked_for_unchanged() {
        let d = folder("cut");
        let (p, out) = (d.join("a.gif"), d.join("a (trimmed).gif"));
        film(&p, 8, 20, 10, 20);
        assert!(gif_cut(&p, &out, 400, 1_200));
        let c = gif_clip(&out).expect("the cut film reads");
        assert_eq!((c.w, c.h, c.len_ms, c.keys.len()), (20, 10, 800, 4));
        // (its frames are the recording's frames 2 to 5, pixel for pixel)
        for i in 0..4u64 {
            let (a, b) = (gif_frame(&out, i * 200).unwrap(), gif_frame(&p, 400 + i * 200).unwrap());
            assert_eq!(a.px, b.px, "frame {i} changed");
        }
        // (the recording is as it was)
        assert_eq!(gif_clip(&p).unwrap().keys.len(), 8);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_cut_that_cannot_be_made_leaves_no_file_and_replaces_none() {
        let d = folder("refuse");
        let (p, out) = (d.join("a.gif"), d.join("out.gif"));
        film(&p, 4, 8, 8, 10);
        // (nothing begins in the span)
        assert!(!gif_cut(&p, &out, 5_000, 6_000));
        assert!(!out.exists());
        // (a name that is taken is never written over)
        std::fs::write(&out, b"somebody's").unwrap();
        assert!(!gif_cut(&p, &out, 0, 400));
        assert_eq!(std::fs::read(&out).unwrap(), b"somebody's");
        let _ = std::fs::remove_dir_all(&d);
    }
}
