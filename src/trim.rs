//! Trimming a recording: what both systems share. A recording is cut without being encoded
//! again, so nothing of its picture changes; a cut can therefore fall only where the film can
//! begin (a key frame of an MP4, any frame of a GIF). The trimmed film is a new file beside
//! the recording, which stays as it is. How its window looks: ui/trim.rs. Reading and cutting
//! an MP4 is each system's own; a GIF is read and cut here.

use crate::output::{self, Image};
use crate::rec::{at_work, set_hidden};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// What a trimmed film being written is called meanwhile: a dot first (Skyshot's numbered names
/// do not count it), this, which process writes it, and the film's own ending (both systems'
/// writers of an MP4 go by it).
const PART_HEAD: &str = ".Skyshot trim ";

/// How many are being written now.
static SAVING: AtomicUsize = AtomicUsize::new(0);

/// Writes what is kept of `film` beside it, "Recording 1 (trimmed).mp4", then "(trimmed 2)" and
/// so on: `cut` makes the file, a hidden one, and says whether it is whole; only then it gets
/// its name. Where it is, or None, and then nothing is left of it. (Written under its name, a
/// Skyshot that quit in the middle left a file there that does not play.)
pub fn save(film: &Path, cut: impl FnOnce(&Path) -> bool) -> Option<PathBuf> {
    let ext = film.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let part = output::part_name(film.parent().unwrap_or(Path::new("")), PART_HEAD, &ext);
    SAVING.fetch_add(1, Ordering::SeqCst);
    let at = if cut(&part) && part.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0) { land(&part, film, &ext) } else { None };
    if at.is_none() {
        let _ = std::fs::remove_file(&part);
    }
    SAVING.fetch_sub(1, Ordering::SeqCst);
    at
}

/// A complete cut takes its name only at the final move.
fn land(part: &Path, film: &Path, ext: &str) -> Option<PathBuf> {
    let stem = film.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = |n: u32| film.with_file_name(if n == 1 { format!("{stem} (trimmed){ext}") } else { format!("{stem} (trimmed {n}){ext}") });
    let to = (1..10_000).map(name).find(|p| matches!(p.try_exists(), Ok(false)))?;
    let at = output::settle(part, &to);
    if at == part || !std::fs::metadata(&at).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return None;
    }
    Some(at)
}

/// Hides such a file, once it is there. (On a Mac the dot does.)
pub fn hide_part(part: &Path) {
    if part.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PART_HEAD)) {
        set_hidden(part, true);
    }
}

