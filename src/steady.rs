//! What a recording does when the computer does something in the middle of it: a screen goes,
//! the drive fills, the microphone is taken out. Only the decisions, the same on both systems
//! and tested without either; what tells of each, and what follows, is in each system's own
//! `rec.rs`.

/// Why a recording ended before it was stopped, or could not be saved: what its note says.
/// (Every failure used to say "Try a smaller area", a full disk too, and the file was deleted.)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// Nothing went wrong.
    Fine = 0,
    /// It failed before its first picture: mostly an area the encoder does not take.
    Setup = 1,
    DiskFull = 2,
    /// It failed halfway: the drive, the graphics driver or the encoder stopped working.
    Broke = 3,
    /// The system stopped giving the screen's pictures (the Mac's `stream:didStopWithError:`),
    /// or the screen filmed is no longer where it was (Windows, which films on: `screen_gone`).
    ScreenGone = 4,
    /// The recordings folder takes no file from Skyshot. (Windows: on a Mac nothing is recorded
    /// then, and the note says no more than that.)
    Refused = 5,
}

impl Why {
    pub fn from_code(n: isize) -> Why {
        [Why::Fine, Why::Setup, Why::DiskFull, Why::Broke, Why::ScreenGone, Why::Refused].into_iter().find(|w| *w as isize == n).unwrap_or(Why::Setup)
    }
}

/// What there is of a recording once it is over. Only `Nothing` may be deleted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Not one picture was written into its file.
    Nothing = 0,
    Plays = 1,
    /// Something was recorded, and it could not be read now: a drive that failed for a moment, a
    /// film broken off. It stays under its own name.
    Unsure = 2,
}

impl Outcome {
    /// What there is of one that broke off. `framed`: a picture was written; `plays` and `empty`
    /// (`empty_film`) are asked only where that matters.
    pub fn of(framed: bool, plays: impl FnOnce() -> bool, empty: impl FnOnce() -> bool) -> Outcome {
        match framed {
            true if plays() => Outcome::Plays,
            true if !empty() => Outcome::Unsure,
            _ => Outcome::Nothing,
        }
    }

    pub fn from_code(n: usize) -> Outcome {
        [Outcome::Nothing, Outcome::Plays].into_iter().find(|l| *l as usize == n).unwrap_or(Outcome::Unsure)
    }
}