/// Takes away the half written ones in `dir` that no Skyshot writes any more: a sudden end left
/// them, and the recordings they were cut from are there.
pub fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|n| output::part_of(n, PART_HEAD, &[".mp4", ".gif"])) else { continue };
        let writes = if pid == std::process::id() { SAVING.load(Ordering::SeqCst) > 0 } else { at_work(&e.path(), pid) };
        if !writes {
            let _ = std::fs::remove_file(e.path());
        }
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
    let d = o.read_info(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
    output::canvas_fits(d.width().into(), d.height().into()).then_some(d)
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
/// has no frame. (Here and below a frame that cannot be read is the end: one cut off by a crash
/// or a full disk plays up to there.)
pub fn gif_clip(path: &Path) -> Option<Clip> {
    // Bound the index even for a file made of one-pixel changes.
    const DAY_AT_100_FPS: usize = 24 * 60 * 60 * 100;
    gif_index(path, DAY_AT_100_FPS)
}

fn gif_index(path: &Path, limit: usize) -> Option<Clip> {
    let mut d = gif_reader(path, gif::ColorOutput::Indexed, true)?;
    let (w, h) = (d.width() as u32, d.height() as u32);
    let (mut at, mut keys) = (0u64, Vec::new());
    while let Ok(Some(f)) = d.read_next_frame() {
        if keys.len() == limit { return None; }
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
    while let Ok(Some(f)) = d.read_next_frame() {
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

/// How late a decoded picture may be before preview skips it to catch up.
pub const MAX_LATE: std::time::Duration = std::time::Duration::from_millis(120);

/// Wait for a preview frame without making Stop wait for an entire still picture.
pub fn wait_till(start: std::time::Instant, due: std::time::Duration, stop: &std::sync::atomic::AtomicBool) -> bool {
    // Maximum sleep before checking Stop again, even on a long GIF frame.
    const POLL: std::time::Duration = std::time::Duration::from_millis(10);
    while !stop.load(std::sync::atomic::Ordering::SeqCst) {
        let left = due.saturating_sub(start.elapsed());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(POLL));
    }
    false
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
            break;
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
        if !wait_till(t0, due, stop) {
            return;
        }
        if !each(begins.max(start_ms), Image { w: w as u32, h: h as u32, px: px.clone() }) {
            return;
        }
    }
    // The last picture has a duration too, even when the selection ends inside it.
    wait_till(t0, std::time::Duration::from_millis(at.min(end_ms).saturating_sub(start_ms)), stop);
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
        hide_part(to);
        let file = std::io::BufWriter::new(file);
        let mut e = gif::Encoder::new(file, w, h, &global).ok()?;
        e.set_repeat(gif::Repeat::Infinite).ok()?;
        let (mut at, mut kept) = (0u64, 0u32);
        while let Ok(Some(f)) = d.read_next_frame() {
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
        // The drive may have lost the end since the user selected it.
        if kept == 0 || at < end_ms {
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

    #[test]
    fn giant_gif_canvases_are_refused_before_preview() {
        let d = folder("large canvas");
        let path = d.join("small.gif");
        film(&path, 1, 2, 2, 1);
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[6..10].fill(255);
        std::fs::write(&path, bytes).unwrap();
        // Only ask for pixels after verifying the header check.
        assert!(gif_clip(&path).is_none());
        assert!(gif_frame(&path, 0).is_none());
        assert!(!gif_cut(&path, &d.join("cut.gif"), 0, 10));
    }

    #[test]
    fn a_cut_cannot_claim_a_part_of_the_gif_that_disappeared() {
        let d = folder("shortened");
        let (file, out) = (d.join("film.gif"), d.join("part.gif"));
        film(&file, 8, 16, 16, 25);
        assert!(gif_index(&file, 7).is_none());
        assert_eq!(gif_index(&file, 8).unwrap().keys.len(), 8);
        let end = gif_clip(&file).unwrap().len_ms;
        let data = std::fs::read(&file).unwrap();
        std::fs::write(&file, &data[..data.len() * 2 / 3]).unwrap();
        let left = gif_clip(&file).unwrap().len_ms;
        assert!(left > 250 && left < end);
        assert!(!gif_cut(&file, &out, 250, end));
        assert!(!out.exists());
        assert!(gif_cut(&file, &out, 250, left));
        assert_eq!(gif_clip(&out).unwrap().len_ms, left - 250);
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

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn the_trimmed_film_gets_a_name_of_its_own() {
        let d = folder("names");
        let rec = d.join("Recording 1.mp4");
        std::fs::write(&rec, b"x").unwrap();
        let saved = |film: &Path| save(film, |to| std::fs::write(to, b"y").is_ok()).unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(saved(&rec), "Recording 1 (trimmed).mp4");
        assert_eq!(saved(&rec), "Recording 1 (trimmed 2).mp4");
        assert_eq!(saved(&rec), "Recording 1 (trimmed 3).mp4");
        // (a name without an ending)
        assert_eq!(saved(&d.join("film")), "film (trimmed)");
        assert_eq!(names(&d), ["Recording 1 (trimmed 2).mp4", "Recording 1 (trimmed 3).mp4", "Recording 1 (trimmed).mp4", "Recording 1.mp4", "film (trimmed)"]);
        assert!(is_gif(&d.join("a.GIF")) && !is_gif(&rec) && !is_gif(&d.join("gif")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_trim_with_no_output_cannot_claim_a_saved_file() {
        let d = folder("no output");
        let original = d.join("Recording.mp4");
        std::fs::write(&original, b"the film").unwrap();
        let absent = save(&original, |_| true);
        let empty = save(&original, |part| std::fs::write(part, []).is_ok());
        assert_eq!((absent, empty), (None, None));
        assert_eq!(names(&d), ["Recording.mp4"]);
        assert_eq!(std::fs::read(original).unwrap(), b"the film");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// While a trimmed film is written there is no file under its name: ended in the middle
    /// (Skyshot quits, the person logs off) it leaves only a hidden one, which the next start
    /// takes away. One that is being written then stays, and one that failed leaves nothing.
    #[test]
    fn a_half_written_trim_is_never_under_a_good_name() {
        let d = folder("half");
        let rec = d.join("Recording 1.mp4");
        std::fs::write(&rec, b"x").unwrap();
        let mut meanwhile = Vec::new();
        let at = save(&rec, |to| {
            std::fs::write(to, b"half").unwrap();
            // (what another Skyshot left, which ended in the middle of one)
            std::fs::write(d.join(".Skyshot trim 4000000001-0.mp4"), b"half").unwrap();
            sweep(&d);
            meanwhile = names(&d);
            to.exists()
        });
        assert_eq!(meanwhile.len(), 2, "{meanwhile:?}");
        assert!(meanwhile[0].starts_with(".Skyshot trim ") && meanwhile[1] == "Recording 1.mp4", "{meanwhile:?}");
        assert_eq!(at, Some(d.join("Recording 1 (trimmed).mp4")));
        assert_eq!(save(&rec, |to| std::fs::write(to, b"half").is_err()), None);
        assert_eq!(names(&d), ["Recording 1 (trimmed).mp4", "Recording 1.mp4"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Only Skyshot's own half written files are taken away, by their whole name, and no two of
    /// them have the same.
    #[test]
    fn only_its_own_half_written_files_are_swept() {
        let d = folder("parts");
        let own = output::part_name(&d, PART_HEAD, ".mp4");
        assert_ne!(own, output::part_name(&d, PART_HEAD, ".mp4"));
        // (of a Skyshot that is gone)
        let own = own.file_name().unwrap().to_string_lossy().replace(&format!("{}-", std::process::id()), "4000000001-");
        let gone = [d.join(own), d.join(format!("{PART_HEAD}4000000001-7.gif"))];
        let stay = ["-notes.txt", "-7.txt", "-7.mp4.txt", "-.mp4", "-0123456789abcdef0.mp4", " 7.mp4", "-7 (2).mp4"].map(|n| d.join(format!("{PART_HEAD}4000000001{n}")));
        gone.iter().chain(&stay).for_each(|p: &PathBuf| std::fs::write(p, b"x").unwrap());
        sweep(&d);
        assert!(!gone.iter().any(|p| p.exists()) && stay.iter().all(|p| p.exists()), "{:?}", names(&d));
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

    /// A GIF cut off in the middle (a crash, a full disk) is one up to there: its length, its
    /// pictures and a cut of it. Trim did not open it.
    #[test]
    fn a_gif_without_its_end_is_one_up_to_there() {
        let d = folder("broken");
        let (p, out) = (d.join("a.gif"), d.join("a (trimmed).gif"));
        film(&p, 8, 60, 40, 25);
        let all = std::fs::read(&p).unwrap();
        for part in [0.9, 0.55] {
            std::fs::write(&p, &all[..(all.len() as f64 * part) as usize]).unwrap();
            let c = gif_clip(&p).expect("it plays up to where it broke");
            let n = c.keys.len();
            assert!((3..8).contains(&n) && c.len_ms == n as u64 * 250, "{n} frames");
            let last = gif_frame(&p, 60_000).expect("its last picture");
            assert_eq!(colour(&last), colour(&gif_frame(&p, c.keys[n - 1]).unwrap()));
            assert!(gif_cut(&p, &out, 250, c.len_ms));
            assert_eq!(gif_clip(&out).unwrap().keys.len(), n - 1);
            std::fs::remove_file(&out).unwrap();
        }
        // (nothing but its head)
        std::fs::write(&p, &all[..20]).unwrap();
        assert!(gif_clip(&p).is_none() && gif_frame(&p, 0).is_none() && !gif_cut(&p, &out, 0, 100) && !out.exists());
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
    fn a_stop_during_a_long_gif_still_suppresses_the_next_picture() {
        let d = folder("stop in a still");
        let p = d.join("still.gif");
        film(&p, 2, 6, 4, 50);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut times = Vec::new();
        std::thread::scope(|scope| {
            let (begun, wait) = std::sync::mpsc::channel();
            let signal = &stop;
            scope.spawn(move || {
                if wait.recv_timeout(std::time::Duration::from_secs(3)).is_ok() {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    signal.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            });
            gif_play(&p, 0, 1000, &stop, |ms, _| {
                times.push(ms);
                let _ = begun.send(());
                true
            });
        });
        let _ = std::fs::remove_dir_all(d);
        assert_eq!(times, [0], "a picture arrived after Stop");
    }

    #[test]
    fn preview_keeps_the_last_gif_picture_until_the_end_handle() {
        let d = folder("last picture");
        let p = d.join("still.gif");
        film(&p, 1, 6, 4, 50);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let t0 = std::time::Instant::now();
        let mut times = Vec::new();
        gif_play(&p, 120, 320, &stop, |ms, _| {
            times.push(ms);
            true
        });
        let shown = t0.elapsed();
        let _ = std::fs::remove_dir_all(d);
        assert_eq!(times, [120]);
        assert!(shown >= std::time::Duration::from_millis(190), "the last picture ended at {shown:?}");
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
            let q = rec.picture(true).unwrap();
            q.copy_from_slice(&pic);
            assert!(rec.push(std::time::Duration::from_millis(k as u64 * 200)));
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