/// Whether it is certain that nothing was recorded into the file `film`: it is not there, or has
/// no byte in it.
pub fn empty_film(film: &std::path::Path) -> bool {
    match std::fs::metadata(film) {
        Ok(m) => m.len() == 0,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// What is said of a recording that is kept though nobody knows whether it plays: (title, line).
pub fn unsure_note(why: Why, film: &std::path::Path) -> (&'static str, String) {
    let name = film.file_name().unwrap_or_default().to_string_lossy();
    ("The recording may not play", format!("{}It is kept in the recordings folder as {name}.", if why == Why::DiskFull { "The disk is full. " } else { "" }))
}

/// What the note says of a recording that ended for `why`, saved (`kept`, up to where it broke)
/// or not: (title, line). None when nothing went wrong.
pub fn ended_note(why: Why, kept: bool) -> Option<(&'static str, &'static str)> {
    Some(match (why, kept) {
        (Why::Fine, _) => return None,
        (Why::DiskFull, true) => (crate::ui::thumb::EARLY, "The disk is full. What was recorded until then is saved."),
        (Why::DiskFull, false) => ("The recording could not be saved", "The disk is full. Free some space, then record again."),
        (Why::Broke, true) => (crate::ui::thumb::EARLY, "The drive, the graphics driver or the video encoder stopped working. What was recorded until then is saved."),
        (Why::Broke, false) => ("The recording could not be saved", "The drive, the graphics driver or the video encoder stopped working. Try again; if it stays, restart Skyshot."),
        (Why::ScreenGone, true) => (crate::ui::thumb::EARLY, "The screen went away. What was recorded until then is saved."),
        (Why::ScreenGone, false) => ("The recording could not be saved", "The screen went away before anything was recorded."),
        (Why::Refused, _) => ("The recording could not be saved", "Skyshot may not write to the recordings folder. Choose another in Settings."),
        (Why::Setup, _) => ("Skyshot", "The recording could not be saved. Try a smaller area."),
    })
}

/// Finalizing an MP4 closes the encoder. A delayed disk error can still arrive on flush.
/// A scanner can deny a second write handle after a successful close. In that case a film
/// that can be read in full has no evidence of a failed write.
pub fn sync_film(path: &std::path::Path, plays: impl FnOnce() -> bool) -> std::io::Result<()> {
    use std::io::ErrorKind;
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(file) => file.sync_all(),
        Err(e) if (e.kind() == ErrorKind::PermissionDenied || sharing_violation(&e)) && plays() => Ok(()),
        Err(e) => Err(e),
    }
}

fn sharing_violation(error: &std::io::Error) -> bool {
    // ERROR_SHARING_VIOLATION is not mapped to PermissionDenied on every Windows toolchain.
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && error.raw_os_error() == Some(SHARING_VIOLATION)
}

/// How a Mac recording ended: whether its film is kept, and why it ended. Kept is every film
/// with a picture whose file was written to its end (`written`), whatever stopped it: the
/// stream that macOS ended (`stopped`, its error's code) leaves a good film behind, and was
/// deleted with it. Of one that was not, whether it `plays` is asked (a GIF does, up to where it
/// broke), or is `empty`. `failed`: a picture could not be written, or the drive had no room for
/// more; `low_space`: the disk is full.
#[cfg(any(target_os = "macos", test))]
pub fn ended(frames: u64, written: bool, plays: impl FnOnce() -> bool, empty: impl FnOnce() -> bool, stopped: Option<isize>, failed: bool, low_space: bool) -> (Outcome, Why) {
    let left = Outcome::of(frames > 0, || written || plays(), empty);
    let kept = left == Outcome::Plays;
    let why = match stopped {
        _ if (failed || !written) && low_space => Why::DiskFull,
        // A failed last write takes precedence even when the screen also went away.
        _ if kept && (!written || failed) => Why::Broke,
        Some(USER_STOPPED) if kept => Why::Fine,
        Some(_) if kept || frames == 0 => Why::ScreenGone,
        _ if kept => Why::Fine,
        _ if frames > 0 => Why::Broke,
        _ => Why::Setup,
    };
    (left, why)
}

/// macOS's own "Stop Sharing" (SCStreamErrorUserStopped), as a stream's error says it.
#[cfg(any(target_os = "macos", test))]
pub const USER_STOPPED: isize = -3817;

/// After the screens changed, they stand this long as they are before a recording is asked
/// whether its own went away: a program that fills the screen may switch its resolution and
/// back, and a dock may lose a screen for a moment.
#[cfg(windows)]
pub const SCREENS_SETTLE_MS: u32 = 2000;

/// Whether the screen under a recording went away: one that the `area` lay on is gone, stands
/// elsewhere, or no longer holds the part of the area it held. The screens (what the system
/// calls each, and its place) as the recording began and `now`. Windows films a place, not a
/// screen: what is on none is black in the film, or it is another part of the desktop.
#[cfg(any(windows, test))]
pub fn screen_gone(area: crate::ui::overlay::R, was: &[(String, crate::ui::overlay::R)], now: &[(String, crate::ui::overlay::R)]) -> bool {
    was.iter().any(|(name, s)| {
        let (l, t, r, b) = (area.l.max(s.l), area.t.max(s.t), area.r.min(s.r), area.b.min(s.b));
        let holds = |n: &crate::ui::overlay::R| (n.l, n.t) == (s.l, s.t) && r <= n.r && b <= n.b;
        l < r && t < b && !now.iter().any(|(other, n)| other == name && holds(n))
    })
}

/// A Mac recording's microphone that gave nothing for this long (seconds recorded) is gone:
/// unplugged, or its headphones taken out. One that is there gives packets all the time, also
/// in silence, and nothing else tells Skyshot that it went.
#[cfg(any(target_os = "macos", test))]
const MIC_GONE_S: f64 = 3.0;
/// Another is asked for this often while there is none (headphones answer after a second or
/// two).
#[cfg(any(target_os = "macos", test))]
const MIC_AGAIN_S: f64 = 6.0;

/// A Mac recording's microphone, watched by when it gives sound (seconds of the film).
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
pub struct MicWatch {
    heard: Option<f64>,
    /// Closed at this moment to be opened anew, and whether it was.
    closed: Option<f64>,
    opened: bool,
}

#[cfg(any(target_os = "macos", test))]
impl MicWatch {
    /// A packet of its sound ended here.
    pub fn heard(&mut self, film: f64) {
        self.heard = Some(self.heard.map_or(film, |h| h.max(film)));
        (self.closed, self.opened) = (None, false);
    }

    /// Whether it is gone, the film being `film` long. (One that gave nothing from the start is
    /// another matter: it is not allowed, or there is none.)
    pub fn gone(&self, film: f64) -> bool {
        self.heard.is_some_and(|h| film - h > MIC_GONE_S)
    }

    /// Asked a few times a second while the recording runs: whether the microphone is to be
    /// closed now (false) or, the next time, opened again (true: the one chosen or, that being
    /// gone, the default one).
    pub fn turn(&mut self, film: f64) -> Option<bool> {
        if !self.gone(film) {
            return None;
        }
        match self.closed {
            Some(_) if !self.opened => self.opened = true,
            Some(at) if film - at < MIC_AGAIN_S => return None,
            _ => (self.closed, self.opened) = (Some(film), false),
        }
        Some(self.opened)
    }
}

/// What is said, once, at the start after Skyshot ended suddenly: the recordings that waited
/// for a place and are in their folder now (where each is, whether it plays), none thrown away.
/// (title, line), the line being where it is.
pub fn found_note(films: &[(std::path::PathBuf, bool)]) -> Option<(String, String)> {
    let play = films.iter().all(|f| f.1);
    Some(match films {
        [] => return None,
        [(at, _)] => ((if play { "Recording recovered" } else { "Unfinished recording found" }).into(), at.to_string_lossy().into_owned()),
        [(at, _), ..] => (
            format!("{} {}", films.len(), if play { "recordings recovered" } else { "unfinished recordings found" }),
            at.parent().unwrap_or(at).to_string_lossy().into_owned(),
        ),
    })
}

/// A drive with less room than this left is (nearly) full: what failed on it, failed for that.
const LOW_SPACE: u64 = 32 << 20;

/// An MP4 plays only with its index, which is written last: a recording stops while the drive
/// still has room for it (some 3 MB for each hour, and what is written until the stop). On a
/// drive that was full to the end the whole film was lost.
const INDEX_ROOM: u64 = 16 << 20;
/// How often that is looked at.
pub(crate) const ROOM_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether a drive with `free` bytes left (None when it does not say) is full.
pub fn low_space(free: Option<u64>) -> bool {
    free.is_some_and(|n| n < LOW_SPACE)
}

/// Whether a recording on it has to stop now, to be finished.
fn no_room(free: Option<u64>) -> bool {
    free.is_some_and(|n| n < INDEX_ROOM)
}

/// A recording's look at the room its drive has left, a film's and a GIF's alike.
pub struct Room(std::time::Instant);

impl Default for Room {
    fn default() -> Room {
        Room(std::time::Instant::now())
    }
}

impl Room {
    /// Asked at every picture: whether the recording has to stop now. `free` is asked once in
    /// `ROOM_EVERY`.
    pub fn is_gone(&mut self, free: impl FnOnce() -> Option<u64>) -> bool {
        let due = self.0.elapsed() >= ROOM_EVERY;
        if due {
            self.0 = std::time::Instant::now();
        }
        due && no_room(free())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A film is stopped only where it is then said to be for a full disk, and not on a drive
    /// that does not tell what it has left.
    #[test]
    fn seeded_interruptions_keep_written_frames_and_watch_the_microphone() {
        let mut watch = MicWatch::default();
        let (mut elapsed, mut last, mut next, mut opening) = (0u64, None, 0, false);
        for n in crate::samples(0xb2c4_0123).take(12_000) {
            elapsed += match n % 5 { 0 => 0, 1 => 3_600_000, _ => (n % 2000) as u64 };
            if n & 8 == 0 {
                last = Some(elapsed);
                watch.heard(elapsed as f64 / 1000.);
                next = elapsed + 3001;
                opening = false;
            }
            let action = watch.turn(elapsed as f64 / 1000.);
            let gone = last.is_some_and(|t| elapsed - t > 3000);
            if !gone || (!opening && elapsed < next) {
                assert_eq!(action, None, "case {n}");
            } else {
                assert_eq!(action, Some(opening), "case {n}");
                if !opening { next = elapsed + 6000; }
                opening = !opening;
            }
            let (frames, written, plays) = ((n % 8) as u64, n & 16 != 0, n & 32 != 0);
            let failed = n & 64 != 0;
            let low = n & 128 != 0;
            let stop = (n & 256 != 0).then_some(USER_STOPPED);
            let (kept, why) = ended(frames, written, || plays, || false, stop, failed, low);
            assert_eq!(kept == Outcome::Nothing, frames == 0);
            assert_eq!(kept == Outcome::Plays, frames > 0 && (written || plays));
            if (failed || !written) && low { assert_eq!(why, Why::DiskFull); }
        }
    }

    #[test]
    fn a_recording_stops_while_its_drive_has_room_for_the_end() {
        assert!(no_room(Some(INDEX_ROOM - 1)) && low_space(Some(INDEX_ROOM - 1)));
        assert!(!no_room(Some(INDEX_ROOM)) && low_space(Some(INDEX_ROOM)));
        assert!(!low_space(Some(LOW_SPACE)) && !no_room(None) && !low_space(None));
    }

    /// A Mac film with a picture, written to its end, is kept whatever ended it (B16: a display
    /// unplugged, the lid closed, "Stop Sharing" deleted a good film), and the note says what
    /// it was: nothing for "Stop Sharing", which is a stop.
    #[test]
    fn a_film_the_system_ended_is_kept_and_says_why() {
        let asked = || -> bool { panic!("written to its end, or without a picture: not asked") };
        assert_eq!(ended(900, true, asked, || false, None, false, false), (Outcome::Plays, Why::Fine));
        assert_eq!(ended(900, true, asked, || false, Some(-3815), false, false), (Outcome::Plays, Why::ScreenGone));
        assert_eq!(ended(900, true, asked, || false, Some(-3817), false, false), (Outcome::Plays, Why::Fine));
        // (one picture could not be written, the file was all the same)
        assert_eq!(ended(900, true, asked, || false, None, true, false), (Outcome::Plays, Why::Broke));
        // (nothing that plays: gone only when it is certain that nothing is there)
        assert_eq!(ended(900, false, || false, || true, None, true, true), (Outcome::Nothing, Why::DiskFull));
        assert_eq!(ended(900, false, || false, || false, Some(-3815), false, false), (Outcome::Unsure, Why::Broke));
        assert_eq!(ended(900, false, || false, || false, None, true, true), (Outcome::Unsure, Why::DiskFull));
        assert_eq!(ended(0, true, asked, || false, Some(-3815), false, false), (Outcome::Nothing, Why::ScreenGone));
        assert_eq!(ended(0, true, asked, || false, None, false, false), (Outcome::Nothing, Why::Setup));
        assert_eq!(ended(0, false, asked, || false, None, true, true), (Outcome::Nothing, Why::DiskFull));
        // (not written to its end, and it plays up to there: on a full disk it was thrown away)
        assert_eq!(ended(900, false, || true, || false, None, true, true), (Outcome::Plays, Why::DiskFull));
        assert_eq!(ended(900, false, || true, || false, None, false, false), (Outcome::Plays, Why::Broke));
        assert_eq!(ended(900, false, || true, || false, Some(USER_STOPPED), false, false), (Outcome::Plays, Why::Broke));
        assert_eq!(ended(900, false, || true, || false, Some(-3815), false, false), (Outcome::Plays, Why::Broke));
        assert!(ended_note(Why::ScreenGone, true).unwrap().1.contains("is saved"));
        assert!(!ended_note(Why::Broke, false).unwrap().1.contains("is saved"));
    }

    /// A file is empty only when nothing at all is in it; whatever else it is, it is kept, and the
    /// person is told where.
    #[test]
    fn what_may_be_a_film_is_never_empty() {
        let film = std::env::temp_dir().join(format!("skyshot-unsure-{}.mp4", std::process::id()));
        let _ = std::fs::remove_file(&film);
        assert!(empty_film(&film));
        std::fs::write(&film, b"").unwrap();
        assert!(empty_film(&film));
        std::fs::write(&film, [7; 500]).unwrap();
        assert!(!empty_film(&film) && film.exists());
        let _ = std::fs::remove_file(&film);
        assert_eq!([0, 1, 2, 3].map(Outcome::from_code), [Outcome::Nothing, Outcome::Plays, Outcome::Unsure, Outcome::Unsure]);
        let (title, line) = unsure_note(Why::DiskFull, std::path::Path::new("x/Recording 5.mp4"));
        assert!(title.contains("may not play") && line == "The disk is full. It is kept in the recordings folder as Recording 5.mp4.", "{line}");
    }

    /// What a sudden end left behind is said with where it is, and never as saved when it does
    /// not play.
    #[test]
    fn a_film_left_behind_is_said_with_its_place() {
        let film = |n: &str, plays| (std::path::PathBuf::from("films").join(n), plays);
        assert_eq!(found_note(&[]), None);
        let (title, line) = found_note(&[film("Recording 3.mp4", true)]).unwrap();
        assert!(title == "Recording recovered" && line.ends_with("Recording 3.mp4"));
        assert_eq!(found_note(&[film("a.mp4", false)]).unwrap().0, "Unfinished recording found");
        assert_eq!(found_note(&[film("a.mp4", true), film("b.mp4", false)]).unwrap(), ("2 unfinished recordings found".into(), "films".into()));
    }

    /// A recording ends when a screen it films is unplugged, moved or made too small for it, and
    /// goes on when another one is, or when its own changes and still holds the whole area.
    #[test]
    fn a_recording_ends_when_its_screen_goes() {
        use crate::ui::overlay::R;
        let screen = |name: &str, l, t, w, h| (name.to_string(), R { l, t, r: l + w, b: t + h });
        let (one, two) = (screen("1", 0, 0, 2560, 1440), screen("2", 2560, 200, 1920, 1080));
        let was = [one.clone(), two.clone()];
        let (on_one, on_two) = (R { l: 100, t: 100, r: 900, b: 700 }, R { l: 2560, t: 200, r: 4480, b: 1280 });
        let both = R { l: 2000, t: 300, r: 3000, b: 900 };
        let gone = |area, now: &[_]| screen_gone(area, &was, now);
        for area in [on_one, on_two, both] {
            assert!(!gone(area, &[two.clone(), one.clone()]), "the same, counted anew");
            assert!(gone(area, &[]), "none is left");
        }
        // (the second one's cable is pulled)
        assert_eq!([on_one, on_two, both].map(|a| gone(a, std::slice::from_ref(&one))), [false, true, true]);
        // (put to the other side of the first, whose place stays)
        assert_eq!([on_one, on_two, both].map(|a| gone(a, &[one.clone(), screen("2", -1920, 0, 1920, 1080)])), [false, true, true]);
        // (the two change places: each area is another part of the desktop)
        assert!(gone(on_one, &[screen("1", 1920, 0, 2560, 1440), screen("2", 0, 0, 1920, 1080)]));
        // (a smaller resolution: an area that is still all on the screen is filmed on)
        let small = [screen("1", 0, 0, 1280, 720), two.clone()];
        assert_eq!([on_one, on_two].map(|a| gone(a, &small)), [false, false]);
        assert!(gone(R { r: 1300, ..on_one }, &small));
        // (an area that lay partly on no screen from the start)
        let edge = R { l: 3000, t: 0, r: 3600, b: 600 };
        assert!(!gone(edge, &was) && gone(edge, std::slice::from_ref(&one)));
    }

    /// A Mac's microphone that gives nothing more is closed and opened anew, every few seconds
    /// until one is heard again; one that is heard, or never was, is left alone.
    #[test]
    fn a_microphone_that_went_is_asked_for_until_one_is_heard() {
        let mut m = MicWatch::default();
        assert!(!m.gone(60.0) && m.turn(60.0).is_none(), "it never came");
        let turns = |m: &mut MicWatch, from: i32, to: i32| -> Vec<(f64, bool)> { (from * 4..to * 4).filter_map(|n| m.turn(n as f64 / 4.0).map(|on| (n as f64 / 4.0, on))).collect() };
        for s in 0..20 {
            m.heard(s as f64);
            assert!(turns(&mut m, s, s + 1).is_empty());
        }
        // (gone at 19 s)
        assert!(!m.gone(21.9) && m.gone(22.1));
        assert_eq!(turns(&mut m, 19, 30), [(22.25, false), (22.5, true), (28.25, false), (28.5, true)]);
        // (another is heard)
        m.heard(30.0);
        assert!(!m.gone(31.0) && turns(&mut m, 30, 33).is_empty());
        // (and that one goes too)
        assert_eq!(turns(&mut m, 33, 34), [(33.25, false), (33.5, true)]);
    }
}

/// The part of an area (x, y, w, h) that one screen can give: which of the `screens` has the
/// larger part of it, that part, and whether anything of the area is left out. None when it is
/// on none of them. (A Mac recording has one screen's stream: an area over two of them filmed
/// one, and the rest of the picture was empty.)
#[cfg(any(target_os = "macos", test))]
pub fn on_one_screen(area: [f64; 4], screens: &[[f64; 4]]) -> Option<(usize, [f64; 4], bool)> {
    let [x, y, w, h] = area;
    let part = |s: &[f64; 4]| {
        let (l, t) = (x.max(s[0]), y.max(s[1]));
        [l, t, (x + w).min(s[0] + s[2]) - l, (y + h).min(s[1] + s[3]) - t]
    };
    let mut best: Option<(usize, [f64; 4])> = None;
    for (i, p) in screens.iter().map(part).enumerate().filter(|(_, p)| p[2] > 0.0 && p[3] > 0.0) {
        if best.is_none_or(|(_, b)| p[2] * p[3] > b[2] * b[3]) {
            best = Some((i, p));
        }
    }
    // (less than a point over the edge is a rounding, and nothing to speak of)
    best.map(|(i, p)| (i, p, w - p[2] >= 1.0 || h - p[3] >= 1.0))
}

    /// An area over two screens is cut to the one with its larger part, and that is known; one
    /// on a single screen stays as it is.
    #[test]
    fn an_area_over_two_screens_is_cut_to_the_larger_part() {
        // (the second one beside the first, higher and smaller)
        let screens = [[0.0, 0.0, 1440.0, 900.0], [1440.0, -200.0, 1000.0, 600.0]];
        assert_eq!(on_one_screen([100.0, 100.0, 400.0, 300.0], &screens), Some((0, [100.0, 100.0, 400.0, 300.0], false)));
        assert_eq!(on_one_screen([1340.0, 100.0, 400.0, 200.0], &screens), Some((1, [1440.0, 100.0, 300.0, 200.0], true)));
        assert_eq!(on_one_screen([1140.0, 100.0, 400.0, 200.0], &screens), Some((0, [1140.0, 100.0, 300.0, 200.0], true)));
        // (its middle on neither screen: below the smaller one)
        assert_eq!(on_one_screen([1400.0, 350.0, 900.0, 500.0], &screens), Some((1, [1440.0, 350.0, 860.0, 50.0], true)));
        assert_eq!(on_one_screen([1200.5, 0.0, 240.0, 100.0], &screens), Some((0, [1200.5, 0.0, 239.5, 100.0], false)));
        assert_eq!(on_one_screen([5000.0, 0.0, 100.0, 100.0], &screens), None);
    }
