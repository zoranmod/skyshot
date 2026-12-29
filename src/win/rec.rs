//! Screen recording: the selected area to an H.264 MP4 (Media Foundation), with a frame around
//! the area and a small stop control while it runs. Both are hidden from the recording itself
//! where the system can leave windows out of captures (`count::left_out`); where it cannot,
//! the frame lies outside the area and the control is put beside the area where there is room.
//! With no room it stands over the area all the same and is in the recording (issue #12: the
//! timer and Stop always show); the first time, a note above it says so.

use crate::glass::Layer;
use super::overlay::Again;
use crate::ui::overlay::R;
use crate::ui::overlay::count::{self, Handoff};
use crate::ui::recpill::{self, button_at_xy, Button, PH, PM};
use crate::{output, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::thread::JoinHandle;
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_REC_DONE: u32 = WM_APP + 2;
const FPS: u32 = crate::filmsize::FPS;

struct Rec {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// What the recording thread came to (saved, and why it ended), once it is done: for the end
    /// of a session, which cannot wait for `WM_REC_DONE` (`session_end`).
    done: Arc<std::sync::Mutex<Option<(Outcome, Why)>>>,
    path: PathBuf,
    frame: HWND,
    pill: HWND,
    layer: Layer,
    pos: (i32, i32),
    started: Instant,
    scale: f32,
    hover: Option<Button>,
    /// How lit Pause, Stop and the two sounds' buttons are with the pointer on them (0 to 1,
    /// eased in 90 ms).
    hot: [f32; 4],
    /// How high each sound's bars stand (its level, risen at once and fallen gently).
    bars: [f32; 2],
    /// The round button held down: firmer until it is let go, then easing back.
    press: crate::ui::anim::Press<Button>,
    /// How far the Pause / Play glyph has crossed to the state's own (1: there).
    swap: f32,
    /// When the control was last drawn (its easing goes by the time between frames).
    last: Instant,
    /// The note above the control that it is in the recording, and since when (shown once,
    /// `IN_FILM_S`).
    note: Option<(super::count::Pane, Instant)>,
    stopping: bool,
    /// Pause and resume clicks sent to the recording thread.
    paused: Arc<Pauses>,
    paused_since: Option<Instant>,
    paused_total: std::time::Duration,
    /// Held from the start of the recording until its file is written: an installer that is
    /// about to replace the program sees it and waits (see `recording_somewhere`).
    busy: HANDLE,
    /// Started at the end of a countdown: the control flows out of the countdown's shape, from
    /// its place to its own, while the red frame draws itself round the area.
    intro: Option<Intro>,
    /// Begun by a countdown: the overlay comes back over the area once it is saved.
    again: Option<Again>,
    /// What it films, and the screens as it began; whether that went away (`screens_are`).
    area: R,
    screens: Vec<(String, R)>,
    screen_gone: bool,
}

/// The way from a countdown into a recording: since when, the countdown's shape, the thin
/// windows the frame draws itself in, the area, and how far round its edge the frame begins
/// (the point nearest the countdown).
struct Intro {
    t0: Instant,
    from: Handoff,
    strips: [super::count::Pane; 4],
    area: (i32, i32, i32, i32),
    start: f32,
}

/// How long the control takes to flow out of the countdown, and the frame to draw itself (s);
/// with less motion both only fade in, in `INTRO_FADE`.
const INTRO: f32 = 0.42;
const INTRO_FRAME: f32 = 0.25;
const INTRO_FADE: f32 = 0.16;
/// How long the control takes to leave once the file is written, as the note comes in (s).
const LEAVE: f32 = 0.16;
/// The timers of the control's window: the clock, the frames of the way in, of the way out, and
/// of its glyph and buttons easing.
const T_CLOCK: usize = 1;
const T_INTRO: usize = 2;
const T_LEAVE: usize = 3;
const T_EASE: usize = 4;

/// How the stop control starts: where it stands, whether it is in the recording (over the
/// area and in captures), and whether it may flow out of the countdown's shape on its way there.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Plan {
    pos: (i32, i32),
    in_film: bool,
    intro: bool,
}

/// Where the control (`ww` by `wh`) for a recording of the area (l, t, r, b) on the screen `m`
/// goes, as `hand::place` puts the control of scrolling by hand: under the area, else above it,
/// else inside it at its bottom; but where the control is in captures (`left_out` false)
/// beside the area, and with no room anywhere else inside at its bottom all the same, in the
/// recording: the timer and Stop always show (issue #12). A control in captures does not flow
/// out of the countdown either: on its way it crossed the area while it was being recorded.
fn plan(area: (i32, i32, i32, i32), m: (i32, i32, i32, i32), ww: i32, wh: i32, left_out: bool, after_count: bool) -> Plan {
    let (x, y, spot) = crate::ui::hand::place(area, m, ww, wh, left_out);
    Plan { pos: (x, y), in_film: spot == crate::ui::hand::Spot::Aside, intro: after_count && left_out }
}

/// The plan for the control's own window `pill`, asked first whether it is left out of captures.
fn pill_plan(pill: HWND, area: (i32, i32, i32, i32), m: (i32, i32, i32, i32), ww: i32, wh: i32, after_count: bool) -> Plan {
    plan(area, m, ww, wh, super::count::left_out(pill), after_count)
}

/// How long the note that the control is in the recording stays (s).
const IN_FILM_S: u64 = 4;

/// The control on its way out: its window and picture, where it stands, its scale, since when.
struct Leaving {
    pill: HWND,
    layer: Layer,
    pos: (i32, i32),
    scale: f32,
    t0: Instant,
}

/// The name of the mark a recording copy of Skyshot holds, in this user's session.
const BUSY: &str = "Local\\Skyshot_Recording";

/// The name of the mark an installer holds while it replaces the program.
pub const INSTALLING: &str = "Local\\Skyshot_Installing";

/// Whether a mark of this name is held by some program in this session. (One that may not be
/// opened is there all the same: an installer runs with more rights than this program.)
fn held(name: &str) -> bool {
    unsafe {
        let h = windows_sys::Win32::System::Threading::OpenMutexW(0x0010_0000 /* SYNCHRONIZE */, 0, wide(name).as_ptr());
        if h.is_null() {
            return GetLastError() == 5; // ERROR_ACCESS_DENIED
        }
        CloseHandle(h);
        true
    }
}

/// Whether any copy of Skyshot in this session is recording or still writing a recording.
pub fn recording_somewhere() -> bool {
    held(BUSY)
}

const REC: crate::ui::lit::Control<Rec> = crate::ui::lit::Control(&CURRENT);
thread_local! {
    static CURRENT: crate::ui::lit::Window<Rec> = const { crate::ui::lit::Window::empty() };
    /// A film's writer made ready for the area being chosen (`prepare`).
    static READY: RefCell<Option<mf::Ready>> = const { RefCell::new(None) };
    static LEAVING: RefCell<Option<Leaving>> = const { RefCell::new(None) };
    /// The overlay that comes back once the control has left (`wrap_up`).
    static BACK: std::cell::Cell<Option<Again>> = const { std::cell::Cell::new(None) };
}

pub fn active() -> bool {
    REC.with(|r| r.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// A film's writer, made ready ahead of its recording (`prepare`, `take_ready`).
pub type Ready = mf::Ready;

/// The size of the film of an area: even, as the encoder wants it.
fn film_size(l: i32, t: i32, r: i32, b: i32) -> (i32, i32) {
    ((r - l) & !1, (b - t) & !1)
}

/// The area (l, t, r, b) is likely to be recorded soon (chosen in the overlay opened for
/// video, or counted down to): the film's writer is made for its size now, on the thread that
/// will record it, so that Record starts at once rather than some 0.4 s later. A writer made
/// for another size or sound goes. Nothing is made while a recording runs, while the program is
/// being replaced, or in tests that do not ask for it.
pub fn prepare(l: i32, t: i32, r: i32, b: i32) {
    let (w, h) = film_size(l, t, r, b);
    if w < 32 || h < 32 || active() || held(INSTALLING) {
        return;
    }
    // (a test drives the overlay without meaning to make films in the Videos folder)
    if (cfg!(test) || crate::test_mode()) && crate::test_env("SKYSHOT_REC_FAKE").is_none() {
        return;
    }
    if READY.with(|c| c.borrow().as_ref().is_some_and(|r| r.matches(w, h))) {
        return;
    }
    unprepare();
    // (into a hidden file of its own in the recordings folder: no "Recording 5.mp4" shows
    // there until something is recorded, and the film is renamed on the same disk at the end)
    let Ok(dir) = output::videos_place() else { return };
    let ready = mf::prepare(&dir, w, h);
    READY.with(|c| *c.borrow_mut() = ready);
}

/// Whether a recording plays: an MP4, or a GIF.
fn plays(film: &std::path::Path) -> bool {
    if crate::trim::is_gif(film) { crate::trim::gif_clip(film).is_some() } else { super::film::clip(film).is_some() }
}

/// What a GIF's recording came to: what there is of it, and why it ended. One that was not
/// written to its end plays up to where it broke.
fn gif_end(written: Result<(), i32>, film: &std::path::Path, first: &AtomicBool) -> (Outcome, Why) {
    match written {
        // The GIF header and trailer can be written without a single picture.
        Ok(()) if !first.load(Ordering::SeqCst) => (Outcome::Nothing, Why::Setup),
        Ok(()) => (Outcome::Plays, Why::Fine),
        Err(code) => {
            let framed = first.load(Ordering::SeqCst);
            (Outcome::of(framed, || plays(film), || empty_film(film)), why_of(code, low_space(film), framed))
        }
    }
}

/// A prepared writer already has a file of its own. Give a GIF or an
/// unprepared film the same protection until the encoder has closed it.
fn write_recording(to: &std::path::Path, ready: bool, write: impl FnOnce(&std::path::Path) -> (Outcome, Why)) -> (Outcome, Why) {
    if ready {
        return write(to);
    }
    let dir = to.parent().unwrap_or_else(|| std::path::Path::new(""));
    let part = mf::part_name(dir, crate::trim::is_gif(to));
    let result = write(&part);
    if !mf::land(&part, to) && result.0 == Outcome::Plays {
        return (Outcome::Nothing, Why::Broke);
    }
    result
}

pub use mf::{move_new, set_hidden};
pub(crate) use mf::encoded_size;
pub(crate) use mf::is_part;

/// Whether another program still writes `part`. (Which has it open then: Windows says that
/// better than the program's number.)
pub fn at_work(part: &std::path::Path, _pid: u32) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).share_mode(0).open(part).is_err()
}

/// Recordings that a sudden end had left waiting were found (`FOUND`), and are to be said.
pub const WM_REC_FOUND: u32 = WM_APP + 10;
static FOUND: std::sync::Mutex<Vec<(PathBuf, bool)>> = std::sync::Mutex::new(Vec::new());

/// How old a hidden file in the recordings folder must be before it is taken for left behind
/// where that is not certain (an empty one may be a film just made ready).
const LEFT_AGE: std::time::Duration = std::time::Duration::from_secs(60);

/// Looks, on a thread of its own, at what a Skyshot which ended suddenly left in the recordings
/// folder: the hidden files of films made ready go (`mf::prepare`; older than `LEFT_AGE`: one
/// that another Skyshot is using now is not, and could not be removed while open anyway), half
/// written trims too, and a film whose save dialog was still up is put back under its name and
/// said, once (`found`). One that could not be had yet (a virus scanner reads it) is looked at
/// until it can be moved, with a longer wait between attempts.
pub fn sweep_parts_later() {
    let tray = crate::tray_hwnd() as isize;
    std::thread::spawn(move || {
        let Ok(dir) = output::videos_place() else { return };
        mf::sweep_parts(&dir, LEFT_AGE);
        crate::trim::sweep(&dir);
        retry(&dir, std::thread::sleep, recording_somewhere, |films, pending| {
            PENDING.lock().unwrap_or_else(|e| e.into_inner()).extend(pending);
            FOUND.lock().unwrap_or_else(|e| e.into_inner()).extend(films);
            crate::post_sure(tray as HWND, WM_REC_FOUND, 0, 0);
        });
    });
}

/// A scanner may hold the file for minutes. Back off between attempts, up to this interval.
const RETRY_LIMIT: std::time::Duration = std::time::Duration::from_secs(300);
static PENDING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Only the parts already here at startup are candidates. A writer that starts while the
/// folder is being read owns its part until it has finished moving it to its final name.
fn retry(dir: &std::path::Path, mut sleep: impl FnMut(std::time::Duration), mut busy: impl FnMut() -> bool,
         mut say: impl FnMut(Vec<(PathBuf, bool)>, Vec<PathBuf>)) {
    let recording = busy();
    let mut parts = mf::pending(dir);
    let mut wait = LEFT_AGE;
    let mut told = false;
    let mut first = true;
    loop {
        let mut films = output::put_waiting_back(dir, plays);
        let mut pending = Vec::new();
        parts.retain(|p| !empty_film(p) && !p.symlink_metadata().is_ok_and(|m| !m.is_file()));
        if !(first && recording) && !busy() {
            parts.retain(|part| {
                if at_work(part, 0) || busy() {
                    return true;
                }
                // Move once, without replacing anything. Copying a locked part can leave
                // two copies, both reported again on the next pass.
                let mut at = dir.join(output::numbered(dir, "Recording", "mp4"));
                if !move_new(part, &at) {
                    return true;
                }
                set_hidden(&at, false);
                let play = plays(&at);
                if !play {
                    let other = dir.join(output::numbered(dir, "Unfinished recording", "mp4"));
                    if move_new(&at, &other) {
                        at = other;
                    }
                }
                films.push((at, play));
                false
            });
            if !told && !parts.is_empty() && !busy() {
                pending = parts.clone();
                told = true;
            }
        }
        if !films.is_empty() || !pending.is_empty() {
            say(films, pending);
        }
        if parts.is_empty() && !output::any_waiting(dir) {
            return;
        }
        sleep(wait);
        first = false;
        wait = (wait * 2).min(RETRY_LIMIT);
    }
}

/// `WM_REC_FOUND`: says what was found, and where.
pub fn found() {
    let pending = std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()));
    for path in pending {
        crate::notify("Waiting to recover a recording", &path.to_string_lossy());
    }
    let films = std::mem::take(&mut *FOUND.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some((title, line)) = crate::steady::found_note(&films) {
        crate::notify(&title, &line);
    }
}

/// The writer made ready is not needed (the overlay closed without recording): it goes, and
/// its file with it.
pub fn unprepare() {
    let old = READY.with(|c| c.borrow_mut().take());
    drop(old);
}

/// The writer made ready, for the recording about to start (`start_with`): taken before the
/// overlay closes, which would throw it away.
pub fn take_ready() -> Option<Ready> {
    READY.with(|c| c.borrow_mut().take())
}

#[cfg(test)]
thread_local! {
    /// For the tests: the system makes no window for the recording's control (on this thread).
    static NO_CONTROL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts recording the rectangle (screen coordinates), as an MP4 or as an animated GIF; an
/// MP4 with the writer made ready for it (`prepare`) when it fits.
///
/// At the end of a countdown (`from`: its shape as it stood at zero) the recording starts at
/// once all the same, and what shows of it arrives from the countdown: the control flows out
/// of the shape and travels to its place, and the frame draws itself round the area. Neither
/// is in the recording.
pub fn start_with(l: i32, t: i32, r: i32, b: i32, gif: bool, from: Option<Handoff>, ready: Option<Ready>) {
    if active() {
        return;
    }
    // (the program is being replaced: a recording begun now would be cut short)
    if held(INSTALLING) {
        crate::notify("Skyshot is being updated", "Record again once the new version has started.");
        return;
    }
    // (the control of the recording before, if it is still on its way out, goes now, and
    // the overlay that was to come back after it does not)
    BACK.with(|b| b.set(None));
    leave_now();
    // (the sounds it records, for its control: a GIF has none)
    let c = crate::config::get();
    crate::ui::recpill::SOUNDS.reset([c.rec_sound && !gif, c.rec_mic && !gif]);
    let (w, h) = film_size(l, t, r, b);
    // (made for this film: its size and its sound; any other goes, its file with it)
    let ready = ready.filter(|r| !gif && r.matches(w, h));
    if w < 32 || h < 32 {
        crate::notify("Skyshot", "That area is too small to record.");
        return;
    }
    // (a portable copy records into its own folder or not at all: one that cannot be made is
    // said before anything is recorded)
    if let Err(dir) = output::videos_place() {
        output::unavailable(&dir);
        return;
    }
    unsafe {
        let s = if crate::oneshot() { GetDpiForSystem() as f32 / 96.0 } else { crate::scale_at((l + r) / 2, (t + b) / 2) };
        let hinst = GetModuleHandleW(null_mut());
        let (c_frame, c_pill) = (wide("SkyshotRecFrame"), wide("SkyshotRecPill"));
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = hinst;
            wc.lpszClassName = c_frame.as_ptr();
            RegisterClassW(&wc);
            wc.lpfnWndProc = Some(wndproc);
            wc.lpszClassName = c_pill.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
            RegisterClassW(&wc);
        });

        // A red frame just outside the recorded area; the mouse goes through it.
        let g = (4.0 * s).ceil() as i32;
        let frame = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            c_frame.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            l - g,
            t - g,
            w + 2 * g,
            h + 2 * g,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if !frame.is_null() {
            // (in captures or not, it lies just outside the area and is clear inside it; asked
            // and looked at all the same: where the system cannot leave it out, the request
            // would blacken all of it in the recording, the area too)
            super::count::left_out(frame);
            if let Some(mut layer) = Layer::new(w + 2 * g, h + 2 * g) {
                let (lw, lh) = (layer.w, layer.h);
                recpill::render_frame(layer.bytes(), lw, lh, g, w, h, s);
                layer.present(frame, l - g, t - g, 255);
            }
            // (after a countdown it is shown once it has drawn itself: `Rec::intro_frame`)
            if from.is_none() {
                ShowWindow(frame, SW_SHOWNOACTIVATE);
            }
        }

        // The stop control: under the area, or above it, or inside it at the bottom.
        let (ww, wh) = (((recpill::pill_w() + 2.0 * PM) * s).round() as i32, ((PH + 2.0 * PM) * s).round() as i32);
        let rc = RECT { left: l, top: t, right: r, bottom: b };
        // (the recording's card will fly in from its area)
        super::thumb::film_area(l, t, r, b);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        let pill = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            c_pill.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            l,
            b,
            ww,
            wh,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        #[cfg(test)]
        let pill = if NO_CONTROL.get() { null_mut() } else { pill };
        // (where it goes depends on whether it is in captures: asked first, and looked at)
        let shy = pill_plan(pill, (l, t, r, b), (m.left, m.top, m.right, m.bottom), ww, wh, from.is_some());
        let (px, py) = shy.pos;
        let from = from.filter(|_| shy.intro);
        // (with no way in from the countdown the frame stands at once, as after none)
        if from.is_none() && !frame.is_null() {
            ShowWindow(frame, SW_SHOWNOACTIVATE);
        }
        let Some(layer) = Layer::new(ww, wh).filter(|_| !pill.is_null()) else {
            // (never a recording without its Stop: nothing will be recorded, and the frame and the
            // control go too)
            for w in [frame, pill] {
                if !w.is_null() {
                    DestroyWindow(w);
                }
            }
            // (a test shows no note)
            #[cfg(not(test))]
            {
                crate::sound::play(crate::sound::Sound::Error);
                crate::notify("Skyshot", "The recording could not be started.");
            }
            return;
        };
        // (the countdown's windows, if any were in captures, are gone from the screen before the
        // first frame is taken: the screen is drawn once more without them)
        if from.is_some() && !super::count::all_left_out() {
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
        }

        let path = output::begin_film(if gif { "gif" } else { "mp4" });
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(Pauses::default());
        let first = Arc::new(AtomicBool::new(false));
        let (stop2, paused2, first2, path2, tray) = (stop.clone(), paused.clone(), first.clone(), path.clone(), crate::tray_hwnd() as isize);
        let done = Arc::new(std::sync::Mutex::new(None));
        let done2 = done.clone();
        // (the sound chosen now, chips included: the film's thread does not see the settings)
        let sources = mf::Sources::chosen();
        let thread = std::thread::spawn(move || {
            let (left, why) = write_recording(&path2, ready.is_some() && !gif, |file| {
                if gif {
                    gif_end(gif_rec::record(l, t, w, h, file, &stop2, &paused2, &first2), file, &first2)
                } else {
                    let made = match ready {
                        Some(r) => r.record(l, t, file, stop2.clone(), paused2.clone(), first2.clone(), sources),
                        None => mf::record(l, t, w, h, file, &stop2, &paused2, &first2, sources),
                    };
                    match made {
                        Ok(()) => (Outcome::Plays, Why::Fine),
                        // (what was recorded until it broke stays, and is said to be saved when it can
                        // be played)
                        Err(e) => {
                            let at = mf::landed_at(file);
                            (Outcome::of(e.framed, || plays(&at), || empty_film(&at)), e.why)
                        }
                    }
                }
            });
            // (over, with or without a frame: whatever waits for the first need not)
            first2.store(true, Ordering::SeqCst);
            *done2.lock().unwrap_or_else(|e| e.into_inner()) = Some((left, why));
            crate::post_sure(tray as HWND, WM_REC_DONE, left as usize, why as isize);
        });

        let mut rec = Rec {
            busy: windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, wide(BUSY).as_ptr()),
            stop,
            thread: Some(thread),
            done,
            path,
            frame,
            pill,
            layer,
            pos: (px, py),
            started: Instant::now(),
            scale: s,
            hover: None,
            hot: [0.0; 4],
            bars: [0.0; 2],
            press: crate::ui::anim::Press::new(),
            swap: 1.0,
            last: Instant::now(),
            note: None,
            stopping: false,
            paused,
            paused_since: None,
            paused_total: std::time::Duration::ZERO,
            again: None,
            area: R { l, t, r: l + w, b: t + h },
            screens: screens(),
            screen_gone: false,
            intro: from.map(|from| {
                use super::count::Pane;
                Intro { t0: Instant::now(), from, strips: [Pane::new(true), Pane::new(true), Pane::new(true), Pane::new(true)], area: (l, t, w, h), start: count::box_near(l as f32, t as f32, w as f32, h as f32, from.x as f32, from.y as f32) }
            }),
        };
        let arriving = rec.intro.is_some();
        if arriving {
            rec.intro_frame();
        } else {
            rec.render();
        }
        REC.with(|c| *c.borrow_mut() = Some(rec));
        if gif || !c.rec_sound { crate::sound::play(crate::sound::Sound::RecordStart); }
        if !pill.is_null() {
            // (always shown, also where it is in the recording: never a recording without its
            // timer and Stop. The first time it is in one, a note above it says so)
            ShowWindow(pill, SW_SHOWNOACTIVATE);
            if shy.in_film && !c.rec_in_film_seen {
                crate::config::update(|c| c.rec_in_film_seen = true);
                REC.with(|r| r.borrow_mut().as_mut().map(|r| r.in_film_note((m.left, m.right))));
            }
            SetTimer(pill, T_CLOCK, 250, None);
            if arriving {
                SetTimer(pill, T_INTRO, 7, None);
            }
        }
    }
}

/// The recording that runs was begun by a countdown: once it is saved, the overlay comes back
/// over `a` (`wrap_up`).
pub fn come_back(a: Again) {
    REC.with(|c| c.borrow_mut().as_mut().map(|r| r.again = Some(a)));
}

/// Every screen: what Windows calls it, and its place.
fn screens() -> Vec<(String, R)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, rc: *mut RECT, lp: LPARAM) -> BOOL {
        let mut mi: MONITORINFOEXW = zeroed();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(m, &mut mi as *mut _ as *mut MONITORINFO);
        let len = mi.szDevice.iter().position(|c| *c == 0).unwrap_or(mi.szDevice.len());
        let rc = &*rc;
        (*(lp as *mut Vec<(String, R)>)).push((String::from_utf16_lossy(&mi.szDevice[..len]), R { l: rc.left, t: rc.top, r: rc.right, b: rc.bottom }));
        1
    }
    let mut all: Vec<(String, R)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(each), &mut all as *mut _ as LPARAM);
    }
    all
}

/// The tray's window's timer: the screens changed a while ago (`screens_settled`).
pub const T_SCREENS: usize = 98;

/// The screens changed: once they have stood as they are for a moment, it is looked at whether
/// the recording's own is still there.
pub fn screens_changed() {
    if active() {
        unsafe {
            SetTimer(crate::tray_hwnd(), T_SCREENS, crate::steady::SCREENS_SETTLE_MS, None);
        }
    }
}

/// `T_SCREENS`: they have. (Not while the computer is locked: it turns its screens off then, and
/// has them again. The timer goes on until it is back.)
pub fn screens_settled() {
    if active() && locked() {
        return;
    }
    unsafe {
        KillTimer(crate::tray_hwnd(), T_SCREENS);
    }
    screens_are(&screens());
}

/// Whether another desktop than the person's own is on the screen, one that no program may
/// open: the computer is locked, or Windows asks for an administrator.
fn locked() -> bool {
    const DESKTOP_READOBJECTS: u32 = 1;
    unsafe {
        let d = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if !d.is_null() {
            CloseDesktop(d);
        }
        d.is_null()
    }
}

/// The screens are `now`: a recording whose own is gone ends, and says so.
fn screens_are(now: &[(String, R)]) {
    // The settling timer has already stopped. Keep this display list if the
    // notification arrived inside a call to the window manager.
    if REC.with(|c| c.try_borrow_mut().is_err()) {
        let screens = now.to_vec();
        REC.when_busy(move || screens_are(&screens));
        return;
    }
    let gone = REC.with(|c| {
        let mut g = c.try_borrow_mut().ok()?;
        let r = g.as_mut().filter(|r| !r.stopping)?;
        r.screen_gone = crate::steady::screen_gone(r.area, &r.screens, now);
        Some(r.screen_gone)
    });
    if gone == Some(true) {
        stop();
    }
}

/// Asks the recording to finish; `finished` follows once the file is written.
pub fn stop() {
    if REC.when_busy(stop) {
        return;
    }
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                r.stop.store(true, Ordering::SeqCst);
                r.stopping = true;
                r.render();
            }
        }
    });
}

/// A recording was saved: its card in the corner, with its first picture, Trim and its
/// folder (thumb.rs). When no picture of it can be read, the note with the Trim button.
fn saved(path: &std::path::Path, why: Why) {
    // (a test sees it saved, and no card is shown)
    #[cfg(test)]
    if seen_saved(path) {
        return;
    }
    let p = path.to_path_buf();
    // (Media Foundation is used on a thread of its own, not on the one with the windows)
    let first = if crate::trim::is_gif(path) { crate::trim::gif_frame(path, 0) } else { std::thread::spawn(move || super::film::frame(&p, 0)).join().ok().flatten() };
    match first {
        Some(img) => {
            super::thumb::fly_from_film();
            super::thumb::show_film(output::recording_title(crate::ui::thumb::film_title(why)), img, path)
        }
        None => super::toast::show_trim(output::recording_title(crate::ui::thumb::film_title(why)), path),
    }
}

/// What the end of the Windows session (logging off, shutting down, a restart for an update)
/// does to a recording. Windows asks first (WM_QUERYENDSESSION): the recording is stopped and
/// the end held up with a reason, so the file can be finished; then it says the session ends
/// (WM_ENDSESSION) and ends the program as soon as that is answered: the file is waited for
/// there, a few seconds at most. Without this a log-off lost the whole recording (the MP4 is
/// only playable once finished). A recording that ends meanwhile is saved quietly: no dialog
/// or note can hold a session's end up.
#[derive(Default, Debug, PartialEq)]
pub struct SessionEnd {
    /// The end is held up with a reason.
    blocked: bool,
}

impl SessionEnd {
    /// Windows asks whether the session may end: it may, always. True when a recording runs:
    /// then the end is held up with a reason and the recording stopped.
    pub fn query(&mut self, recording: bool) -> bool {
        if recording && !self.blocked {
            self.blocked = true;
            return true;
        }
        false
    }

    /// Whether a recording that is done now is saved without a dialog or a note.
    pub fn quiet(&self) -> bool {
        self.blocked
    }

    /// The session ends (`ending`) or the end was called off: (wait for the recording's file,
    /// let the end go on). Called off, the recording that was stopped is saved as any other.
    pub fn end(&mut self, ending: bool, recording: bool) -> (bool, bool) {
        let unblock = std::mem::take(&mut self.blocked);
        (ending && recording, unblock)
    }
}

/// How long the end of a session waits for a recording's file. Windows shows its "apps are
/// keeping Windows from shutting down" screen after about five seconds, with the reason given.
pub const SESSION_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The reason shown while a recording holds the end of the session up.
pub const SESSION_REASON: &str = "Saving the recording";

thread_local! {
    static SESSION: RefCell<SessionEnd> = RefCell::new(SessionEnd::default());
}

#[link(name = "user32")]
extern "system" {
    fn ShutdownBlockReasonCreate(hwnd: HWND, reason: *const u16) -> BOOL;
    fn ShutdownBlockReasonDestroy(hwnd: HWND) -> BOOL;
    fn OpenInputDesktop(flags: u32, inherit: BOOL, access: u32) -> *mut core::ffi::c_void;
    fn CloseDesktop(desktop: *mut core::ffi::c_void) -> BOOL;
}

/// WM_QUERYENDSESSION on the tray's window: a recording is stopped and the end held up.
pub fn session_query(hwnd: HWND) {
    if SESSION.with(|s| s.borrow_mut().query(active())) {
        unsafe {
            ShutdownBlockReasonCreate(hwnd, wide(SESSION_REASON).as_ptr());
        }
        stop();
    }
}

/// WM_ENDSESSION: the recording's file is finished (waited for, at most `SESSION_WAIT`) before
/// Windows ends the program.
pub fn session_end(hwnd: HWND, ending: bool) {
    let (wait, unblock) = SESSION.with(|s| s.borrow_mut().end(ending, active()));
    if wait {
        save_before(SESSION_WAIT);
    }
    if unblock {
        unsafe {
            ShutdownBlockReasonDestroy(hwnd);
        }
    }
}

/// Whether a recording done now is saved quietly (the session is ending).
pub fn session_quiet() -> bool {
    SESSION.with(|s| s.borrow().quiet())
}

/// Stops the recording and waits, at most `limit`, for its file; then tidies up quietly as
/// `finished_quietly` does. (`WM_REC_DONE` cannot be waited for: it comes through the
/// messages, and the session's end does not wait for them.)
fn save_before(limit: std::time::Duration) {
    let Some(done) = REC.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|r| r.done.clone()))) else { return };
    stop();
    let result = || *done.lock().unwrap_or_else(|e| e.into_inner());
    if super::audio::wait_for(|| result().is_some(), limit) {
        finish(result().map_or(Outcome::Unsure, |r| r.0), Why::Fine, true);
    }
}

/// For the tests: what shows when this recording was just saved.
pub fn selftest_saved(path: &std::path::Path) {
    saved(path, Why::Fine)
}

/// For the tests: records the top left 480 x 320 of the screen for `ms` milliseconds into
/// `path` (a GIF when it ends in .gif), with no window and no note.
pub fn selftest_record(path: &std::path::Path, ms: u64) {
    let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Pauses::default(), AtomicBool::new(false));
    let s2 = stop.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        s2.store(true, Ordering::SeqCst);
    });
    if crate::trim::is_gif(path) {
        let _ = gif_rec::record(0, 0, 480, 320, path, &stop, &paused, &first);
    } else {
        let _ = mf::record(0, 0, 480, 320, path, &stop, &paused, &first, mf::Sources::chosen());
    }
}

/// The recording thread is done (`why` it ended, as `WM_REC_DONE` brings it): tidy up and say
/// where the file is.
pub fn finished(left: Outcome, why: isize) {
    finish(left, Why::from_code(why), false)
}

/// The same when the program is leaving: the file stays in the recordings folder under its
/// own name, and no dialog or note holds the program up.
pub fn finished_quietly(left: Outcome) {
    finish(left, Why::Fine, true)
}

fn finish(left: Outcome, why: Why, quiet: bool) {
    if REC.when_busy(move || finish(left, why, quiet)) {
        return;
    }
    let Some(mut rec) = REC.with(|c| c.borrow_mut().take()) else { return };
    if let Some(t) = rec.thread.take() {
        let _ = t.join();
    }
    unsafe {
        // (the file is written: an installer that waited for it may go on)
        if !rec.busy.is_null() {
            CloseHandle(rec.busy);
        }
        if !rec.pill.is_null() {
            KillTimer(rec.pill, T_CLOCK);
            KillTimer(rec.pill, T_INTRO);
            KillTimer(rec.pill, T_EASE);
            if quiet {
                DestroyWindow(rec.pill);
            }
        }
        if !rec.frame.is_null() {
            DestroyWindow(rec.frame);
        }
    }
    rec.intro = None;
    // (the film could not go under its own name: it is where it landed, and the note says so)
    let landed = mf::LANDED.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|(to, _)| *to == rec.path).map(|(_, at)| at);
    if let Some(at) = &landed {
        rec.path = at.clone();
    }
    // The control leaves as the note that follows comes in: it shrinks a little into its own
    // middle and fades (with less motion it only fades).
    if !quiet && !rec.pill.is_null() {
        let (pill, pos, scale) = (rec.pill, rec.pos, rec.scale);
        if let Some(layer) = Layer::new(rec.layer.w, rec.layer.h) {
            leave_now();
            LEAVING.with(|l| *l.borrow_mut() = Some(Leaving { pill, layer, pos, scale, t0: Instant::now() }));
            unsafe {
                SetTimer(pill, T_LEAVE, 7, None);
            }
        } else {
            unsafe {
                DestroyWindow(pill);
            }
        }
    }
    if quiet {
        match left {
            Outcome::Plays => {
                crate::config::count(crate::config::Counted::Recording);
                crate::sound::play(crate::sound::Sound::RecordStop);
            }
            Outcome::Nothing => _ = std::fs::remove_file(&rec.path),
            Outcome::Unsure => {}
        }
        return;
    }
    let why = rec.ended_for(why);
    if let (Outcome::Plays, Some(at)) = (left, &landed) {
        let name = at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::notify("Recording saved under another name", &format!("Another program held its name. It is {name}."));
    }
    wrap_up(left, why, std::mem::take(&mut rec.path), rec.again.take());
}

fn sound_note(n: (&'static str, &'static str)) {
    *recpill::SOUNDS.warning() = Some(n);
}

pub use crate::steady::{empty_film, ended_note, Outcome, Why};

/// ERROR_DISK_FULL, as an HRESULT.
const DISK_FULL: u32 = 0x8007_0070;

/// Why from what failed: its error code, whether the recording's drive is (nearly) full, and
/// whether a picture was written before. A full disk shows itself as many errors (the sink
/// writer passes on whatever the file system said), so the free space is looked at too.
pub fn why_of(code: i32, low_space: bool, framed: bool) -> Why {
    // (the second is ERROR_HANDLE_DISK_FULL, the last STG_E_MEDIUMFULL)
    const FULL: [u32; 3] = [DISK_FULL, 0x8007_0027, 0x8003_0070];
    // (ERROR_ACCESS_DENIED: a read-only folder, or Windows' controlled folder access; and
    // ERROR_PATH_NOT_FOUND)
    const REFUSED: [u32; 2] = [0x8007_0005, 0x8007_0003];
    if low_space || FULL.contains(&(code as u32)) {
        Why::DiskFull
    } else if framed {
        Why::Broke
    } else if REFUSED.contains(&(code as u32)) {
        Why::Refused
    } else {
        Why::Setup
    }
}

/// The code of a file that could not be made, for `why_of`.
fn file_code(e: &std::io::Error) -> windows::core::HRESULT {
    windows::core::HRESULT::from_win32(e.raw_os_error().unwrap_or(0) as u32)
}

/// How much room the drive a recording is written to has left, if Windows says.
fn free_space(path: &std::path::Path) -> Option<u64> {
    #[cfg(test)]
    if FULL_AT_END.lock().unwrap().as_deref() == Some(path) {
        return None;
    }
    #[cfg(test)]
    if let Some(n) = *FREE.lock().unwrap_or_else(|e| e.into_inner()) {
        return Some(n);
    }
    let dir = path.parent().unwrap_or(path);
    let mut free = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide(&dir.to_string_lossy()).as_ptr(), &mut free, null_mut(), null_mut()) } != 0;
    ok.then_some(free)
}

/// Tests: what the drive has left, as if it was so.
#[cfg(test)]
static FREE: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// An unknown quota that reports a full disk only on the last flush.
#[cfg(test)]
static FULL_AT_END: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Whether that drive has (nearly) no room left.
fn low_space(path: &std::path::Path) -> bool {
    crate::steady::low_space(free_space(path))
}

/// What follows once a recording's file is written: it is saved (its sound, its card), or
/// said why not (or that it may not play, and where it is). One begun by a countdown (`again`)
/// then has the overlay back over its area, once the control has left: on a fresh picture of the
/// screen, with nothing of Skyshot in it.
pub(super) fn wrap_up(left: Outcome, why: Why, path: PathBuf, again: Option<Again>) {
    let sound = recpill::SOUNDS.warning().take();
    if left == Outcome::Plays {
        match output::ask_where_recording(path) {
            Some(path) => {
                crate::config::count(crate::config::Counted::Recording);
                crate::sound::play(crate::sound::Sound::RecordStop);
                saved(&path, why);
                if let Some((title, line)) = recpill::saved_note(why, sound) {
                    crate::notify(title, &line);
                }
            }
            None => crate::notify("Skyshot", "The recording moved or became unavailable. Check the recordings folder."),
        }
    } else if left == Outcome::Unsure {
        crate::sound::play(crate::sound::Sound::Error);
        let (title, line) = crate::steady::unsure_note(why, &path);
        crate::notify(title, &line);
    } else {
        let _ = std::fs::remove_file(&path);
        crate::sound::play(crate::sound::Sound::Error);
        let (title, line) = ended_note(why, false).unwrap_or(("Skyshot", "The recording could not be saved."));
        crate::notify(title, line);
    }
    if let Some(a) = recpill::selection_after(again, why) {
        if LEAVING.with(|l| l.borrow().is_some()) {
            BACK.with(|b| b.set(Some(a)));
        } else {
            back_now(a);
        }
    }
}

/// The overlay comes back after a recording, once the screen was put together without the
/// recording's own windows.
fn back_now(a: Again) {
    unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
    }
    super::overlay::open_again(a);
}

#[cfg(test)]
thread_local! {
    /// The recordings a test saw saved (`saved`), in place of their cards.
    pub(super) static SAVED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn seen_saved(path: &std::path::Path) -> bool {
    SAVED.with(|s| s.borrow_mut().push(path.to_path_buf()));
    true
}

/// A control still on its way out goes at once (another recording begins, or ends).
fn leave_now() {
    if let Some(l) = LEAVING.with(|l| l.borrow_mut().take()) {
        unsafe {
            KillTimer(l.pill, T_LEAVE);
            DestroyWindow(l.pill);
        }
    }
}

/// One frame of the control's way out; true once it is gone.
fn leave_frame(hwnd: HWND) -> bool {
    let done = LEAVING.with(|l| {
        // A call into Windows may dispatch the next tick while drawing this one.
        let Ok(mut g) = l.try_borrow_mut() else { return false };
        let Some(lv) = g.as_mut().filter(|lv| lv.pill == hwnd) else { return false };
        let k = lv.t0.elapsed().as_secs_f32() / LEAVE;
        if k >= 1.0 {
            return true;
        }
        let (lw, lh) = (lv.layer.w, lv.layer.h);
        let reduced = crate::ui::anim::reduced();
        if reduced {
            // (less motion: the control as it stood, only fading)
            recpill::render(lv.layer.bytes(), lw, lh, lv.scale, 0, false, false, true, None);
        }
        let alpha = if reduced { ((1.0 - k) * 255.0) as u8 } else { count::pill_leave(lv.layer.bytes(), lw, lh, lv.scale, k, false) };
        lv.layer.present(lv.pill, lv.pos.0, lv.pos.1, alpha);
        false
    });
    if done {
        leave_now();
        if let Some(a) = BACK.with(|b| b.take()) {
            back_now(a);
        }
    }
    done
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
        WM_TIMER if wp == T_LEAVE => {
            leave_frame(hwnd);
            return 0;
        }
        WM_LBUTTONDOWN => {
            // (held down: that button is firmer until it is let go, wherever the pointer goes
            // meanwhile)
            REC.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(r) = g.as_mut().filter(|r| r.pill == hwnd && !r.stopping) {
                        let b = button_at_xy((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32, r.scale);
                        r.press.down(b);
                        if b.is_some() {
                            SetCapture(hwnd);
                        }
                        r.render();
                    }
                }
            });
            return 0;
        }
        WM_CAPTURECHANGED => {
            // (the press was taken away: it eases back, nothing is done)
            REC.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(r) = g.as_mut().filter(|r| r.pill == hwnd) {
                        if r.press.held().is_some() {
                            r.press.release();
                            r.render();
                        }
                    }
                }
            });
            return 0;
        }
        WM_TIMER if wp == T_EASE => {
            REC.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(r) = g.as_mut() {
                        r.render();
                    }
                }
            });
            return 0;
        }
        WM_TIMER if wp == T_INTRO => {
            let done = REC.with(|c| recpill::arrived(c, |r| r.pill != hwnd || r.intro_frame()));
            if done {
                KillTimer(hwnd, T_INTRO);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            // Which of the two round buttons was clicked, in design units from the control's
            // left edge.
            // (let go over the button that was pressed: it is done; over another, or beside
            // them, nothing. Losing capture cancels the click.)
            let over = REC.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return None };
                let r = g.as_mut().filter(|r| r.pill == hwnd)?;
                let at = button_at_xy((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32, r.scale);
                let held = r.press.held();
                r.press.release();
                r.render();
                crate::ui::lit::clicked(held, at).filter(|_| !r.stopping)
            });
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            match over {
                Some(Button::Stop) => stop(),
                Some(Button::Pause) => toggle_pause(),
                // (a sound muted for this recording, or back)
                Some(Button::Sound(i)) => {
                    crate::ui::recpill::SOUNDS.toggle_mute(i as usize, super::audio::now_100ns());
                    REC.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(r) = g.as_mut() {
                                r.render();
                            }
                        }
                    });
                }
                None => {}
            }
            return 0;
        }
        WM_TIMER | WM_MOUSEMOVE => {
            REC.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(r) = g.as_mut() {
                        if msg == WM_MOUSEMOVE {
                            r.hover = button_at_xy((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32, r.scale);
                        } else if r.hover.is_some() {
                            // The pointer left when it is no longer over the control.
                            let mut pt: POINT = zeroed();
                            GetCursorPos(&mut pt);
                            let mut rc: RECT = zeroed();
                            GetWindowRect(hwnd, &mut rc);
                            if !(pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom) {
                                r.hover = None;
                            }
                        }
                        r.render();
                    }
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Pauses the recording, or carries on with it. The paused time is left out of the file.
pub fn toggle_pause() {
    if REC.when_busy(toggle_pause) {
        return;
    }
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                if r.stopping {
                    return;
                }
                match r.paused_since.take() {
                    Some(since) => r.paused_total += since.elapsed(),
                    None => r.paused_since = Some(Instant::now()),
                }
                r.paused.change(r.paused_since.is_some(), super::audio::now_100ns);
                // (the state and the clock change at once; only the glyph crosses over)
                r.swap = if crate::ui::anim::reduced() { 1.0 } else { 1.0 - r.swap };
                r.render();
            }
        }
    });
}

impl Rec {
    /// Why it ended, from what its thread says: that was only told to stop.
    fn ended_for(&self, why: Why) -> Why {
        if self.screen_gone && why == Why::Fine { Why::ScreenGone } else { why }
    }

    /// One frame of the way from the countdown into the recording; true once it is over and
    /// the control and the frame stand as they always do.
    fn intro_frame(&mut self) -> bool {
        let Some(intro) = self.intro.as_mut() else { return true };
        let t = intro.t0.elapsed().as_secs_f32();
        let reduced = intro.from.reduced;
        let s = self.scale;
        let (lw, lh) = (self.layer.w, self.layer.h);
        let k = t / if reduced { INTRO_FADE } else { INTRO };
        if k >= 1.0 || self.stopping {
            self.intro = None;
            unsafe {
                if !self.frame.is_null() {
                    ShowWindow(self.frame, SW_SHOWNOACTIVATE);
                }
            }
            self.render();
            return true;
        }
        // The control: out of the countdown's shape, from its place to the control's own.
        count::pill_morph(self.layer.bytes(), lw, lh, s, k, &intro.from);
        let e = if reduced { 1.0 } else { crate::ui::anim::ease_in_out(k) };
        let (fx, fy) = (intro.from.x - lw / 2, intro.from.y - lh / 2);
        let (x, y) = (fx + ((self.pos.0 - fx) as f32 * e).round() as i32, fy + ((self.pos.1 - fy) as f32 * e).round() as i32);
        if !self.pill.is_null() {
            self.layer.present(self.pill, x, y, 255);
        }
        // The frame: it draws itself round the area from the point nearest the countdown
        // (with less motion it fades in whole).
        let (l, tp, w, h) = intro.area;
        let g = (4.0 * s).ceil() as i32;
        let bw = (2.0 * s).round().max(2.0);
        let (run, alpha) = if reduced { (1.0, (k * 255.0) as u8) } else { (crate::ui::anim::ease_out((t / INTRO_FRAME).min(1.0)), 255) };
        let rects = [(l - g, tp - g, w + 2 * g, g), (l - g, tp + h, w + 2 * g, g), (l - g, tp, g, h), (l + w, tp, g, h)];
        let start = intro.start;
        for (pane, (x, y, pw, ph)) in intro.strips.iter_mut().zip(rects) {
            pane.show(x, y, pw, ph, alpha, |buf| {
                buf.fill(0);
                if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(buf, pw as u32, ph as u32) {
                    count::box_run(&mut pm, (l - x) as f32, (tp - y) as f32, w as f32, h as f32, bw, crate::draw::RED, 255, start, run);
                }
            });
        }
        false
    }

    fn render(&mut self) {
        // (still arriving from a countdown: that draws it)
        if self.intro.is_some() && !self.stopping {
            return;
        }
        let (lw, lh) = (self.layer.w, self.layer.h);
        // The clock counts recorded time only.
        let paused = self.paused_since.is_some();
        let run = self.started.elapsed().saturating_sub(self.paused_total + self.paused_since.map(|p| p.elapsed()).unwrap_or_default());
        let blink = (self.started.elapsed().as_millis() / 500).is_multiple_of(2);
        let (s, stopping) = (self.scale, self.stopping);
        let look = self.ease();
        recpill::render_with(self.layer.bytes(), lw, lh, s, run.as_secs(), paused, blink, stopping, look);
        if !self.pill.is_null() {
            self.layer.present(self.pill, self.pos.0, self.pos.1, 255);
        }
        // (the note goes after its seconds, or once it is stopped)
        if self.note.as_ref().is_some_and(|(_, t0)| stopping || t0.elapsed().as_secs() >= IN_FILM_S) {
            self.note = None;
        }
    }

    /// Shows the note above the control that it is in the recording, kept within the screen's
    /// left and right edges `mx`.
    fn in_film_note(&mut self, mx: (i32, i32)) {
        let s = self.scale;
        let (nw, nh) = recpill::note_size(recpill::IN_FILM, s);
        let x = (self.pos.0 + self.layer.w / 2 - nw / 2).min(mx.1 - nw).max(mx.0);
        let y = self.pos.1 - nh + (PM * s).round() as i32;
        let mut pane = super::count::Pane::new(true);
        pane.show(x, y, nw, nh, 255, |b| recpill::render_note(b, nw, nh, s, recpill::IN_FILM));
        self.note = Some((pane, Instant::now()));
    }

    /// Eases the glyph and the buttons by the time since the last frame, and keeps frames
    /// coming (`T_EASE`) while any of them moves.
    fn ease(&mut self) -> recpill::Look {
        use crate::ui::anim;
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let mut moving = anim::approach(&mut self.swap, 1.0, dt, recpill::GLYPH_S);
        for (i, b) in [Button::Pause, Button::Stop, Button::Sound(0), Button::Sound(1)].into_iter().enumerate() {
            let want = if self.hover == Some(b) { 1.0 } else { 0.0 };
            moving |= anim::approach(&mut self.hot[i], want, dt, if want > 0.0 { anim::HOVER_IN } else { anim::HOVER_OUT });
        }
        moving |= self.press.busy();
        // The bars of each sound: up at once with what is heard, down gently (as a level meter's).
        let sounds = &crate::ui::recpill::SOUNDS;
        for i in 0..2 {
            let heard = sounds.level(i);
            self.bars[i] = if heard > self.bars[i] { self.bars[i] + (heard - self.bars[i]) * (dt * 30.0).min(1.0) } else { (self.bars[i] - dt * 1.8).max(heard) };
        }
        // (while it records sound and runs, the bars move: a frame every 15 ms; with less
        // motion asked for, they stand still at their level, drawn with the clock)
        let live = !sounds.shown().is_empty() && self.paused_since.is_none() && !self.stopping && !anim::reduced();
        moving |= live;
        if !self.pill.is_null() {
            unsafe {
                if moving {
                    // (15 ms, as every other surface's frames: DESIGN §4)
                    SetTimer(self.pill, T_EASE, 15, None);
                } else {
                    KillTimer(self.pill, T_EASE);
                }
            }
        }
        recpill::Look { bars: self.bars, t: self.started.elapsed().as_secs_f32(), ..look_of(self.swap, self.hot, &self.press) }
    }
}

/// The control's look from its easing values: a held button firmer than any hover.
fn look_of(swap: f32, hot: [f32; 4], press: &crate::ui::anim::Press<Button>) -> recpill::Look {
    let lit = |i: usize, b: Button| crate::ui::anim::lit(hot[i], press.of(b));
    recpill::Look { swap, lit: [lit(0, Button::Pause), lit(1, Button::Stop)], sound_lit: [lit(2, Button::Sound(0)), lit(3, Button::Sound(1))], bars: [0.0; 2], t: 0.0 }
}

/// Pause and resume on the same 100 ns clock as the pictures and sound. A writer
/// waiting for the encoder can miss both clicks if it only checks a flag.
#[derive(Default)]
struct Pauses(std::sync::Mutex<Vec<(bool, u64)>>);

impl Pauses {
    fn change(&self, on: bool, now: impl FnOnce() -> u64) {
        let mut clicks = self.0.lock().unwrap_or_else(|e| e.into_inner());
        clicks.push((on, now()));
    }
}

/// Time to leave out of both kinds of recording, including any pause still open.
#[derive(Default)]
struct FilmClock {
    held: u64,
    since: Option<u64>,
}

impl FilmClock {
    /// Date a frame under the same lock as the clicks. Before frame zero only
    /// the last state counts. Notify the sound track of each actual change.
    fn read(&mut self, paused: &Pauses, t0: u64, mut cut: impl FnMut(bool, u64)) -> u64 {
        let mut clicks = paused.0.lock().unwrap_or_else(|e| e.into_inner());
        let first = clicks.partition_point(|&(_, at)| at < t0).saturating_sub(1);
        for &(on, at) in &clicks[first..] {
            if on == self.since.is_some() {
                continue;
            }
            let at = at.max(t0);
            if let Some(start) = self.since.take() {
                self.held += at - start;
            } else {
                self.since = Some(at);
            }
            cut(on, at);
        }
        clicks.clear();
        super::audio::now_100ns()
    }

    fn elapsed(&self, at: u64, t0: u64) -> u64 {
        self.since.unwrap_or(at).saturating_sub(t0).saturating_sub(self.held)
    }
}

#[test]
fn seeded_pause_batches_match_the_time_spent_recording() {
    let (clicks, mut clock) = (Pauses::default(), FilmClock::default());
    let (mut at, mut live, mut paused) = (100_u64, 0, false);
    for v in crate::samples(0x59b3_acd1).take(20_000) {
        // Tied clicks, a late frame and wake from a long sleep.
        let gap = match v % 8 { 0 => 0, 1 => 36_000_000_000, _ => (v >> 4) as u64 };
        at += gap;
        if !paused { live += gap; }
        if v & 8 != 0 {
            paused = !paused;
            clicks.change(paused, || at);
        }
        if v & 32 != 0 {
            clock.read(&clicks, 100, |_, _| {});
            assert_eq!(clock.elapsed(at, 100), live, "case {v}");
        }
    }
}

/// A blocked writer sees both ends, even when Stop follows the second click.
#[test]
fn a_pause_entirely_between_frames_keeps_both_clicks() {
    let paused = Pauses::default();
    let mut clock = FilmClock::default();
    let mut changes = Vec::new();
    for (on, at) in [(true, 10), (false, 30), (true, 40), (false, 45)] {
        paused.change(on, || at);
    }
    clock.read(&paused, 20, |on, at| changes.push((on, at)));
    assert_eq!(changes, [(true, 20), (false, 30), (true, 40), (false, 45)]);
    assert_eq!((clock.held, clock.since), (15, None));
    clock.read(&paused, 20, |_, _| panic!("a click was counted twice"));
}

#[test]
fn a_gif_leaves_out_a_pause_shorter_than_one_step() {
    let paused = Pauses::default();
    let mut clock = FilmClock::default();
    const MS: u64 = 10_000; // 100 ns ticks in one millisecond
    paused.change(true, || 20 * MS);
    paused.change(false, || 50 * MS);
    clock.read(&paused, 0, |_, _| {});
    assert_eq!(clock.elapsed(80 * MS, 0), 50 * MS);
    paused.change(true, || 90 * MS);
    clock.read(&paused, 0, |_, _| {});
    assert_eq!(clock.since, Some(90 * MS));
    assert_eq!(clock.elapsed(5_000 * MS, 0), 60 * MS);
}

/// The GIF loop: about 12 frames a second. The screen is read here; the frames are made and
/// written on the encoder's own threads (`gifenc`), each with only what changed.
mod gif_rec {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::path::Path;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Graphics::Gdi as gdi;

    /// Err: the code of why the file could not be made (`why_of`), 0 for anything else.
    pub(super) fn record(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &super::Pauses, first: &AtomicBool) -> Result<(), i32> {
        if w > 65535 || h > 65535 {
            return Err(0);
        }
        let file = std::fs::File::create_new(path).map_err(|e| super::file_code(&e).0)?;
        let mut gif = crate::gifenc::Recorder::new(std::io::BufWriter::new(file), w as u16, h as u16).ok_or(0)?;
        unsafe {
            let screen = gdi::GetDC(null_mut());
            let mem = gdi::CreateCompatibleDC(screen);
            let mut bi: gdi::BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<gdi::BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = null_mut();
            let dib = gdi::CreateDIBSection(mem, &bi, gdi::DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = gdi::SelectObject(mem, dib);
            let len = (w * h) as usize;

            let mut full = false;
            let res = (|| -> Option<()> {
                if dib.is_null() || bits.is_null() {
                    return None;
                }
                let step = Duration::from_millis(80);
                let mut fake = crate::test_env("SKYSHOT_REC_FAKE").map(|v| Fake::new(w as usize, h as usize, v == "motion"));
                let t0 = super::super::audio::now_100ns();
                let mut clock = super::FilmClock::default();
                // A slow disk or encoder can leave the last picture standing for many steps.
                let mut last_at = None;
                let mut room = crate::steady::Room::default();
                #[cfg(test)]
                let mut given = 0;
                let end = |gif: crate::gifenc::Recorder<_>, last_at: Option<Duration>, now: Duration| -> Option<()> {
                    const MINIMUM: Duration = Duration::from_millis(crate::gifenc::SHOWS.0 * 10);
                    let until = last_at.map_or(Duration::ZERO, |a| now.max(a + MINIMUM));
                    let file: std::io::BufWriter<std::fs::File> = gif.finish(until)?;
                    // (the end of the file written and on the disk, or it does not count)
                    file.into_inner().ok()?.sync_all().ok()
                };
                loop {
                    let last = stop.load(Ordering::SeqCst);
                    let tick = Instant::now();
                    let grab = clock.read(paused, t0, |_, _| {});
                    let at = Duration::from_nanos(clock.elapsed(grab, t0) * 100);
                    if clock.since.is_none() && room.is_gone(|| super::free_space(path)) {
                        full = true;
                        return end(gif, last_at, at);
                    }
                    if clock.since.is_some() {
                        if last {
                            return end(gif, last_at, at);
                        }
                        // How often a paused GIF looks for Resume or Stop.
                        const PAUSE_POLL: Duration = Duration::from_millis(30);
                        std::thread::sleep(PAUSE_POLL);
                        continue;
                    }
                    // (the frames before this one are still being made: the machine is behind,
                    // and this moment is left out rather than waited for; the frame before
                    // shows until the next, so the GIF keeps its time. The last is waited for)
                    let Some(pic) = gif.picture(last) else {
                        std::thread::sleep(step.saturating_sub(tick.elapsed()).max(Duration::from_millis(5)));
                        continue;
                    };
                    let px = std::slice::from_raw_parts_mut(bits as *mut u32, len);
                    if let Some(f) = &mut fake {
                        f.draw(px);
                    // (a frame Windows did not give is left out, not written again as the last one)
                    } else if gdi::BitBlt(mem, 0, 0, w, h, screen, x, y, gdi::SRCCOPY | gdi::CAPTUREBLT) == 0 {
                        if last {
                            return end(gif, last_at, at);
                        }
                        std::thread::sleep(step);
                        continue;
                    }
                    if fake.is_none() {
                        crate::capture::draw_cursor(mem, x, y);
                    }
                    gdi::GdiFlush();
                    first.store(true, Ordering::SeqCst);
                    // (GDI's fourth byte means nothing: cleared, so equal pixels compare equal)
                    for (d, s) in pic.iter_mut().zip(px.iter()) {
                        *d = s & 0x00ff_ffff;
                    }
                    if !gif.push(at) {
                        return None;
                    }
                    #[cfg(test)]
                    {
                        given += 1;
                        if given == 1 && crate::test_env("SKYSHOT_REC_FAKE").as_deref() == Some("gif-stalled") {
                            std::thread::sleep(crate::steady::ROOM_EVERY + step);
                        }
                        if super::mf::FAIL_AFTER.load(Ordering::SeqCst) == given {
                            return None;
                        }
                    }
                    last_at = Some(at);
                    if last {
                        return end(gif, last_at, at);
                    }
                    let used = tick.elapsed();
                    if used < step {
                        std::thread::sleep(step - used);
                    }
                }
            })();

            gdi::SelectObject(mem, old);
            if !dib.is_null() {
                gdi::DeleteObject(dib);
            }
            gdi::DeleteDC(mem);
            gdi::ReleaseDC(null_mut(), screen);
            res.filter(|_| !full).ok_or(if full { super::DISK_FULL as i32 } else { 0 })
        }
    }

    /// Tests and measuring (`SKYSHOT_REC_FAKE`): made-up pictures in place of the screen, so a
    /// GIF can be recorded without reading the real one. A desktop-like picture (a gradient
    /// with lines of "text" and a photo-like panel) with a window gliding over it; with
    /// `SKYSHOT_REC_FAKE=motion` the whole picture slides on every frame, as a film playing
    /// full screen does (the slowest case).
    pub struct Fake {
        w: usize,
        h: usize,
        bg: Vec<u32>,
        k: usize,
        motion: bool,
    }

    impl Fake {
        pub fn new(w: usize, h: usize, motion: bool) -> Fake {
            let mut bg = vec![0u32; w * h];
            let mut seed = 0x1234_5678u32;
            for y in 0..h {
                for x in 0..w {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let (r, g, b) = if x > w / 2 && y > h / 2 {
                        // (photo-like: smooth colour with grain)
                        let n = (seed >> 27) as usize;
                        ((x * 3 + n) % 256, (y * 2 + n) % 256, ((x + y) / 3 + n) % 256)
                    } else if (y / 18) % 3 == 1 && x % 600 < 520 && (x * 7 + y * 13) % 5 < 2 {
                        (25, 25, 32)
                    } else {
                        (230 - y * 40 / h, 235 - x * 30 / w, 245)
                    };
                    bg[y * w + x] = (r as u32) << 16 | (g as u32) << 8 | b as u32;
                }
            }
            Fake { w, h, bg, k: 0, motion }
        }

        /// The next picture, as GDI gives it (B, G, R and a fourth byte).
        pub fn draw(&mut self, px: &mut [u32]) {
            let (w, h, k) = (self.w, self.h, self.k);
            self.k += 1;
            if self.motion {
                let s = k * 7 % w;
                for y in 0..h {
                    let row = &self.bg[y * w..y * w + w];
                    px[y * w..y * w + w - s].copy_from_slice(&row[s..]);
                    px[y * w + w - s..y * w + w].copy_from_slice(&row[..s]);
                }
            } else {
                px.copy_from_slice(&self.bg);
            }
            // (a window gliding, and the pointer beside it)
            let (ww, wh) = (w / 4, h / 4);
            let (wx, wy) = ((k * 13) % (w - ww), (k * 7) % (h - wh));
            for y in wy..wy + wh {
                for x in wx..wx + ww {
                    px[y * w + x] = if y < wy + 30 { 0x30_3a_4a } else if (x - wx) % 40 < 30 && (y - wy) % 24 < 3 { 0x60_60_60 } else { 0xfa_fa_fa };
                }
            }
            for y in 0..20.min(h - wy - wh) {
                for x in 0..12.min(y + 1) {
                    px[(wy + wh + y) * w + wx + ww / 2 + x] = if x == 0 || x == y { 0xff_ff_ff } else { 0 };
                }
            }
        }
    }
}

/// The recording loop: GDI frames into Media Foundation's sink writer.
pub(super) mod mf {
    use super::super::writer::Writer;
    use super::FPS;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::path::Path;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use windows::core::{Result, HSTRING};
    use windows::Win32::Media::MediaFoundation::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows_sys::Win32::Graphics::Gdi as gdi;

    /// How a recording that did not end well ended: why, and whether a picture was written until
    /// then (`Outcome::of`).
    #[derive(Debug)]
    pub struct Ended {
        pub why: super::Why,
        pub framed: bool,
    }

    /// What failed before (`framed` false) or after the first picture, as an `Ended`.
    fn ended(e: &windows::core::Error, path: &Path, framed: bool) -> Ended {
        Ended { why: super::why_of(e.code().0, super::low_space(path), framed), framed }
    }

    /// Records the area into `path` on this thread, the film's writer made first.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &super::Pauses, first: &AtomicBool, sources: Sources) -> std::result::Result<(), Ended> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = match MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                Ok(()) => {
                    let r = run(open(path, w, h, sources.any(), sources.quality), x, y, w, h, path, stop, paused, first, &sources);
                    let _ = MFShutdown();
                    r
                }
                Err(e) => Err(ended(&e, path, false)),
            };
            CoUninitialize();
            r
        }
    }

    /// Both choices are fixed when the encoder opens. Read them together on the settings thread.
    fn writer_settings() -> (bool, u8) {
        let s = Sources::chosen();
        (s.any(), s.quality)
    }

    /// The sound a film records: the computer's, the microphone's (which one: empty for the
    /// default). Taken when Record is pressed, on the thread that holds the settings, and
    /// handed to the film's thread: that thread has its own copy of the settings, from when it
    /// was made, which a chip clicked since does not reach.
    pub struct Sources {
        pub quality: u8,
        pub system: bool,
        pub mic: bool,
        pub mic_id: String,
        pub mic_name: String,
    }

    impl Sources {
        pub fn chosen() -> Sources {
            let c = crate::config::get();
            Sources { quality: c.rec_quality, system: c.rec_sound, mic: c.rec_mic, mic_id: c.rec_mic_id, mic_name: c.rec_mic_name }
        }

        /// A sound stream is wanted (a test's made-up recording has one but where it is to be
        /// pictures alone).
        fn any(&self) -> bool {
            crate::test_env("SKYSHOT_REC_FAKE").is_some_and(|v| v != "pictures") || self.system || self.mic
        }
    }

    /// The prepared writers' threads still running (for the tests: a cancelled one ends).
    pub static READY_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// A film's writer made ready ahead of the recording, on the thread that will record it.
    /// Making the H.264 encoder takes some 0.4 s (measured: 365 to 565 ms each time, nearly all
    /// of it in `SetInputMediaType`); made while the area is chosen or the countdown runs, the
    /// recording starts at once. Dropped without `record`, the thread throws the writer away
    /// and removes its file.
    pub struct Ready {
        quality: u8,
        pub w: i32,
        pub h: i32,
        /// Made with a sound stream (`wants_sound` when it was made).
        pub sound: bool,
        /// The hidden file it writes into (`part_name`), renamed once the film is done. Only the
        /// tests look at it: the recording thread keeps its own copy.
        #[cfg_attr(not(test), allow(dead_code))]
        pub part: std::path::PathBuf,
        go: Option<std::sync::mpsc::Sender<Go>>,
        thread: Option<std::thread::JoinHandle<std::result::Result<(), Ended>>>,
    }

    struct Go {
        x: i32,
        y: i32,
        /// The film's own name, reserved when Record was pressed.
        to: std::path::PathBuf,
        stop: std::sync::Arc<AtomicBool>,
        paused: std::sync::Arc<super::Pauses>,
        first: std::sync::Arc<AtomicBool>,
        sources: Sources,
    }

    /// What the hidden file of a film made ready is called: a dot first and ".part" last, so
    /// that no one takes it for a recording (and Skyshot's numbered names never count it).
    const PART_HEAD: &str = ".Skyshot film ";
    const PART_TAIL: &str = ".part";

    pub(crate) fn is_part(name: &str) -> bool {
        super::output::part_of(name, PART_HEAD, &[PART_TAIL]).is_some()
    }

    /// Only nonempty recording parts, never links, folders or empty prepared writers.
    pub fn pending(dir: &Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| {
            e.file_name().to_str().is_some_and(is_part) && e.file_type().is_ok_and(|t| t.is_file())
                && e.metadata().map_or(true, |m| m.len() > 0)
        }).map(|e| e.path()).collect()
    }

    /// A writer's own file. Partial GIFs need their extension for the playback check.
    pub(super) fn part_name(dir: &Path, gif: bool) -> std::path::PathBuf {
        super::output::part_name(dir, PART_HEAD, if gif { ".gif" } else { PART_TAIL })
    }

    /// Takes away the hidden files of films made ready in `dir` that are older than `age` and
    /// empty. (One made ready and never recorded into is empty; one that holds a recording,
    /// whose renaming failed, may be the only copy of that film, and stays.)
    pub fn sweep_parts(dir: &Path, age: Duration) {
        let Ok(list) = std::fs::read_dir(dir) else { return };
        for e in list.flatten() {
            let ours = e.file_name().to_str().is_some_and(is_part) && e.file_type().is_ok_and(|t| t.is_file());
            let meta = e.metadata().ok();
            let old = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d >= age);
            let empty = meta.is_some_and(|m| m.len() == 0);
            if ours && old && empty {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    pub fn set_hidden(path: &Path, hidden: bool) {
        use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL};
        let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            SetFileAttributesW(w.as_ptr(), if hidden { FILE_ATTRIBUTE_HIDDEN } else { FILE_ATTRIBUTE_NORMAL });
        }
    }

    /// Moves the file `from` to `to`, on the disk at once, and never over one that is there.
    pub fn move_new(from: &Path, to: &Path) -> bool {
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
        let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
        unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), MOVEFILE_WRITE_THROUGH) != 0 }
    }

    /// Where a film landed when it could not go under the name reserved for it: (that name,
    /// where it is). Set by the film's thread, taken when the recording is finished.
    pub(super) static LANDED: std::sync::Mutex<Option<(std::path::PathBuf, std::path::PathBuf)>> = std::sync::Mutex::new(None);

    /// Where the film meant for `to` is: there, or where it landed instead.
    pub(super) fn landed_at(to: &Path) -> std::path::PathBuf {
        LANDED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(t, _)| t == to).map(|(_, at)| at.clone()).unwrap_or_else(|| to.to_path_buf())
    }

    /// Remember the actual path even on a failed start. Cleanup must follow
    /// the file, never another recording that has since taken its name.
    pub(super) fn land(part: &Path, to: &Path) -> bool {
        let at = super::output::settle(part, to);
        let present = !super::empty_film(&at);
        if at != to {
            *LANDED.lock().unwrap_or_else(|e| e.into_inner()) = Some((to.to_path_buf(), at));
        }
        present
    }

    fn settle(part: &Path, to: &Path, made: std::result::Result<(), Ended>) -> std::result::Result<(), Ended> {
        if !land(part, to) && made.is_ok() { Err(Ended { framed: false, why: super::Why::Broke }) } else { made }
    }

    /// Starts making the writer of a `w` x `h` film, into a hidden file of its own in `dir`.
    pub fn prepare(dir: &Path, w: i32, h: i32) -> Option<Ready> {
        let (go, wait) = std::sync::mpsc::channel::<Go>();
        let path = part_name(dir, false);
        let path2 = path.clone();
        let (sound, quality) = writer_settings();
        READY_THREADS.fetch_add(1, Ordering::SeqCst);
        let thread = std::thread::Builder::new().name("film".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = match MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                Ok(()) => {
                    let opened = open(&path2, w, h, sound, quality);
                    // (hidden once it is made: Media Foundation makes the file anew, which a
                    // hidden one already there would refuse)
                    set_hidden(&path2, true);
                    let r = match wait.recv() {
                        Ok(g) => {
                            // (Media Foundation holds the file open, without leave to rename it, until
                            // the writer is let go inside `run`: so only then)
                            let r = run(opened, g.x, g.y, w, h, &path2, &g.stop, &g.paused, &g.first, &g.sources);
                            Some(settle(&path2, &g.to, r))
                        }
                        // Not recorded after all: the writer goes with nothing in it, and its
                        // file with it (once the writer has let go of it).
                        Err(_) => {
                            drop(opened);
                            None
                        }
                    };
                    let _ = MFShutdown();
                    r
                }
                Err(e) => wait.recv().ok().map(|g| settle(&path2, &g.to, Err(ended(&e, &path2, false)))),
            };
            CoUninitialize();
            let r = r.unwrap_or_else(|| {
                for _ in 0..20 {
                    if std::fs::remove_file(&path2).is_ok() || !path2.exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(())
            });
            READY_THREADS.fetch_sub(1, Ordering::SeqCst);
            r
        });
        match thread {
            Ok(t) => Some(Ready { w, h, sound, quality, part: path, go: Some(go), thread: Some(t) }),
            Err(_) => {
                READY_THREADS.fetch_sub(1, Ordering::SeqCst);
                let _ = std::fs::remove_file(&path);
                None
            }
        }
    }

    impl Ready {
        // The writer is prepared during the countdown. Settings may have changed since.
        pub(super) fn matches(&self, w: i32, h: i32) -> bool {
            (self.w, self.h) == (w, h) && (self.sound, self.quality) == writer_settings()
        }

        /// Records the area at (x, y) with the writer made ready, until `stop`, into `to` (a
        /// name already reserved); on the writer's own thread, waited for here.
        #[allow(clippy::too_many_arguments)]
        pub(super) fn record(mut self, x: i32, y: i32, to: &Path, stop: std::sync::Arc<AtomicBool>, paused: std::sync::Arc<super::Pauses>, first: std::sync::Arc<AtomicBool>, sources: Sources) -> std::result::Result<(), Ended> {
            let go = self.go.take().expect("not sent before");
            let thread = self.thread.take().expect("not taken before");
            let _ = go.send(Go { x, y, to: to.to_path_buf(), stop, paused, first, sources });
            thread.join().unwrap_or_else(|_| Err(Ended { why: super::Why::Setup, framed: true }))
        }
    }

    impl Drop for Ready {
        fn drop(&mut self) {
            // (the thread sees the channel closed: it throws the writer away, removes the
            // file and ends, without being waited for here)
            self.go.take();
        }
    }

    /// The pictures on their way into the film. It has `FPS` places a second, each with a picture.
    /// Left to itself the writer fills the places of pictures that were missed (a busy machine,
    /// a screen that gave none) with the *next* picture: that one was then seen as much too early
    /// as the gap was long, ahead of its sound. So each goes to the place nearest to its moment,
    /// and the one before it is written again up to there.
    struct Pictures {
        stream: u32,
        /// The last picture, and the place it was written to.
        shown: Option<(i64, IMFMediaBuffer)>,
    }

    impl Pictures {
        /// The place nearest to a moment of the film (100 ns).
        fn place(ts: i64) -> i64 {
            (ts * FPS as i64 + 5_000_000).div_euclid(10_000_000)
        }

        /// The last picture stands until the place `to`.
        unsafe fn hold(&mut self, writer: &IMFSinkWriter, to: i64) -> Result<()> {
            if let Some((at, buf)) = &mut self.shown {
                if to > *at {
                    Self::put(writer, self.stream, buf, to)?;
                    *at = to;
                }
            }
            Ok(())
        }

        /// A picture read at `ts`. (A second one for the same place is left out.) Returns where
        /// in the film the last one is now.
        unsafe fn show(&mut self, writer: &IMFSinkWriter, buf: IMFMediaBuffer, ts: i64) -> Result<i64> {
            let mut place = Self::place(ts);
            match &self.shown {
                Some((at, _)) if place <= *at => place = *at,
                _ => {
                    self.hold(writer, place - 1)?;
                    Self::put(writer, self.stream, &buf, place)?;
                    self.shown = Some((place, buf));
                }
            }
            Ok(place * 10_000_000 / FPS as i64)
        }

        unsafe fn put(writer: &IMFSinkWriter, stream: u32, buf: &IMFMediaBuffer, place: i64) -> Result<()> {
            let sample = MFCreateSample()?;
            sample.AddBuffer(buf)?;
            sample.SetSampleTime(place * 10_000_000 / FPS as i64)?;
            sample.SetSampleDuration(10_000_000 / FPS as i64)?;
            writer.WriteSample(stream, &sample)
        }
    }

    /// Feed the same moving pattern straight to each MP4 writer, with no capture devices.
    #[test]
    #[ignore = "cargo test --release recorded_quality -- --ignored --nocapture --test-threads=1"]
    fn recorded_quality() {
        const W: i32 = 1280;
        const H: i32 = 720;
        const SIZE: u32 = (W * H * 4) as u32;
        const COUNT: u32 = FPS * 4;
        let path = std::env::temp_dir().join(format!("skyshot-quality-{}.mp4", std::process::id()));
        let mut sizes = [0; 3];
        for (q, size) in sizes.iter_mut().enumerate() {
            let made = unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
                MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
                let made = (|| -> Result<()> {
                    let (mut writer, stream, _, _) = open(&path, W, H, false, q as u8)?;
                    let mut pictures = Pictures { stream, shown: None };
                    let mut noise = crate::samples(0x3482_c3af);
                    for t in 0..COUNT {
                        let buf = MFCreateMemoryBuffer(SIZE)?;
                        let mut p = null_mut();
                        buf.Lock(&mut p, None, None)?;
                        for (i, pixel) in std::slice::from_raw_parts_mut(p, SIZE as usize).chunks_exact_mut(4).enumerate() {
                            let x = i as u32 % W as u32;
                            let y = i as u32 / W as u32;
                            let n = noise.next().unwrap() >> 27;
                            pixel.copy_from_slice(&[(x + t * 7 + n) as u8, (y + n) as u8, (x ^ y ^ t) as u8, 255]);
                        }
                        buf.Unlock()?;
                        buf.SetCurrentLength(SIZE)?;
                        pictures.show(&writer, buf, t as i64 * 10_000_000 / FPS as i64)?;
                    }
                    writer.finish()
                })();
                let _ = MFShutdown();
                CoUninitialize();
                made
            };
            made.unwrap();
            let (_, frames) = super::super::film::clip_frames(&path).unwrap();
            let last = super::super::film::frame(&path, 3950);
            *size = std::fs::metadata(&path).unwrap().len();
            std::fs::remove_file(&path).unwrap();
            eprintln!("{}: {} frames, {} bytes", crate::filmsize::QUALITIES[q].0, frames.len(), size);
            assert_eq!(frames.len(), COUNT as usize);
            assert!(last.is_some());
        }
        assert!(sizes[0] > sizes[1] && sizes[1] > sizes[2], "{sizes:?}");
    }

    /// Pictures read at uneven moments, some missed, one a second late: at every place of the
    /// film the picture shows that was the last one read by then (to the nearest place), never
    /// the one that came after. No clock: the moments are given.
    #[test]
    fn a_missed_picture_is_filled_with_the_one_before_it() {
        const SIZE: u32 = 320 * 240 * 4;
        let ms = [0i64, 34, 80, 116, 164, 199, 299, 330, 332, 390, 466, 500, 1500, 1540];
        let path = std::env::temp_dir().join(format!("skyshot-places-{}.mp4", std::process::id()));
        let made = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let made = (|| -> Result<()> {
                let (mut writer, stream, _, _) = open(&path, 320, 240, false, crate::filmsize::HIGH)?;
                let mut pictures = Pictures { stream, shown: None };
                for (i, t) in ms.iter().enumerate() {
                    let buf = MFCreateMemoryBuffer(SIZE)?;
                    let mut p: *mut u8 = null_mut();
                    buf.Lock(&mut p, None, None)?;
                    std::ptr::write_bytes(p, i as u8 * 16, SIZE as usize);
                    buf.Unlock()?;
                    buf.SetCurrentLength(SIZE)?;
                    pictures.show(&writer, buf, t * 10_000)?;
                }
                writer.finish()
            })();
            let _ = MFShutdown();
            CoUninitialize();
            made
        };
        let frames = super::super::film::clip_frames(&path).map(|c| c.1).unwrap_or_default();
        // (what shows in the middle of each place, by its shade of grey)
        let seen: Vec<i64> = frames.iter().map(|t| super::super::film::frame(&path, t + 5).map_or(-1, |f| (f.px[320 * 100 * 4] as f32 / 16.0).round() as i64)).collect();
        let _ = std::fs::remove_file(&path);
        made.unwrap();
        // (the ninth, 2 ms after the eighth, has no place of its own)
        let want: Vec<i64> = (0..47).map(|place| (0..ms.len()).filter(|i| *i != 8 && Pictures::place(ms[*i] * 10_000) <= place).max().unwrap_or(0) as i64).collect();
        assert_eq!(seen, want, "{frames:?}");
    }

    /// Tests: when each made-up picture was read (on the film, 100 ns) and whether it was white,
    /// and how long after `FAKE_EPOCH` the film began: what a test holds the film against, as a
    /// busy machine reads late, but the film must say when.
    #[cfg(test)]
    pub static READ: std::sync::Mutex<(i64, Vec<(i64, bool)>)> = std::sync::Mutex::new((0, Vec::new()));

    /// Tests: how far the mixer got before Stop, without a final flush.
    #[cfg(test)]
    pub static MIXED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

    /// Tests: the picture after which writing fails as on a full disk (0: none fails).
    #[cfg(test)]
    pub static FAIL_AFTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// How far behind now the sound is written (frames of 48 kHz): a packet comes some
    /// milliseconds after it was heard, and it should find its place still open.
    const SOUND_LAG: i64 = 48_000 * 150 / 1000;

    /// The sound's stream: AAC out, 16-bit PCM in, 48 kHz stereo.
    unsafe fn sound_stream(writer: &IMFSinkWriter) -> Result<u32> {
        use super::super::audio::{CHANNELS, RATE};
        let kind = |sub: &windows::core::GUID| -> Result<IMFMediaType> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, sub)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
            Ok(t)
        };
        let out = kind(&MFAudioFormat_AAC)?;
        // (192 kbit/s: clear speech and music)
        out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, crate::filmsize::SOUND_BITS / 8)?;
        let s = writer.AddStream(&out)?;
        let inp = kind(&MFAudioFormat_PCM)?;
        inp.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, (2 * CHANNELS) as u32)?;
        inp.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 2 * CHANNELS as u32)?;
        writer.SetInputMediaType(s, &inp, None)?;
        Ok(s)
    }

    /// The sound of a recording on its way into the film: each source's packets placed on the
    /// film's timeline, and how many frames are written.
    /// How long the screen took to read, over a recording, for the note (`Ear::report`).
    #[derive(Default)]
    struct Grabs {
        n: u32,
        sum: Duration,
        max: Duration,
    }

    /// Device packets keep their original times, even when delivered across a pause.
    /// Cut only the paused samples from the mix, just before encoding it.
    #[derive(Default)]
    struct Cuts {
        read: i64,
        pauses: std::collections::VecDeque<std::ops::Range<i64>>,
    }

    impl Cuts {
        fn apply(&mut self, mix: &mut Vec<f32>) {
            use super::super::audio::{CHANNELS, RATE};
            let from = self.read;
            self.read += (mix.len() / CHANNELS) as i64;
            if self.pauses.is_empty() {
                return;
            }
            // Ease the two edges over 3 ms so joining different phases cannot click.
            const FADE: i64 = RATE as i64 * 3 / 1000;
            let mut keep = 0;
            for i in 0..mix.len() / CHANNELS {
                let at = from + i as i64;
                let mut gain = FADE;
                for p in &self.pauses {
                    if at < p.start {
                        gain = gain.min(p.start - at);
                        break;
                    }
                    gain = gain.min(at - p.end);
                }
                if gain < 0 {
                    continue;
                }
                for ch in 0..CHANNELS {
                    mix[keep] = mix[i * CHANNELS + ch] * (gain as f32 / FADE as f32);
                    keep += 1;
                }
            }
            mix.truncate(keep);
            while self.pauses.front().is_some_and(|p| p.end <= self.read - FADE) {
                self.pauses.pop_front();
            }
        }
    }

    #[test]
    fn pauses_cut_only_the_samples_inside_them_even_across_buffers() {
        let mut cuts = Cuts::default();
        cuts.pauses.extend([500..800, 900..1100]);
        let mut result = Vec::new();
        for start in [0, 600, 1200] {
            let mut mix: Vec<_> = (start..start + 600).flat_map(|i| [i as f32, -1.0]).collect();
            cuts.apply(&mut mix);
            result.extend(mix);
        }
        assert_eq!(result.len(), 1300 * 2);
        assert_eq!(&result[600..602], &[300.0, -1.0]);
        assert_eq!(&result[1600..1602], &[1300.0, -1.0]);
        assert_eq!(result[1000], 0.0);
        assert!(cuts.pauses.is_empty());
    }

    #[derive(Default)]
    struct Ear {
        /// The moment of the film's frame 0 (`audio::now_100ns`), pauses not cut out.
        t0q: u64,
        cuts: Cuts,
        /// Each source's pieces, and how its packets are joined on (`audio::Track`).
        pieces: Vec<(usize, std::collections::VecDeque<super::super::audio::Piece>, super::super::audio::Track)>,
        written: i64,
        /// For the note (`report`), per source: packets joined on, packets placed by their own
        /// moment (and how far off they were, ms, the first 40), the largest offset of a joined
        /// one (frames), and frames that came too late.
        notes: [(u64, u64, Vec<f32>, i64, i64); 2],
        /// For the note, per source: where its first packet went in the film and its own
        /// moment there (frames), and where its first loud packet went; and the film's frame
        /// of the first loud sound written. What tells a lost start apart from a quiet one.
        starts: [(Option<(i64, i64)>, Option<i64>); 2],
        first_loud: Option<i64>,
    }

    impl Ear {
        /// Leaves a note of how the recording's sound went, numbers only (nothing of the sound),
        /// in the temporary folder: `skyshot-sound-report.txt`, the last recording's. What to
        /// look at when a recording sounds wrong.
        fn report(&self, sources: &[std::sync::Arc<super::super::audio::Source>], film: i64, grabs: &Grabs) {
            use super::super::audio::RATE;
            let mut t = format!("Skyshot {} sound report\nfilm {:.2} s, sound written {:.2} s\n", env!("CARGO_PKG_VERSION"), film as f64 / 1e7, self.written as f64 / RATE as f64);
            t += &format!("first loud sound in the film at {}\n", self.first_loud.map(|f| format!("{:.0} ms", f as f64 * 1000.0 / RATE as f64)).unwrap_or("-".into()));
            // (how long the screen took to read: a picture is stamped when its reading begins)
            t += &format!("pictures {}, reading one took {:.1} ms on average, {:.1} ms at most\n", grabs.n, grabs.sum.as_secs_f64() * 1000.0 / grabs.n.max(1) as f64, grabs.max.as_secs_f64() * 1000.0);
            for src in sources {
                let s = src.seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let n = &self.notes[src.which];
                let span = s.last.saturating_sub(s.first) as f64 / 1e7;
                if s.adjusted > 0 {
                    t += &format!("source {}: {} packet stamps corrected against the capture clock\n", src.which, s.adjusted);
                }
                let rate = if span > 0.5 { s.frames as f64 / span } else { 0.0 };
                t += &format!(
                    "\n[{}] {}\npackets {}, frames {}, sizes {}..{}, without moment {}, silent {}, after a gap {}, failed {}\nframes per second by their moments {:.1}\njoined {}, placed by own moment {} (off by, ms: {:?}), largest offset joined {:.2} ms, late frames dropped {}\n",
                    if src.which == 0 { "computer" } else { "microphone" },
                    s.device,
                    s.packets,
                    s.frames,
                    if s.sizes.0 == u64::MAX { 0 } else { s.sizes.0 },
                    s.sizes.1,
                    s.no_moment,
                    s.silent,
                    s.broken,
                    src.failed.load(Ordering::SeqCst),
                    rate,
                    n.0,
                    n.1,
                    n.2,
                    n.3 as f64 * 1000.0 / RATE as f64,
                    n.4
                );
                {
                    let ms = |f: i64| f as f64 * 1000.0 / RATE as f64;
                    let (first, loud) = self.starts[src.which];
                    t += &format!(
                        "first packet placed at {} ms (its moment {} ms), first loud one at {} ms\n",
                        first.map(|f| format!("{:.0}", ms(f.0))).unwrap_or("-".into()),
                        first.map(|f| format!("{:.0}", ms(f.1))).unwrap_or("-".into()),
                        loud.map(|f| format!("{:.0}", ms(f))).unwrap_or("-".into())
                    );
                }
                if let Some((_, _, track)) = self.pieces.iter().find(|(w, _, _)| *w == src.which) {
                    t += &format!("frames put in (+) or left out (-) to keep on the clock {}\n", track.bent);
                }
                if s.changes > 0 || src.lost.load(Ordering::SeqCst) {
                    t += &format!("device changed {} times and was opened again; gone at the end {}\n", s.changes, src.lost.load(Ordering::SeqCst));
                }
                if src.which == 0 {
                    t += &format!("speakers: latency {:.1} ms, mixing every {:.1} ms; placed {:.1} ms after its moment\n", s.speakers.0 as f64 / 1e4, s.speakers.1 as f64 / 1e4, src.delay.load(Ordering::SeqCst) as f64 / 1e4);
                }
            }
            // (a test's made-up recording leaves the user's own last note alone, and that of
            // another test running at the same time)
            let name = if crate::test_env("SKYSHOT_REC_FAKE").is_some() { format!("skyshot-sound-report-test-{}.txt", std::process::id()) } else { "skyshot-sound-report.txt".into() };
            let _ = std::fs::write(std::env::temp_dir().join(name), t);
            // What the user is told: a source that could not be had, or a microphone that gave
            // nothing at all in a recording of some length (the computer's sound may well be
            // silent: nothing played).
            for src in sources {
                let s = src.seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(n) = source_note(src.which, src.failed.load(Ordering::SeqCst), src.lost.load(Ordering::SeqCst), film, s.peak) {
                    super::sound_note(n);
                }
            }
        }

        /// Writes the sound from where it is up to frame `upto` (silence where nothing was
        /// heard, or while a source was muted).
        unsafe fn write_to(&mut self, writer: &IMFSinkWriter, stream: u32, cap: &super::super::audio::Capture, upto: i64) -> Result<()> {
            self.gather(cap);
            self.put(upto, &mut |pcm, at, len| {
                let bytes = std::mem::size_of_val(pcm) as u32;
                let buf = MFCreateMemoryBuffer(bytes)?;
                let mut p: *mut u8 = null_mut();
                buf.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, p, bytes as usize);
                buf.Unlock()?;
                buf.SetCurrentLength(bytes)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buf)?;
                sample.SetSampleTime(at)?;
                sample.SetSampleDuration(len)?;
                writer.WriteSample(stream, &sample)
            })
        }

        /// Takes what the sources heard, each packet to its place.
        fn gather(&mut self, cap: &super::super::audio::Capture) {
            use super::super::audio::{bend, frame_of, Piece, CHANNELS, RATE};
            for src in &cap.sources {
                if !self.pieces.iter().any(|(w, _, _)| *w == src.which) {
                    self.pieces.push((src.which, Default::default(), Default::default()));
                }
                let (_, pieces, track) = self.pieces.iter_mut().find(|(w, _, _)| *w == src.which).unwrap();
                let note = &mut self.notes[src.which];
                // (in the film when it is heard: the computer's sound comes before the speakers
                // play it)
                let delay = src.delay.load(Ordering::SeqCst);
                for p in src.take() {
                    let len = (p.samples.len() / CHANNELS) as i64;
                    let own = frame_of(p.at + delay, self.t0q, 0);
                    let was = track.next;
                    // (and kept on its moments: a frame doubled or left out now and then)
                    let (at, k) = track.join(own, len);
                    match was {
                        Some(n) if at == n => {
                            note.0 += 1;
                            note.3 = note.3.max((own - n).abs());
                        }
                        Some(n) => {
                            note.1 += 1;
                            if note.2.len() < 40 {
                                note.2.push((own - n) as f32 * 1000.0 / RATE as f32);
                            }
                        }
                        None => {}
                    }
                    let st = &mut self.starts[src.which];
                    if st.0.is_none() {
                        st.0 = Some((at, own));
                    }
                    if st.1.is_none() && p.samples.iter().any(|v| v.abs() > 0.01) {
                        st.1 = Some(at);
                    }
                    pieces.push_back(Piece { at, samples: if k == 0 { p.samples } else { bend(p.samples, k) } });
                }
            }
        }

        /// Mixes the sound up to frame `upto` and hands it to `out`: its samples, its moment and
        /// its length in the film (100 ns).
        fn put(&mut self, upto: i64, out: &mut dyn FnMut(&[i16], i64, i64) -> Result<()>) -> Result<()> {
            use super::super::audio::CHANNELS;
            use crate::ui::recpill::SOUND_BLOCK;
            while self.cuts.read < upto {
                let from = self.cuts.read;
                if let Some(pause) = self.cuts.pauses.iter().find(|p| p.contains(&from)) {
                    // Retire packets inside the pause without making silence for the entire gap.
                    let to = pause.end.min(upto);
                    for (_, packets, _) in &mut self.pieces {
                        packets.retain(|p| p.at + (p.samples.len() / CHANNELS) as i64 > to);
                    }
                    self.cuts.read = to;
                } else {
                    self.put_piece(upto.min(from + SOUND_BLOCK), out)?;
                }
            }
            Ok(())
        }

        fn put_piece(&mut self, upto: i64, out: &mut dyn FnMut(&[i16], i64, i64) -> Result<()>) -> Result<()> {
            use super::super::audio::{place, to_i16, CHANNELS, RATE};
            let frames = (upto - self.cuts.read) as usize;
            let mut mix = vec![0.0f32; frames * CHANNELS];
            for (which, q, _) in &mut self.pieces {
                // (what was heard while it was muted, not only while it is: this comes later)
                for p in q.iter_mut().filter(|p| p.at < upto) {
                    let from = (self.t0q as i64 + p.at * 10_000_000 / RATE as i64).max(0) as u64;
                    crate::ui::recpill::SOUNDS.hush(*which, from, RATE, &mut p.samples);
                }
                self.notes[*which].4 += place(q, self.cuts.read, &mut mix);
            }
            if self.first_loud.is_none() {
                if let Some(i) = mix.iter().position(|v| v.abs() > 0.01) {
                    self.first_loud = Some(self.cuts.read + (i / CHANNELS) as i64);
                }
            }
            self.cuts.apply(&mut mix);
            if mix.is_empty() {
                return Ok(());
            }
            let end = self.written + (mix.len() / CHANNELS) as i64;
            let at = |frame: i64| frame * 10_000_000 / RATE as i64;
            out(&to_i16(&mix), at(self.written), at(end) - at(self.written))?;
            self.written = end;
            Ok(())
        }
    }

    #[test]
    fn a_long_gap_does_not_make_one_giant_audio_buffer() {
        use super::super::audio::{Piece, CHANNELS, MIC, RATE};
        let _one = super::tests::RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        const SECOND: i64 = RATE as i64;
        crate::ui::recpill::SOUNDS.reset([false, false]);
        let mut ear = Ear::default();
        ear.cuts.pauses.push_back(SECOND..4 * SECOND);
        let tone = |at| Piece { at, samples: vec![0.5; CHANNELS] };
        ear.pieces.push((MIC, [tone(500), tone(2 * SECOND), tone(5 * SECOND + 500)].into(), Default::default()));
        let (mut next, mut largest, mut heard) = (0, 0, Vec::new());
        ear.put(6 * SECOND, &mut |pcm, at, duration| {
            assert_eq!(at, next);
            next += duration;
            largest = largest.max(pcm.len() / CHANNELS);
            for (i, frame) in pcm.chunks_exact(CHANNELS).enumerate() {
                if frame[0] != 0 {
                    heard.push(at * SECOND / 10_000_000 + i as i64);
                }
            }
            Ok(())
        }).unwrap();
        assert_eq!(next, 30_000_000);
        assert_eq!(heard, [500, 2 * SECOND + 500]);
        assert!(largest <= RATE as usize, "{largest} frames in one buffer");

        // An open pause also retires queued packets. They must never reach the mixer.
        ear.cuts.pauses.push_back(6 * SECOND..i64::MAX);
        ear.pieces[0].1.push_back(tone(7 * SECOND));
        ear.first_loud = None;
        ear.put(8 * SECOND, &mut |_, _, _| panic!("sound in a pause")).unwrap();
        assert!(ear.pieces[0].1.is_empty());
        assert_eq!(ear.first_loud, None);
    }

    /// A microphone brought back while sound from before that click still waits: what was said
    /// while it was muted is silent in the film, also over a pause.
    #[test]
    fn what_was_said_while_muted_never_reaches_the_film() {
        use super::super::audio::{Piece, CHANNELS, MIC, RATE};
        use crate::ui::recpill::SOUNDS;
        let _one = super::tests::RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        const S: i64 = RATE as i64;
        let t0q = 50_000_000;
        SOUNDS.reset([false, false]);
        // (muted in the film's second 1, brought back in its second 3; paused in between)
        [1, 3].iter().for_each(|s| SOUNDS.toggle_mute(MIC, t0q + s * 10_000_000));
        let mut ear = Ear { t0q, ..Default::default() };
        ear.cuts.pauses.push_back(3 * S / 2..2 * S);
        ear.pieces.push((MIC, (0..40).map(|n| Piece { at: n * S / 10, samples: vec![0.5; S as usize / 10 * CHANNELS] }).collect(), Default::default()));
        let mut all = Vec::new();
        ear.put(4 * S, &mut |pcm, _, _| {
            all.extend(pcm.iter().step_by(CHANNELS).map(|v| *v != 0));
            Ok(())
        })
        .unwrap();
        SOUNDS.reset([false, false]);
        // (half a second of the two is cut out by the pause)
        let near = S as usize / 50;
        assert_eq!(all.len() as i64, 7 * S / 2);
        assert!(all[1..S as usize - near].iter().all(|v| *v) && all[5 * S as usize / 2 + near..].iter().all(|v| *v), "too much is silent");
        assert!(!all[S as usize - near..5 * S as usize / 2 + near].iter().any(|v| *v), "it was heard");
    }

    /// Each sound gives ticks of its own, and every sample of the film is what the chosen ones
    /// gave at that moment: from its first to its last, and on both sides of a pause. (A mute's
    /// two edges: `ui/recpill.rs`.)
    #[test]
    fn every_sample_is_of_the_sounds_that_were_chosen() {
        use super::super::audio::{Piece, CHANNELS, MIC, SYSTEM};
        let _one = super::tests::RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        crate::ui::recpill::SOUNDS.reset([false, false]);
        // (a tick each 97th frame to the left of the computer's, each 61st to the right of the
        // microphone's: some fall together)
        let tick = |which: usize, at: i64, ch: usize| match which {
            SYSTEM if at % 97 == 5 && ch == 0 => 0.5,
            SYSTEM if at % 97 == 5 => 0.25,
            MIC if at % 61 == 7 && ch == 1 => -0.125,
            _ => 0.0f32,
        };
        const LEN: i64 = 12_000;
        const PAUSE: std::ops::Range<i64> = 4_801..7_203;
        for chosen in [vec![SYSTEM], vec![MIC], vec![SYSTEM, MIC]] {
            let mut ear = Ear::default();
            ear.cuts.pauses.push_back(PAUSE);
            for &w in &chosen {
                let len = [480, 441][w];
                let piece = |n: i64| Piece { at: n * len, samples: (0..len * CHANNELS as i64).map(|i| tick(w, n * len + i / 2, (i % 2) as usize)).collect() };
                ear.pieces.push((w, (0..LEN / len + 1).map(piece).collect(), Default::default()));
            }
            let mut film = Vec::new();
            for upto in [1, 479, 4_800, 4_802, 6_000, 7_204, LEN] {
                ear.put(upto, &mut |pcm, _, _| {
                    film.extend_from_slice(pcm);
                    Ok(())
                })
                .unwrap();
            }
            // (eased over the 3 ms on either side of the pause: `Cuts::apply`)
            let eased = |at: i64| (if at < PAUSE.start { PAUSE.start - at } else { at - PAUSE.end }).min(144) as f32 / 144.0;
            let kept: Vec<i64> = (0..LEN).filter(|at| !PAUSE.contains(at)).collect();
            assert_eq!(film.len(), kept.len() * CHANNELS, "{chosen:?}");
            for (&at, heard) in kept.iter().zip(film.chunks_exact(CHANNELS)) {
                for (ch, got) in heard.iter().enumerate() {
                    let want = chosen.iter().map(|w| tick(*w, at, ch)).sum::<f32>() * eased(at) * 32767.0;
                    assert!((*got as f32 - want).abs() <= 1.0, "{chosen:?}: {got}, not {want}, at frame {at}, side {ch}");
                }
            }
        }
    }

    /// What the user is told of a source's sound once the recording is saved, if anything: it
    /// could not be had at all (`failed`: the privacy settings, no device); its device went
    /// during the recording and none came in its place (`lost`: not a matter of privacy, as
    /// the note used to say); a microphone silent throughout a recording of some length (`film`,
    /// 100 ns; `peak` its loudest). The computer's sound may well be silent: nothing played.
    pub(super) fn source_note(which: usize, failed: bool, lost: bool, film: i64, peak: f32) -> Option<(&'static str, &'static str)> {
        use crate::ui::recpill::*;
        let system = which == super::super::audio::SYSTEM;
        if failed {
            Some(if system { SOUND_SYSTEM_FAILED } else { SOUND_MIC_FAILED })
        } else if lost {
            Some(if system { SOUND_SYSTEM_LOST } else { SOUND_MIC_LOST })
        } else if !system && film > (MIC_SILENT_AFTER_S * 1e7) as i64 && peak < MIC_SILENT_PEAK {
            Some(SOUND_MIC_SILENT)
        } else {
            None
        }
    }

    unsafe fn video_type(format: &windows::core::GUID, w: i32, h: i32) -> Result<IMFMediaType> {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        Ok(t)
    }

    /// The sink writer for the film, its picture's stream and its sound's (when it has sound);
    /// and whether sound was chosen but could not be had (no AAC encoder).
    unsafe fn open(path: &Path, w: i32, h: i32, want: bool, quality: u8) -> Result<(Writer, u32, Option<u32>, bool)> {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        // (an MP4 whatever the file is called: a film made ready is written as ".part")
        attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        // (a folder that takes no file: Media Foundation says so only once it writes)
        std::fs::File::create(path).map_err(|e| super::file_code(&e))?;
        let url = HSTRING::from(path.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, &attrs)?;
        let stream = video_stream(&writer, w, h, quality)?;
        // The sound, when it is chosen: its own stream beside the picture's. (No AAC encoder,
        // as on Windows "N" without its media pack: the film is made without sound.)
        // (tests: a made-up screen and sound, see audio::fake_flash)
        let sound = if want { sound_stream(&writer).ok() } else { None };
        Ok((Writer::begin(writer, stream)?, stream, sound, want && sound.is_none()))
    }

    /// Fit oversized selections inside a UHD frame, turned for portrait. The input stays
    /// full size so that Media Foundation scales the cursor and all four edges together.
    pub(crate) fn encoded_size(w: i32, h: i32) -> (i32, i32) {
        // Bounds accepted by the H.264 encoder in either orientation.
        const LONG: i32 = 3840;
        const SHORT: i32 = 2160;
        // Leave native sizes alone through DCI 4K, including square areas that fit the
        // H.264 level 5.2 limit on 16-pixel blocks per picture.
        const MAX_SIDE: i32 = 4096;
        const MAX_BLOCKS: u64 = 36_864;
        if w.max(h) <= MAX_SIDE && (w as u64).div_ceil(16) * (h as u64).div_ceil(16) <= MAX_BLOCKS {
            return (w, h);
        }
        let scale = (LONG as f64 / w.max(h) as f64).min(SHORT as f64 / w.min(h) as f64);
        // Round to an even number of pixels for chroma subsampling.
        let fit = |n: i32| ((n as f64 * scale / 2.0).round() as i32 * 2).max(2);
        (fit(w), fit(h))
    }

    /// The stream of a film's pictures: H.264 out, RGB32 in (the bottom row first), `FPS` of
    /// them a second and a key frame every second.
    pub(in crate::win) unsafe fn video_stream(writer: &IMFSinkWriter, w: i32, h: i32, quality: u8) -> Result<u32> {
        let (ow, oh) = encoded_size(w, h);
        let out = video_type(&MFVideoFormat_H264, ow, oh)?;
        let bitrate = crate::filmsize::bits(ow, oh, quality);
        out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        // (a key frame every second: a recording can be trimmed there without being encoded
        // again, see trim.rs)
        out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, FPS)?;
        let stream = writer.AddStream(&out)?;
        let inp = video_type(&MFVideoFormat_RGB32, w, h)?;
        // (told to the encoder itself too: not every encoder reads it from the kind of film)
        let mut enc: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut enc, 2)?;
        let enc = enc.unwrap();
        // (`SKYSHOT_REC_GOP`, in tests: another spacing, to measure what it costs)
        let gop = crate::test_env("SKYSHOT_REC_GOP").and_then(|v| v.parse().ok()).unwrap_or(FPS);
        enc.SetUINT32(&CODECAPI_AVEncMPVGOPSize, gop)?;
        enc.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
        writer.SetInputMediaType(stream, &inp, &enc)?;
        Ok(stream)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn run(opened: Result<(Writer, u32, Option<u32>, bool)>, x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &super::Pauses, first: &AtomicBool, sources: &Sources) -> std::result::Result<(), Ended> {
        let (mut writer, stream, sound, no_aac) = opened.map_err(|e| ended(&e, path, false))?;
        if no_aac {
            super::sound_note(crate::ui::recpill::SOUND_NO_AAC);
        }
        let fake = crate::test_env("SKYSHOT_REC_FAKE").is_some();
        let fake_pc = crate::test_env("SKYSHOT_REC_FAKE").as_deref() == Some("pc");

        // A bottom-up bitmap: the row order Media Foundation expects for RGB32.
        let screen = gdi::GetDC(null_mut());
        let mem = gdi::CreateCompatibleDC(screen);
        let mut bi: gdi::BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<gdi::BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut c_void = null_mut();
        let dib = gdi::CreateDIBSection(mem, &bi, gdi::DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = gdi::SelectObject(mem, dib);
        let len = (w * h * 4) as u32;

        let res = (|| -> std::result::Result<(), Ended> {
            if dib.is_null() || bits.is_null() {
                return Err(ended(&windows::core::Error::from_win32(), path, false));
            }
            if fake {
                super::super::audio::FAKE_EPOCH.store(super::super::audio::now_100ns(), Ordering::SeqCst);
            }
            let capture = sound.and_then(|_| super::super::audio::Capture::start(sources.system, sources.mic, &sources.mic_id, &sources.mic_name));
            use super::super::audio::{frame_of, now_100ns, RATE};
            let mut ear = Ear::default();
            let t0q = now_100ns();
            ear.t0q = t0q;
            #[cfg(test)]
            if fake {
                *READ.lock().unwrap() = ((t0q - super::super::audio::FAKE_EPOCH.load(Ordering::SeqCst)) as i64, Vec::new());
            }
            let mut clock = super::FilmClock::default();
            let mut last_ts = 0i64;
            let mut end = 0;
            let frame = Duration::from_nanos(1_000_000_000 / FPS as u64);
            let mut n = 0u64;
            let mut grabs = Grabs::default();
            // (pictures written: a film with none is not worth keeping)
            let mut framed = 0u64;
            let mut room = crate::steady::Room::default();
            let mut pictures = Pictures { stream, shown: None };
            // A failure halfway (a full disk, a graphics device lost) ends the loop, not the
            // film: what was recorded until then is finished below and kept if it plays.
            let mut went = (|| -> Result<()> {
                loop {
                    // Check the drive before dating a picture, since that too can take time.
                    if clock.since.is_none() && room.is_gone(|| super::free_space(path)) {
                        return Err(windows::core::HRESULT(super::DISK_FULL as i32).into());
                    }
                    let last = stop.load(Ordering::SeqCst);
                    let grab = clock.read(paused, t0q, |on, at| {
                        let frame = frame_of(at, t0q, 0);
                        if on {
                            ear.cuts.pauses.push_back(frame..i64::MAX);
                        } else {
                            ear.cuts.pauses.back_mut().unwrap().end = frame;
                        }
                    });
                    if let Some(start) = clock.since {
                        if last {
                            end = frame_of(start, t0q, 0);
                            break;
                        }
                        // A packet delivered during the pause can still precede its first click.
                        if let (Some(s), Some(cap)) = (sound, &capture) {
                            ear.write_to(&writer, s, cap, frame_of(grab, t0q, 0) - SOUND_LAG)?;
                        }
                        // How often to drain sound while waiting for Resume or Stop.
                        const PAUSE_POLL: Duration = Duration::from_millis(10);
                        std::thread::sleep(PAUSE_POLL);
                        continue;
                    }
                    let ts = clock.elapsed(grab, t0q) as i64;
                    let given = if fake {
                        let v = if super::super::audio::fake_flash(grab) { 0xff } else { 0 };
                        #[cfg(test)]
                        READ.lock().unwrap().1.push((ts, v != 0));
                        std::ptr::write_bytes(bits as *mut u8, v, len as usize);
                        #[cfg(test)]
                        if crate::test_env("SKYSHOT_REC_FAKE").as_deref() == Some("edges") {
                            // White corners on black reveal cropping even on uniform desktops.
                            let rows = std::slice::from_raw_parts_mut(bits.cast::<u8>(), len as usize);
                            let stripe = w as usize * 4;
                            for (y, row) in rows.chunks_exact_mut(stripe).enumerate() {
                                row.fill(0);
                                if y < h as usize / 8 || y >= h as usize * 7 / 8 {
                                    row[..stripe / 8].fill(255);
                                    row[stripe * 7 / 8..].fill(255);
                                }
                            }
                        }
                        if fake_pc {
                            std::thread::sleep(Duration::from_millis(super::super::audio::FAKE_GRAB_MS));
                        }
                        #[cfg(test)]
                        let given = framed == 0 || crate::test_env("SKYSHOT_REC_FAKE").as_deref() != Some("one-picture");
                        #[cfg(not(test))]
                        let given = true;
                        given
                    } else {
                        gdi::BitBlt(mem, 0, 0, w, h, screen, x, y, gdi::SRCCOPY | gdi::CAPTUREBLT) != 0
                    };
                    if !given {
                        // A failed read may be followed by many more. Keep writing the
                        // previous picture and drain the sound even if Stop comes first.
                        pictures.hold(&writer, Pictures::place(ts))?;
                        if let Some((at, _)) = &pictures.shown {
                            last_ts = at * 10_000_000 / FPS as i64;
                            end = frame_of(grab, t0q, 0) + RATE as i64 / FPS as i64;
                        }
                        if let (Some(s), Some(cap)) = (sound, &capture) {
                            ear.write_to(&writer, s, cap, frame_of(grab, t0q, 0) - SOUND_LAG)?;
                        }
                        if last {
                            break;
                        }
                        std::thread::sleep(frame);
                        continue;
                    }
                    if !fake {
                        crate::capture::draw_cursor(mem, x, y);
                    }
                    gdi::GdiFlush();
                    first.store(true, Ordering::SeqCst);
                    let took = Duration::from_nanos((now_100ns() - grab) * 100);
                    grabs = Grabs { n: grabs.n + 1, sum: grabs.sum + took, max: grabs.max.max(took) };

                    let buf = MFCreateMemoryBuffer(len)?;
                    let mut p: *mut u8 = null_mut();
                    buf.Lock(&mut p, None, None)?;
                    std::ptr::copy_nonoverlapping(bits as *const u8, p, len as usize);
                    buf.Unlock()?;
                    buf.SetCurrentLength(len)?;
                    #[cfg(test)]
                    if FAIL_AFTER.load(Ordering::SeqCst) == framed + 1 {
                        return Err(windows::core::HRESULT(0x8007_0070_u32 as i32).into());
                    }
                    last_ts = pictures.show(&writer, buf, ts)?;
                    framed += 1;
                    end = frame_of(grab, t0q, 0) + RATE as i64 / FPS as i64;
                    // (the sound up to a little before now: what was heard until then has come)
                    if let (Some(s), Some(cap)) = (sound, &capture) {
                        let now = frame_of(now_100ns(), t0q, 0);
                        // A click during a slow write has not yet reached the sound cuts.
                        ear.write_to(&writer, s, cap, frame_of(grab, t0q, 0).min(now - SOUND_LAG))?;
                    }
                    if last {
                        break;
                    }

                    // Sleep to the next frame; when the machine fell behind, skip the missed ones.
                    let elapsed = clock.elapsed(now_100ns(), t0q);
                    n = n.max(elapsed * FPS as u64 / 10_000_000) + 1;
                    let next = n * 10_000_000 / FPS as u64;
                    if next > elapsed {
                        std::thread::sleep(Duration::from_nanos((next - elapsed) * 100));
                    }
                }
                Ok(())
            })();
            #[cfg(test)]
            MIXED.store(ear.cuts.read, Ordering::SeqCst);
            // The sound to the end of the last frame: what was heard last is waited for, then
            // the sources stop (after a failure too: the microphone is not left open).
            if let (Some(s), Some(cap)) = (sound, capture) {
                if went.is_ok() {
                    std::thread::sleep(Duration::from_millis((SOUND_LAG * 1000 / super::super::audio::RATE as i64) as u64));
                    went = ear.write_to(&writer, s, &cap, end);
                }
                let sources = cap.sources.clone();
                cap.stop();
                ear.report(&sources, last_ts, &grabs);
            }
            match went {
                // Stopped before the first picture. Closing the empty writer can itself
                // fail, but no part of a recording has been lost.
                Ok(()) if framed == 0 => Err(Ended { framed: false, why: super::why_of(0, super::low_space(path), false) }),
                Ok(()) => writer.finish().map_err(|e| ended(&e, path, true)),
                Err(e) => {
                    let e = ended(&e, path, framed > 0);
                    // (finished with what it had until then, or it would not play)
                    if e.framed {
                        let _ = writer.finish();
                    }
                    Err(e)
                }
            }
        })();

        gdi::SelectObject(mem, old);
        if !dib.is_null() {
            gdi::DeleteObject(dib);
        }
        gdi::DeleteDC(mem);
        gdi::ReleaseDC(null_mut(), screen);
        // Release the writer's handle before flushing the bytes it left in the file cache.
        drop(writer);
        res.and_then(|()| {
            let flush = crate::steady::sync_film(path, || !super::low_space(path) && super::plays(path));
            #[cfg(test)]
            let flush = if super::FULL_AT_END.lock().unwrap().as_deref() == Some(path) {
                Err(std::io::ErrorKind::StorageFull.into())
            } else { flush };
            flush.map_err(|e| {
                let full = e.kind() == std::io::ErrorKind::StorageFull || super::low_space(path);
                Ended { framed: true, why: if full { super::Why::DiskFull } else { super::Why::Broke } }
            })
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// One made-up recording at a time: the switches they set (`SKYSHOT_REC_FAKE`) are the
    /// process's, and one recording without them would read the real screen and sound.
    pub(in crate::win) static RECORDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_gif_stopped_before_the_first_picture_is_not_a_saved_film() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-empty-{}.gif", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(true), Pauses::default(), AtomicBool::new(false));
        paused.change(true, || 0);
        let made = gif_rec::record(0, 0, 320, 240, &path, &stop, &paused, &first);
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let result = gif_end(made, &path, &first);
        assert!(!first.load(Ordering::SeqCst) && !plays(&path));
        let _ = std::fs::remove_file(path);
        assert_eq!(result, (Outcome::Nothing, Why::Setup));
    }

    #[test]
    fn a_film_stopped_before_the_first_picture_is_not_saved() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-empty-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(true), Pauses::default(), AtomicBool::new(false));
        paused.change(true, || 0);
        let silent = mf::Sources { quality: crate::filmsize::HIGH, system: false, mic: false, mic_id: String::new(), mic_name: String::new() };
        let made = mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, silent);
        std::env::remove_var("SKYSHOT_REC_FAKE");
        assert!(!first.load(Ordering::SeqCst) && !plays(&path));
        let _ = std::fs::remove_file(path);
        let e = made.expect_err("no frames");
        assert_eq!((e.why, e.framed), (Why::Setup, false));
    }

    #[test]
    fn a_gif_does_not_inherit_a_discarded_films_sound_warning() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        sound_note(recpill::SOUND_MIC_FAILED);
        recpill::SOUNDS.reset([false, false]);
        let warning = recpill::SOUNDS.warning().take();
        assert_eq!(warning, None, "a warning from a previous recording");
    }

    /// A GIF recorded from made-up pictures: about 12 frames a second, the first one whole and
    /// the rest only what changed, its length the time recorded, and readable by the trimmer.
    #[test]
    fn a_gif_recording_keeps_its_frames_and_its_time() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-gif-rec-{}.gif", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        let made = std::thread::scope(|sc| {
            sc.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(1_000));
                stop.store(true, Ordering::SeqCst);
            });
            gif_rec::record(0, 0, 320, 240, &path, &stop, &paused, &first)
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let clip = crate::trim::gif_clip(&path);
        let mut d = gif::DecodeOptions::new().read_info(std::fs::File::open(&path).unwrap()).unwrap();
        let mut whole = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() {
            whole.push((f.left, f.top, f.width, f.height) == (0, 0, 320, 240));
        }
        let _ = std::fs::remove_file(&path);
        assert!(made.is_ok() && first.load(Ordering::SeqCst));
        let clip = clip.expect("it reads");
        assert!(clip.keys.len() >= 10, "{} frames", clip.keys.len());
        assert!((950..=1_250).contains(&clip.len_ms), "{} ms", clip.len_ms);
        assert!(whole[0] && !whole[1..].iter().any(|&w| w), "{whole:?}");
    }

    /// Measuring, not a check (run alone, with `--ignored --nocapture`): how long a film takes from the call that records it to its first picture,
    /// three times in a row, made-up pictures and sound.
    #[test]
    #[ignore = "a clock: run alone, on a quiet computer"]
    fn record_start_measured() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        for (w, h, made) in [(1920, 1080, false), (1920, 1080, false), (3840, 2160, false), (1920, 1080, true), (1920, 1080, true), (3840, 2160, true)] {
            let path = std::env::temp_dir().join(format!("skyshot-start-{}.mp4", std::process::id()));
            let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(Pauses::default()), Arc::new(AtomicBool::new(false)));
            // (made ready while the area is chosen: a second, as a person takes at least)
            let ready = made.then(|| mf::prepare(&std::env::temp_dir(), w, h).unwrap());
            if made {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            let t0 = Instant::now();
            let took = std::thread::scope(|sc| {
                let waiter = sc.spawn(|| {
                    while !first.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                    let took = t0.elapsed();
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    stop.store(true, Ordering::SeqCst);
                    took
                });
                let _ = match ready {
                    Some(r) => r.record(0, 0, &path, stop.clone(), paused.clone(), first.clone(), mf::Sources::chosen()),
                    None => mf::record(0, 0, w, h, &path, &stop, &paused, &first, mf::Sources::chosen()),
                };
                waiter.join().unwrap()
            });
            let _ = std::fs::remove_file(&path);
            println!("{w}x{h} {}: first picture {:.0} ms after the call", if made { "made ready" } else { "made then" }, took.as_secs_f64() * 1000.0);
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
    }

    #[test]
    fn trim_shows_the_first_picture_even_if_the_decoder_takes_its_time() {
        use super::super::film;
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "pictures");
        let dir = folder("short preview");
        let path = dir.join("short.mp4");
        let (stop, first) = (AtomicBool::new(false), AtomicBool::new(false));
        let sources = mf::Sources { quality: crate::filmsize::HIGH, system: false, mic: false, mic_id: String::new(), mic_name: String::new() };
        let made = std::thread::scope(|s| {
            s.spawn(|| {
                super::super::audio::wait_for(|| first.load(Ordering::SeqCst), std::time::Duration::from_secs(5));
                std::thread::sleep(std::time::Duration::from_millis(250));
                stop.store(true, Ordering::SeqCst);
            });
            mf::record(0, 0, 320, 240, &path, &stop, &Pauses::default(), &first, sources)
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        made.expect("a short film");
        let mut pictures = Vec::new();
        film::SLOW_START.set(true);
        film::play(&path, 0, 50, &AtomicBool::new(false), |ms, _| {
            pictures.push(ms);
            true
        });
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(pictures.first(), Some(&0), "slow decoder skipped the whole selection");
    }

    #[test]
    fn an_unprepared_recording_does_not_take_an_occupied_name() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("direct save");
        for ext in ["gif", "mp4"] {
            let path = output::reserve(&dir, "Recording", ext);
            std::fs::write(&path, b"somebody else's file").unwrap();
            let result = write_recording(&path, false, |file| {
                std::fs::write(file, b"our film").unwrap();
                (Outcome::Plays, Why::Fine)
            });
            let landed = mf::landed_at(&path);
            mf::LANDED.lock().unwrap_or_else(|e| e.into_inner()).take();
            assert_eq!(std::fs::read(&path).unwrap(), b"somebody else's file", "recording replaced an occupied name");
            assert_eq!(result, (Outcome::Plays, Why::Fine));
            assert_eq!(std::fs::read(&landed).unwrap(), b"our film");
            assert_eq!(landed.extension().unwrap(), ext);
            let result = write_recording(&path, false, |_| (Outcome::Nothing, Why::Setup));
            assert_eq!(result.0, Outcome::Nothing);
            assert_ne!(mf::landed_at(&path), path, "cleanup would delete an unrelated file");
            mf::LANDED.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Waits up to 5 s for every prepared writer's thread to end.
    fn ready_threads_end() -> bool {
        super::super::audio::wait_for(|| mf::READY_THREADS.load(Ordering::SeqCst) == 0, std::time::Duration::from_secs(5))
    }

    /// A folder of its own for a test, empty.
    fn folder(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("skyshot-rec-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(d: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    fn hidden(p: &std::path::Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        std::fs::metadata(p).is_ok_and(|m| m.file_attributes() & 2 != 0)
    }

    /// A film whose writer was made while the area was chosen starts at once when Record is
    /// pressed (the writer takes some 0.4 s to make), and plays. Until then it is written into
    /// a hidden file of its own (no "Recording" shows in the folder); once done, the film is
    /// under the name reserved for it, not hidden, and nothing else is left.
    #[test]
    fn a_film_made_ready_starts_at_once_and_plays() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let dir = folder("ready");
        let ready = mf::prepare(&dir, 320, 240).expect("made ready");
        assert_eq!((ready.w, ready.h, ready.sound), (320, 240, true));
        let was = crate::config::get().rec_quality;
        assert!(ready.matches(320, 240));
        crate::config::update(|c| c.rec_quality = (was + 1) % 3);
        let stale = ready.matches(320, 240);
        crate::config::update(|c| c.rec_quality = was);
        assert!(!stale && ready.matches(320, 240));
        std::thread::sleep(std::time::Duration::from_millis(1_500));
        let before = names(&dir);
        let was_hidden = hidden(&ready.part);
        let path = output::reserve(&dir, "Recording", "mp4");
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(Pauses::default()), Arc::new(AtomicBool::new(false)));
        let t0 = Instant::now();
        let (made, took) = std::thread::scope(|sc| {
            let waiter = sc.spawn(|| {
                let seen = super::super::audio::wait_for(|| first.load(Ordering::SeqCst), std::time::Duration::from_secs(5));
                let took = t0.elapsed();
                std::thread::sleep(std::time::Duration::from_millis(600));
                stop.store(true, Ordering::SeqCst);
                seen.then_some(took)
            });
            let made = ready.record(0, 0, &path, stop.clone(), paused.clone(), first.clone(), mf::Sources::chosen());
            (made, waiter.join().unwrap())
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let clip = super::super::film::clip(&path);
        let (after, film_hidden) = (names(&dir), hidden(&path));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(made.is_ok(), "{made:?}");
        assert!(before.len() == 1 && before[0].starts_with(".Skyshot film ") && before[0].ends_with(".part"), "{before:?}");
        assert!(was_hidden, "the film made ready is not hidden");
        let took = took.expect("a first picture");
        assert!(took < std::time::Duration::from_millis(150), "first picture {took:?} after Record");
        assert!(clip.expect("it plays").len_ms >= 400);
        assert_eq!(after, [path.file_name().unwrap().to_string_lossy().into_owned()]);
        assert!(!film_hidden, "the film is hidden");
        assert!(ready_threads_end(), "the writer's thread did not end");
    }

    #[test]
    fn a_failed_prepared_writer_never_owns_a_reused_name() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "pictures");
        let dir = folder("missing-prepared");
        let ready = mf::prepare(&dir.join("gone"), 320, 240).unwrap();
        let part = ready.part.clone();
        let name = output::reserve(&dir, "Recording", "mp4");
        std::fs::write(&name, b"another file").unwrap();
        let stop = Arc::new(AtomicBool::new(true));
        let result = ready.record(0, 0, &name, stop, Arc::default(), Arc::default(), mf::Sources::chosen());
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let cleanup = mf::landed_at(&name);
        mf::LANDED.lock().unwrap_or_else(|e| e.into_inner()).take();
        assert!(!result.unwrap_err().framed);
        assert_eq!(cleanup, part, "failed recording would remove another file");
        assert_eq!(std::fs::read(&name).unwrap(), b"another file");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The sound chosen when Record is pressed is the sound recorded, even with a writer made
    /// ready before: switching the microphone off with its chip after the area was chosen
    /// keeps it out of the film (and the other way round): the computer beeps as the made-up
    /// screen flashes, the microphone hums and beeps half a second after.
    #[test]
    fn the_sound_chosen_at_record_is_recorded_by_a_film_made_ready() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "chosen");
        let dir = folder("chosen");
        let (mut seen, mut heard) = (Vec::new(), Vec::new());
        for (before, after) in [((true, true), (true, false)), ((true, false), (false, true))] {
            crate::config::update(|c| (c.rec_sound, c.rec_mic) = before);
            let ready = mf::prepare(&dir, 320, 240).expect("made ready");
            std::thread::sleep(std::time::Duration::from_millis(800));
            crate::config::update(|c| (c.rec_sound, c.rec_mic) = after);
            *super::super::audio::STARTED_WITH.lock().unwrap() = None;
            let path = output::reserve(&dir, "Recording", "mp4");
            let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(Pauses::default()), Arc::new(AtomicBool::new(false)));
            let made = std::thread::scope(|sc| {
                sc.spawn(|| {
                    super::super::audio::wait_for(|| first.load(Ordering::SeqCst), std::time::Duration::from_secs(5));
                    std::thread::sleep(std::time::Duration::from_millis(2_300));
                    stop.store(true, Ordering::SeqCst);
                });
                ready.record(0, 0, &path, stop.clone(), paused.clone(), first.clone(), mf::Sources::chosen())
            });
            assert!(made.is_ok(), "{made:?}");
            seen.push(*super::super::audio::STARTED_WITH.lock().unwrap());
            let film = super::super::film::sound_samples(&path).expect("its sound").0;
            let hums = film.chunks_exact(480).skip(20).filter(|c| c.iter().any(|s| s.abs() > 0.04)).count() * 480 > film.len() * 8 / 10;
            let (flashes, beeps) = super::super::film::flashes_and_beeps(&path).expect("it plays");
            let on_one = beeps.iter().filter(|b| flashes.iter().any(|f| (f - *b).abs() <= 60)).count();
            assert!(!beeps.is_empty() && !flashes.is_empty(), "{flashes:?} {beeps:?}");
            heard.push((hums, on_one, beeps.len() - on_one));
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
        crate::config::update(|c| (c.rec_sound, c.rec_mic) = (false, false));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(seen, [Some((true, false)), Some((false, true))]);
        assert!(matches!(heard[..], [(false, 1.., 0), (true, 0, 1..)]), "{heard:?}");
        assert!(ready_threads_end(), "the writer's thread did not end");
    }

    /// A writer made ready for an area that is not recorded after all (the overlay closed, the
    /// area changed size) is thrown away with its file, whether it was still being made or
    /// was done, and its thread ends.
    #[test]
    fn a_film_made_ready_and_not_recorded_leaves_nothing() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        for wait in [0, 1_500] {
            let dir = folder(&format!("unready-{wait}"));
            let ready = mf::prepare(&dir, 640, 480).expect("made ready");
            std::thread::sleep(std::time::Duration::from_millis(wait));
            let t0 = Instant::now();
            drop(ready);
            // (dropping it does not wait for the writer: the overlay closes at once)
            assert!(t0.elapsed() < std::time::Duration::from_millis(50));
            assert!(ready_threads_end(), "the writer's thread did not end ({wait} ms)");
            let left = names(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            assert!(left.is_empty(), "left behind ({wait} ms): {left:?}");
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
    }

    #[test]
    fn a_large_selection_keeps_its_shape_and_orientation() {
        for (w, h) in [(4096, 2160), (2880, 2880), (3840, 2160), (1920, 1080), (320, 240), (1440, 2560)] {
            assert_eq!(mf::encoded_size(w, h), (w, h));
        }
        assert_eq!(mf::encoded_size(2880, 5120), (2160, 3840));
        assert_eq!(mf::encoded_size(5120, 2160), (3840, 1620));
        assert_eq!(mf::encoded_size(4320, 4320), (2160, 2160));
    }

    /// A prepared writer and a cold one both take the whole selection, even on an 8K screen.
    #[test]
    fn a_screen_larger_than_4k_fits_the_encoder() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "edges");
        let dir = folder("large");
        let stop = Arc::new(AtomicBool::new(true));
        let off = Arc::new(Pauses::default());
        let first = Arc::new(AtomicBool::new(false));
        let mut films = Vec::new();
        for (i, (w, h)) in [(5120, 2880), (7680, 4320), (5120, 1440)].into_iter().enumerate() {
            let path = output::reserve(&dir, "Recording", "mp4");
            let silent = mf::Sources { quality: crate::filmsize::HIGH, system: false, mic: false, mic_id: String::new(), mic_name: String::new() };
            let made = if i == 0 {
                mf::record(0, 0, w, h, &path, &stop, &off, &first, silent)
            } else {
                mf::prepare(&dir, w, h).unwrap().record(0, 0, &path, stop.clone(), off.clone(), first.clone(), silent)
            };
            let frame = super::super::film::frame(&path, 0);
            let size = frame.map(|img| {
                let (w, h) = (img.w as usize, img.h as usize);
                let light = |x: usize, y: usize| img.px[(y * w + x) * 4] > 160;
                for x in [8, w - 9] {
                    for y in [8, h - 9] {
                        assert!(light(x, y), "lost corner at {x}, {y}");
                    }
                }
                assert!(!light(w / 2, h / 2));
                (w, h)
            });
            films.push((made, size));
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
        std::fs::remove_dir_all(dir).unwrap();
        for ((made, size), expected) in films.into_iter().zip([(3840, 2160), (3840, 2160), (3840, 1080)]) {
            assert!(made.is_ok(), "{made:?}");
            assert_eq!(size, Some(expected));
        }
    }

    #[test]
    fn a_failed_last_flush_is_not_a_success_even_when_the_film_plays() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "pictures");
        let dir = folder("last-write");
        let first = dir.join("full.mp4");
        let next = dir.join("next.mp4");
        let record = |path: &std::path::Path| {
            let stop = AtomicBool::new(true);
            let off = Pauses::default();
            mf::record(0, 0, 320, 240, path, &stop, &off, &AtomicBool::new(false), mf::Sources::chosen())
        };
        *FULL_AT_END.lock().unwrap() = Some(first.clone());
        let unknown = free_space(&first).is_none();
        let cut = record(&first);
        *FULL_AT_END.lock().unwrap() = None;
        let good = record(&next);
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let kept = plays(&first) && plays(&next);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(unknown && good.is_ok() && kept);
        let error = cut.expect_err("the last write failed");
        assert!(error.framed && error.why == Why::DiskFull);
    }

    #[test]
    fn a_scanner_that_allows_playback_does_not_cut_a_film_short() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("scanner-finished");
        let path = dir.join("closed.mp4");
        std::fs::write(&path, b"closed").unwrap();
        let hold = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let complete = crate::steady::sync_film(&path, || std::fs::read(&path).unwrap() == b"closed");
        let unreadable = crate::steady::sync_film(&path, || false);
        drop(hold);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(complete.is_ok() && unreadable.is_err());
    }

    #[test]
    fn a_scanner_holds_two_recordings_past_the_second_look() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("scanner");
        let part = dir.join(".Skyshot film 1-0.part");
        let waiting = dir.join(".Recording 7.mp4.0123456789abcdef.saving");
        let mut held = Vec::new();
        for p in [&part, &waiting] {
            std::fs::write(p, [7; 5000]).unwrap();
            held.push(std::fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap());
        }
        let mut elapsed = 0;
        let mut seen = Vec::new();
        let mut said = Vec::new();
        retry(&dir, |wait| {
            elapsed += wait.as_secs();
            assert!(elapsed < 1500 && wait.as_secs() <= 300);
            if elapsed >= 75 {
                held.clear();
            }
        }, || false, |found, pending| {
            seen.extend(found);
            said.extend(pending);
        });
        assert_eq!(seen.len(), 2);
        assert_eq!(said, [part]);
        for (path, plays) in seen {
            assert!(!plays && !hidden(&path) && path.extension().unwrap() == "mp4");
            assert_eq!(std::fs::read(path).unwrap(), [7; 5000]);
        }
        assert_eq!(names(&dir), ["Recording 7.mp4", "Unfinished recording 1.mp4"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_recording_started_during_the_scan_is_left_alone() {
        let dir = folder("new-film");
        let part = dir.join(".Skyshot film 2-0.part");
        std::fs::write(&part, b"in progress").unwrap();
        let mut checks = 0;
        let mut waited = false;
        retry(&dir, |_| {
            assert!(part.is_file() && !waited);
            waited = true;
            std::fs::remove_file(&part).unwrap();
        }, || {
            checks += 1;
            checks > 1
        }, |_, _| panic!("a live film was reported"));
        assert!(waited);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// At start-up the hidden files of films made ready that a sudden end left behind go, if
    /// older than a minute; one being made now, and anything not Skyshot's, stays.
    #[test]
    fn stale_films_made_ready_are_swept_away() {
        let dir = folder("sweep");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
        for (name, aged) in [(".Skyshot film 1-0.part", true), (".Skyshot film 2-0.part", false), (".other.part", true), ("Recording 1.mp4", true), (".Skyshot film 3-0.part.txt", true)] {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            if aged {
                f.set_modified(old).unwrap();
            }
        }
        mf::sweep_parts(&dir, std::time::Duration::from_secs(60));
        let left = names(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, [".Skyshot film 2-0.part", ".Skyshot film 3-0.part.txt", ".other.part", "Recording 1.mp4"]);
    }

    /// A hidden film file that holds a recording (its renaming failed when it was done) is
    /// the only copy of that film: the sweep at start-up never takes it away, however old.
    /// Only empty ones, made ready and never recorded into, go.
    #[test]
    fn a_film_file_that_holds_a_recording_is_never_swept_away() {
        let dir = folder("sweep-kept");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for (name, bytes) in [(".Skyshot film 1-0.part", 0usize), (".Skyshot film 2-0.part", 200_000)] {
            let mut f = std::fs::File::create(dir.join(name)).unwrap();
            std::io::Write::write_all(&mut f, &vec![7u8; bytes]).unwrap();
            f.set_modified(old).unwrap();
        }
        mf::sweep_parts(&dir, std::time::Duration::from_secs(60));
        let left = names(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, [".Skyshot film 2-0.part"]);
    }

    /// A finished film whose own name is held by another program (it cannot be moved or copied
    /// there) is not lost: it lands whole under another name beside it, and that is where it is
    /// said to be; the empty file that held the name is not left as if it were the film.
    #[test]
    fn a_film_whose_name_is_locked_lands_whole_under_another_name() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("locked");
        let part = dir.join(".Skyshot film 9-0.part");
        let film: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&part, &film).unwrap();
        let to = dir.join("Recording 1.mp4");
        let lock = std::fs::OpenOptions::new().write(true).create(true).share_mode(0).open(&to).unwrap();
        let at = output::settle(&part, &to);
        drop(lock);
        let whole = std::fs::read(&at).ok();
        let left = names(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_ne!(at, to, "said to be where it could not go");
        assert!(whole.as_deref() == Some(&film[..]), "the film is not whole at {at:?}");
        assert!(at.file_name().unwrap().to_string_lossy().ends_with(".mp4"), "{at:?}");
        assert!(!left.iter().any(|n| n.ends_with(".part")), "{left:?}");
    }

    /// The CPU time this process has used so far.
    fn cpu() -> std::time::Duration {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        unsafe {
            let mut t = [zeroed::<FILETIME>(); 4];
            GetProcessTimes(GetCurrentProcess(), &mut t[0], &mut t[1], &mut t[2], &mut t[3]);
            let ft = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
            std::time::Duration::from_nanos((ft(t[2]) + ft(t[3])) * 100)
        }
    }

    /// Measuring, not a check (run alone, with `--ignored --nocapture`): how
    /// many frames a second a GIF of made-up pictures gets at 1080p and 4K, and the CPU it costs.
    #[test]
    #[ignore = "a clock: run alone, on a quiet computer"]
    fn gif_speed_measured() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        for (w, h) in [(1920, 1080), (3840, 2160)] {
            for mode in ["window", "motion"] {
                std::env::set_var("SKYSHOT_REC_FAKE", mode);
                let path = std::env::temp_dir().join(format!("skyshot-gif-speed-{}.gif", std::process::id()));
                let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
                let secs = 4.0;
                let (t0, c0) = (Instant::now(), cpu());
                std::thread::scope(|sc| {
                    sc.spawn(|| {
                        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
                        stop.store(true, Ordering::SeqCst);
                    });
                    gif_rec::record(0, 0, w, h, &path, &stop, &paused, &first).expect("recorded");
                });
                let (wall, used) = (t0.elapsed(), cpu() - c0);
                let clip = crate::trim::gif_clip(&path).expect("it reads");
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                let _ = std::fs::remove_file(&path);
                println!(
                    "{w}x{h} {mode}: {} frames in {:.2} s = {:.1} fps, CPU {:.2} cores, {:.1} MB, film {:.2} s",
                    clip.keys.len(),
                    secs,
                    clip.keys.len() as f64 / secs,
                    used.as_secs_f64() / wall.as_secs_f64(),
                    size as f64 / 1e6,
                    clip.len_ms as f64 / 1000.0
                );
            }
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
    }

    /// Stop during a run of failed reads. The last picture and the sound must run
    /// to the last attempt, even if there is never another successful read.
    #[test]
    fn a_missing_screen_does_not_leave_the_sound_waiting() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "one-picture");
        let path = std::env::temp_dir().join(format!("skyshot-missing-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        mf::READ.lock().unwrap().1.clear();
        let made = std::thread::scope(|s| {
            s.spawn(|| {
                super::super::audio::wait_for(|| mf::READ.lock().unwrap().1.len() >= 14, std::time::Duration::from_secs(15));
                stop.store(true, Ordering::SeqCst);
            });
            mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen())
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let last = mf::READ.lock().unwrap().1.last().unwrap().0 as u64 / 10_000;
        let video = super::super::film::clip_frames(&path);
        let sound = super::super::film::sound_samples(&path);
        let _ = std::fs::remove_file(&path);
        made.expect("the film still plays");
        let (_, frames) = video.unwrap();
        let (samples, rate) = sound.unwrap();
        let heard = samples.len() as u64 * 1000 / rate as u64;
        let shown = frames.last().copied().unwrap();
        assert!(mf::MIXED.load(Ordering::SeqCst) > 0, "all sound still queued at Stop");
        assert!(shown.abs_diff(last) <= 40, "last attempt at {last} ms, last picture at {shown} ms");
        assert!(heard.abs_diff(last) <= 100, "last attempt at {last} ms, sound ends at {heard} ms");
    }

    /// A recording whose writing fails halfway, as on a full disk (`mf::FAIL_AFTER`): the film
    /// is finished with what it had and plays, the note says the disk is full (not "Try a
    /// smaller area"), and its sound's sources are stopped (they ran on, the microphone open).
    #[test]
    fn a_recording_that_breaks_halfway_keeps_what_it_had_and_says_why() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-broken-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        mf::FAIL_AFTER.store(20, Ordering::SeqCst);
        // (a stop all the same, should it not break)
        let stopper = std::thread::scope(|sc| {
            sc.spawn(|| {
                let limit = Instant::now() + std::time::Duration::from_secs(5);
                while Instant::now() < limit && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                stop.store(true, Ordering::SeqCst);
            });
            let made = mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen());
            stop.store(true, Ordering::SeqCst);
            made
        });
        mf::FAIL_AFTER.store(0, Ordering::SeqCst);
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let running = super::super::audio::FAKE_RUNNING.load(Ordering::SeqCst);
        let clip = super::super::film::clip(&path);
        let _ = std::fs::remove_file(&path);
        let e = stopper.expect_err("it broke");
        assert_eq!(e.why, Why::DiskFull);
        assert!(e.framed);
        let clip = clip.expect("the film it had plays");
        assert!(clip.len_ms >= 400, "{} ms", clip.len_ms);
        assert_eq!(running, 0, "its sound is still being captured");
        assert_eq!(ended_note(e.why, true).unwrap().0, "Recording stopped early");
    }

    fn test_control(path: PathBuf) -> Rec {
        let mine = |name: &str, l| (name.to_string(), R { l, t: 0, r: l + 1920, b: 1080 });
        Rec {
            stop: Arc::default(),
            thread: None,
            done: Default::default(),
            path,
            frame: null_mut(),
            pill: null_mut(),
            layer: Layer::new(400, 80).unwrap(),
            pos: (0, 0),
            started: Instant::now(),
            scale: 1.0,
            hover: None,
            hot: [0.0; 4],
            bars: [0.0; 2],
            press: crate::ui::anim::Press::new(),
            swap: 1.0,
            last: Instant::now(),
            note: None,
            stopping: false,
            paused: Arc::default(),
            paused_since: None,
            paused_total: std::time::Duration::ZERO,
            busy: null_mut(),
            intro: None,
            again: None,
            area: R { l: 200, t: 150, r: 700, b: 480 },
            screens: vec![mine("1", 0), mine("2", 1920)],
            screen_gone: false,
        }
    }

    #[test]
    fn an_old_timer_cannot_dismiss_a_new_recording_control() {
        let leaving = Leaving {
            pill: null_mut(),
            layer: Layer::new(4, 4).unwrap(),
            pos: (0, 0),
            scale: 1.0,
            t0: Instant::now() - std::time::Duration::from_secs(2),
        };
        LEAVING.with(|l| *l.borrow_mut() = Some(leaving));
        // A different address identifies a stale message. No window is presented.
        unsafe { wndproc(std::ptr::dangling_mut(), WM_TIMER, T_LEAVE, 0) };
        let kept = LEAVING.with(|l| l.borrow_mut().take().is_some());
        assert!(kept, "another control's timer ended the current exit");
    }

    #[test]
    fn a_second_departure_tick_waits_for_the_outer_frame() {
        LEAVING.with(|l| {
            let _drawing = l.borrow_mut();
            assert!(!leave_frame(null_mut()));
        });
    }

    #[test]
    fn losing_a_display_while_painting_still_stops_the_recording() {
        REC.with(|c| {
            let mut painting = c.borrow_mut();
            *painting = Some(test_control(PathBuf::new()));
            screens_are(&[]);
        });
        let r = REC.with(|c| c.borrow_mut().take()).unwrap();
        assert!(r.screen_gone && r.stop.load(Ordering::SeqCst), "display change lost");
    }

    /// Windows can dispatch a second command while the control is being drawn.
    /// No later timer tick should be needed to deliver it.
    #[test]
    fn painting_the_control_cannot_drop_pause_stop_or_completion() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let rec = test_control(PathBuf::new());
        let stop_requested = rec.stop.clone();
        REC.with(|c| *c.borrow_mut() = Some(rec));
        REC.with(|c| {
            let _painting = c.borrow_mut();
            toggle_pause();
            stop();
            toggle_pause();
        });
        let paused = REC.with(|c| c.borrow().as_ref().unwrap().paused_since.is_some());
        let closed = std::panic::catch_unwind(|| REC.with(|c| {
            let _painting = c.borrow_mut();
            finished_quietly(Outcome::Unsure);
        }));
        let done = !active();
        REC.with(|c| c.borrow_mut().take());
        assert!(paused && stop_requested.load(Ordering::SeqCst), "Pause or Stop lost while painting");
        assert!(closed.is_ok() && done, "nested completion failed");
    }

    #[test]
    fn a_release_alone_cannot_stop_or_pause_a_recording() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let rec = test_control(PathBuf::new());
        let stop = rec.stop.clone();
        REC.with(|c| *c.borrow_mut() = Some(rec));
        let up = |distance: f32| {
            let x = (recpill::PM + recpill::pill_w() - distance).round() as isize;
            let y = (recpill::PM + recpill::PH / 2.0).round() as isize;
            unsafe { wndproc(null_mut(), WM_LBUTTONUP, 0, x | (y << 16)) };
        };
        up(54.0);
        up(20.0);
        let untouched = !stop.load(Ordering::SeqCst) && REC.with(|c| c.borrow().as_ref().unwrap().paused_since.is_none());
        REC.with(|c| c.borrow_mut().as_mut().unwrap().press.down(Some(Button::Stop)));
        unsafe { wndproc(null_mut(), WM_CAPTURECHANGED, 0, 0) };
        up(20.0);
        let cancelled = !stop.load(Ordering::SeqCst);
        REC.with(|c| c.borrow_mut().as_mut().unwrap().press.down(Some(Button::Stop)));
        up(20.0);
        REC.with(|c| c.borrow_mut().take());
        assert!(untouched && cancelled, "a release with no press acted on the recording");
        assert!(stop.load(Ordering::SeqCst), "a matching click still works");
    }

    /// A recording whose screen is unplugged is stopped there, and says so once it is saved; not
    /// when another screen goes. What may be a film is then still there, whatever is known of it.
    #[test]
    fn a_recording_on_a_screen_that_goes_stops_and_says_so() {
        let mine = |name: &str, l| (name.to_string(), R { l, t: 0, r: l + 1920, b: 1080 });
        let dir = folder("screen-gone");
        let film = dir.join("Recording 1.mp4");
        std::fs::write(&film, b"not to its end").unwrap();
        let rec = test_control(film.clone());
        let stop = rec.stop.clone();
        assert!(screens().iter().all(|(name, s)| !name.is_empty() && s.l < s.r && s.t < s.b));
        REC.with(|c| *c.borrow_mut() = Some(rec));
        let ended_for = |why| REC.with(|c| c.borrow().as_ref().unwrap().ended_for(why));
        screens_are(&[mine("1", 0)]);
        assert!(!stop.load(Ordering::SeqCst), "another screen went");
        assert_eq!(ended_for(Why::Fine), Why::Fine);
        screens_are(&[mine("2", 1920)]);
        assert!(stop.load(Ordering::SeqCst), "it films a screen that is gone");
        assert_eq!((ended_for(Why::Fine), ended_for(Why::DiskFull)), (Why::ScreenGone, Why::DiskFull));
        finished_quietly(Outcome::Unsure);
        assert!(!active() && film.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where Windows makes no window for the control nothing is recorded: a recording nobody sees
    /// cannot be stopped either.
    #[test]
    fn nothing_is_recorded_without_its_control() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let dir = folder("no-control");
        let was = crate::config::get();
        crate::config::update(|c| (c.videos_dir, c.rec_sound) = (dir.to_string_lossy().into_owned(), false));
        NO_CONTROL.set(true);
        start_with(200, 150, 700, 480, false, None, None);
        NO_CONTROL.set(false);
        let runs = active();
        if runs {
            stop();
            let t = Instant::now();
            while t.elapsed().as_secs() < 20 && REC.with(|r| r.borrow().as_ref().is_some_and(|r| r.done.lock().unwrap().is_none())) {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            finished_quietly(Outcome::Plays);
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
        crate::config::update(|c| (c.videos_dir, c.rec_sound) = (was.videos_dir, was.rec_sound));
        assert!(!runs && names(&dir).is_empty(), "it records, and nothing shows it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stalled_gif_runs_to_the_space_check() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "gif-stalled");
        let dir = folder("gif-stalled");
        let path = dir.join("Recording 1.gif");
        *FREE.lock().unwrap() = Some(10 << 20);
        let made = gif_rec::record(0, 0, 128, 96, &path, &AtomicBool::new(false), &Pauses::default(), &AtomicBool::new(false));
        *FREE.lock().unwrap() = None;
        std::env::remove_var("SKYSHOT_REC_FAKE");
        assert_eq!(made, Err(DISK_FULL as i32));
        let clip = crate::trim::gif_clip(&path).unwrap();
        assert_eq!(clip.keys.len(), 1);
        assert!(clip.len_ms as u128 >= crate::steady::ROOM_EVERY.as_millis());
        assert_eq!(std::fs::read(path).unwrap().last(), Some(&0x3b));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A GIF whose writing fails halfway is kept with what it had, and the note says that the
    /// writing broke. (All of it was thrown away, with "Try a smaller area".)
    #[test]
    fn a_gif_that_breaks_halfway_keeps_what_it_had() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let dir = folder("broken-gif");
        let path = dir.join("film.gif");
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        mf::FAIL_AFTER.store(12, Ordering::SeqCst);
        let made = gif_rec::record(0, 0, 320, 240, &path, &stop, &paused, &first);
        mf::FAIL_AFTER.store(0, Ordering::SeqCst);
        std::env::remove_var("SKYSHOT_REC_FAKE");
        assert!(made.is_err(), "it broke");
        assert_eq!(gif_end(made, &path, &first), (Outcome::Plays, Why::Broke));
        let clip = crate::trim::gif_clip(&path).expect("it plays");
        assert!((10..=12).contains(&clip.keys.len()), "{} frames", clip.keys.len());
        // (nothing of it: a smaller area is asked for)
        assert_eq!(gif_end(Err(0), &dir.join("none.gif"), &AtomicBool::new(false)), (Outcome::Nothing, Why::Setup));
        // (something of it that does not play now, as on a drive that failed for a moment: it
        // stays; one with nothing in it goes)
        std::fs::write(&path, b"GIF89a, and no more").unwrap();
        assert_eq!(gif_end(Err(0), &path, &first), (Outcome::Unsure, Why::Broke));
        std::fs::write(&path, b"").unwrap();
        assert_eq!(gif_end(Err(0), &path, &first), (Outcome::Nothing, Why::Broke));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A recording on a drive that is filling up stops while there is room to finish it: its
    /// film plays, and the note says why it ended. (Written until nothing more went on the
    /// drive, it had no index, and all of it was lost.) A GIF too.
    #[test]
    fn a_recording_stops_before_its_drive_is_full() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-full-{}.mp4", std::process::id()));
        let gif = path.with_extension("gif");
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        *FREE.lock().unwrap() = Some(10 << 20);
        let (made, gif_made) = std::thread::scope(|sc| {
            // (a stop all the same, should it not stop by itself)
            sc.spawn(|| {
                super::super::audio::wait_for(|| stop.load(Ordering::SeqCst), std::time::Duration::from_secs(10));
                stop.store(true, Ordering::SeqCst);
            });
            let made = mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen());
            let gif_made = gif_rec::record(0, 0, 320, 240, &gif, &stop, &paused, &first);
            stop.store(true, Ordering::SeqCst);
            (made, gif_made)
        });
        *FREE.lock().unwrap() = None;
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let clip = super::super::film::clip(&path);
        let gif_plays = crate::trim::gif_clip(&gif).is_some_and(|c| c.len_ms >= 500);
        let gif_end = gif_end(gif_made, &gif, &first);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&gif);
        assert_eq!((gif_end, gif_plays), ((Outcome::Plays, Why::DiskFull), true));
        let e = made.expect_err("it went on to the end of the drive");
        assert_eq!((e.why, e.framed), (Why::DiskFull, true));
        assert!(clip.expect("it plays").len_ms >= 500);
    }

    /// Speakers or a microphone that went during the recording, with none in their place, are
    /// said as that, not as the privacy settings (which the note said on an unplug).
    #[test]
    fn a_device_gone_during_the_recording_is_said_so() {
        use crate::ui::recpill::*;
        assert_eq!(mf::source_note(0, false, true, 50_000_000, 0.5), Some(SOUND_SYSTEM_LOST));
        assert_eq!(mf::source_note(1, false, true, 50_000_000, 0.5), Some(SOUND_MIC_LOST));
        assert!(SOUND_SYSTEM_LOST.1.contains("speakers changed") && !SOUND_SYSTEM_LOST.1.contains("rivacy"));
        assert!(!SOUND_MIC_LOST.1.contains("rivacy"));
        // (not had at all: as before)
        assert_eq!(mf::source_note(1, true, false, 50_000_000, 0.0), Some(SOUND_MIC_FAILED));
        assert_eq!(mf::source_note(0, true, true, 50_000_000, 0.0), Some(SOUND_SYSTEM_FAILED));
        // (a silent microphone, the computer's sound silent, all well)
        assert_eq!(mf::source_note(1, false, false, 50_000_000, 0.0), Some(SOUND_MIC_SILENT));
        assert_eq!(mf::source_note(0, false, false, 50_000_000, 0.0), None);
        assert_eq!(mf::source_note(1, false, false, 50_000_000, 0.3), None);
    }

    /// What a failure is said to be: a full disk by its codes or by the room left, wherever it
    /// came; before the first picture the area (as before); after it, what stopped working.
    #[test]
    fn a_failure_says_what_went_wrong() {
        assert_eq!(why_of(0x8007_0070_u32 as i32, false, true), Why::DiskFull);
        assert_eq!(why_of(0x8007_0027_u32 as i32, false, false), Why::DiskFull);
        assert_eq!(why_of(0x8000_4005_u32 as i32, true, true), Why::DiskFull);
        assert_eq!(why_of(0x887A_0005_u32 as i32, false, true), Why::Broke);
        assert_eq!(why_of(0x8000_4005_u32 as i32, false, false), Why::Setup);
        assert_eq!(why_of(0x8007_0005_u32 as i32, false, false), Why::Refused);
        assert_eq!(why_of(0x8007_0003_u32 as i32, false, false), Why::Refused);
        assert_eq!(why_of(0x8007_0005_u32 as i32, false, true), Why::Broke);
        assert_eq!(ended_note(Why::Fine, true), None);
        assert!(ended_note(Why::DiskFull, false).unwrap().1.contains("disk is full"));
        assert!(ended_note(Why::Broke, true).unwrap().1.contains("is saved"));
        assert!(!ended_note(Why::DiskFull, true).unwrap().1.contains("smaller area"));
        for w in [Why::Fine, Why::Setup, Why::DiskFull, Why::Broke, Why::ScreenGone, Why::Refused] {
            assert_eq!(Why::from_code(w as isize), w);
        }
    }

    /// Where Skyshot may write no file (a folder of that name cannot hold one: a stand-in for a
    /// read-only folder, or one Windows guards), no smaller area is asked for: a film and a GIF
    /// both say that it is the folder.
    #[test]
    fn a_folder_that_takes_no_file_is_said_to_be_it() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let dir = folder("no-file");
        let (stop, off, first) = (AtomicBool::new(true), Pauses::default(), AtomicBool::new(false));
        // (the folder itself as the film's name: "access denied"; and one in no folder at all)
        for film in [dir.clone(), dir.join("none").join("a")] {
            let gif = gif_rec::record(0, 0, 320, 240, &film, &stop, &off, &first).expect_err("a GIF");
            assert_eq!(why_of(gif, false, false), Why::Refused, "{gif:#x}");
            let silent = mf::Sources { quality: crate::filmsize::HIGH, system: false, mic: false, mic_id: String::new(), mic_name: String::new() };
            let mp4 = mf::record(0, 0, 320, 240, &film, &stop, &off, &first, silent).expect_err("a film");
            assert_eq!((mp4.why, mp4.framed), (Why::Refused, false));
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
        assert!(ended_note(Why::Refused, false).unwrap().1.contains("recordings folder"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The end of a session while recording: asked, the recording stops and the end is held up
    /// once; meanwhile a recording that is done is saved quietly; when it ends the file is
    /// waited for and the end let go. Called off, it is let go and all is as before.
    #[test]
    fn the_end_of_a_session_saves_the_recording_first() {
        let mut s = SessionEnd::default();
        assert!(!s.query(false) && !s.quiet(), "nothing recording: nothing to do");
        assert_eq!(s.end(true, false), (false, false));
        // (recording: stopped and held up, once however often Windows asks)
        assert!(s.query(true));
        assert!(!s.query(true));
        assert!(s.quiet());
        assert_eq!(s.end(true, true), (true, true), "the file waited for, then let go");
        assert!(!s.quiet());
        // (done before the end came: nothing to wait for, let go all the same)
        assert!(s.query(true));
        assert_eq!(s.end(true, false), (false, true));
        // (called off: let go, and a recording done later is saved as any other)
        assert!(s.query(true));
        assert_eq!(s.end(false, true), (false, true));
        assert_eq!(s, SessionEnd::default());
        assert!(SESSION_REASON.encode_utf16().count() < 64);
    }

    /// UI sounds on, constant computer sound and a pause. Neither the chime nor the
    /// recorder's look-back buffer should cost the film the beginning or half a word.
    #[test]
    #[ignore] // Sets process-wide test switches. Run by itself with --ignored tone_across_pause.
    fn tone_across_pause() {
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "tone");
        crate::config::update(|c| {
            c.sounds = true;
            c.rec_sound = true;
            c.rec_mic = false;
        });
        let path = std::env::temp_dir().join(format!("skyshot-pause-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let ms = |n| std::thread::sleep(std::time::Duration::from_millis(n));
                ms(1300);
                paused.change(true, super::super::audio::now_100ns);
                ms(500);
                paused.change(false, super::super::audio::now_100ns);
                ms(1100);
                stop.store(true, Ordering::SeqCst);
            });
            mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen()).expect("recorded");
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let (samples, rate) = super::super::film::sound_samples(&path).expect("read back");
        let _ = std::fs::remove_file(&path);
        let ms = rate as usize / 1000;
        assert!(samples.len() > 1600 * ms);
        let quiet: Vec<_> = samples[..samples.len() - 80 * ms].chunks_exact(10 * ms).enumerate()
            .filter(|(_, part)| part.iter().all(|v| v.abs() < 0.1)).map(|(i, _)| i * 10).collect();
        // Allow the AAC decoder one block at the head.
        assert!(quiet.iter().all(|&t| t < 30), "silent 10 ms windows at {quiet:?} ms");
    }


    /// A recording of a steady made-up tone that comes in packets of uneven length whose moments
    /// jitter as a real device's do (`SKYSHOT_REC_FAKE=tone`): the film's sound is the tone
    /// without a click, no sample doubled and none missing (placed each by its own moment, the
    /// packets overlapped and left gaps, heard as crackling, 17 Dec 2026). Run by hand,
    /// `cargo test --release -- --ignored a_steady_tone`.
    #[test]
    #[ignore]
    fn a_steady_tone_comes_out_without_a_click() {
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "tone");
        let path = std::env::temp_dir().join(format!("skyshot-tone-{}.mp4", std::process::id()));
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Pauses::default(), AtomicBool::new(false));
        let s2 = stop.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(3000));
            s2.store(true, Ordering::SeqCst);
        });
        mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen()).expect("recorded");
        t.join().unwrap();
        let (s, rate) = super::super::film::sound_samples(&path).expect("read back");
        let _ = std::fs::remove_file(&path);
        // (the part where the tone plays throughout: from 0.5 s to 0.3 s before the end)
        let (a, b) = (rate as usize / 2, s.len().saturating_sub(rate as usize * 3 / 10));
        assert!(b > a + rate as usize, "{} samples", s.len());
        let part = &s[a..b];
        let peak = part.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        // (a 440 Hz tone of 0.4 moves at most 0.023 from one sample to the next)
        let (i, jump) = part.windows(2).map(|w| (w[1] - w[0]).abs()).enumerate().fold((0, 0.0f32), |m, (i, d)| if d > m.1 { (i, d) } else { m });
        eprintln!("peak {peak:.3}, the largest step {jump:.4} at {:.3} s", (a + i) as f32 / rate as f32);
        assert!((0.3..0.5).contains(&peak), "the tone is {peak}");
        assert!(jump < 0.06, "a click of {jump} at {:.3} s", (a + i) as f32 / rate as f32);
    }

    /// Run alone: the recording switches are process-wide. Check even the last
    /// signal, which a track shifted by four seconds would lose altogether.
    #[test]
    #[ignore]
    fn future_stamps_in_a_minute_of_irregular_beeps() {
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "future");
        super::super::audio::FUTURE.store(true, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("skyshot-clock-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let limit = Instant::now() + std::time::Duration::from_secs(10);
                while !first.load(Ordering::SeqCst) {
                    if Instant::now() >= limit {
                        stop.store(true, Ordering::SeqCst);
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                std::thread::sleep(std::time::Duration::from_secs(60));
                stop.store(true, Ordering::SeqCst);
            });
            mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen()).expect("recorded");
        });
        super::super::audio::FUTURE.store(false, Ordering::Relaxed);
        std::env::remove_var("SKYSHOT_REC_FAKE");
        let (flashes, beeps) = super::super::film::flashes_and_beeps(&path).expect("read back");
        let _ = std::fs::remove_file(&path);
        eprintln!("flashes {flashes:?}\nbeeps {beeps:?}");
        assert_eq!(flashes.len(), 75);
        assert_eq!(beeps.len(), flashes.len());
        for (v, a) in flashes.iter().zip(beeps) {
            assert!((a - v).abs() <= 40, "picture {v} ms, sound {a} ms");
        }
    }

    /// A recording with sound, of a made-up screen and sound that flash together once a second
    /// (`SKYSHOT_REC_FAKE`), paused for 0.8 s in the middle: in the film each flash of the
    /// picture has its beep within a frame, before and after the pause. (A real recording of
    /// about five seconds: run by hand, `cargo test --release -- --ignored sound_stays`.)
    #[test]
    #[ignore]
    fn sound_stays_with_the_picture() {
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-sound-{}.mp4", std::process::id()));
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(Pauses::default()), AtomicBool::new(false));
        let (s2, p2) = (stop.clone(), paused.clone());
        let t = std::thread::spawn(move || {
            let ms = |n| std::thread::sleep(std::time::Duration::from_millis(n));
            ms(1600);
            p2.change(true, super::super::audio::now_100ns);
            ms(800);
            p2.change(false, super::super::audio::now_100ns);
            ms(2600);
            s2.store(true, Ordering::SeqCst);
        });
        mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen()).expect("recorded");
        t.join().unwrap();
        let (flashes, beeps) = super::super::film::flashes_and_beeps(&path).expect("read back");
        eprintln!("flashes {flashes:?}\nbeeps   {beeps:?}");
        // (about four seconds of film with a flash at each 0.3 s of the clock, one cut out by
        // the pause)
        assert!(flashes.len() >= 3, "{flashes:?}");
        assert_eq!(flashes.len(), beeps.len(), "flashes {flashes:?} beeps {beeps:?}");
        for (f, b) in flashes.iter().zip(&beeps) {
            assert!((f - b).abs() <= 40, "a flash at {f} ms, its beep at {b} ms");
        }
        // Trimmed (from just before the second flash to the end), the sound goes along and
        // stays with the picture.
        let cut = path.with_extension("cut.mp4");
        assert!(super::super::film::cut(&path, &cut, (flashes[1] - 200) as u64, 60_000), "trimmed");
        let (f2, b2) = super::super::film::flashes_and_beeps(&cut).expect("read back");
        let _ = std::fs::remove_file(&cut);
        let _ = std::fs::remove_file(&path);
        eprintln!("trimmed: flashes {f2:?}\n         beeps   {b2:?}");
        // (a trimmed film begins at a key frame, one a second: at or after the cut's start)
        assert!(!f2.is_empty() && f2.len() < flashes.len(), "{f2:?}");
        assert_eq!(f2.len(), b2.len(), "flashes {f2:?} beeps {b2:?}");
        for (f, b) in f2.iter().zip(&b2) {
            assert!((f - b).abs() <= 40, "trimmed: a flash at {f} ms, its beep at {b} ms");
        }
    }

    /// The writer lays pictures and sound side by side in the file, and keeps in memory what
    /// waits for the other: a trim gives it both as they lie in the film, never a second apart,
    /// and all of them. (It got every picture first, then the sound: gigabytes for a long film.)
    #[test]
    fn a_trim_gives_pictures_and_sound_side_by_side() {
        use super::super::film::{clip, cut, GIVEN};
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let dir = folder("beside");
        let film = dir.join("a.mp4");
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        let made = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(4500));
                stop.store(true, Ordering::SeqCst);
            });
            mf::record(0, 0, 320, 240, &film, &stop, &paused, &first, mf::Sources::chosen())
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        made.expect("recorded");
        let whole = clip(&film).expect("its length");
        let start = whole.keys.iter().copied().find(|k| *k >= 1_000).expect("a place to cut at");
        // (as Trim saves: under a hidden name until it is whole)
        let out = crate::trim::save(&film, |to| cut(&film, to, start, whole.len_ms)).expect("trimmed");
        assert_eq!((names(&dir), hidden(&out)), (vec!["a (trimmed).mp4".to_string(), "a.mp4".to_string()], false));
        // (its moments are in units of 100 nanoseconds)
        let given: Vec<(bool, i64)> = GIVEN.take().into_iter().map(|(sound, t)| (sound, t / 10_000)).collect();
        let mut at = [0i64; 2];
        for (sound, t) in &given {
            at[*sound as usize] = *t;
            assert!((at[0] - at[1]).abs() < 1_000, "pictures up to {} ms, sound up to {} ms", at[0], at[1]);
        }
        let len = (whole.len_ms - start) as i64;
        assert!(len > 1_500 && at.iter().all(|t| (len - 200..len).contains(t)), "{at:?} of {len} ms");
        assert_eq!(clip(&out).map(|c| (c.len_ms as i64 - len).abs() < 100), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A film whose sound cannot be read is not trimmed: the copy would be silent, and nobody
    /// told. One without sound is, as ever.
    #[test]
    fn a_trim_never_loses_the_sound_quietly() {
        use super::super::film::{cut, sound_samples, NO_SOUND};
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        let dir = folder("silent");
        let film = |name: &str, fake: &str| {
            std::env::set_var("SKYSHOT_REC_FAKE", fake);
            let film = dir.join(name);
            let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
            let made = std::thread::scope(|s| {
                s.spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    stop.store(true, Ordering::SeqCst);
                });
                mf::record(0, 0, 320, 240, &film, &stop, &paused, &first, mf::Sources::chosen())
            });
            std::env::remove_var("SKYSHOT_REC_FAKE");
            made.expect("recorded");
            film
        };
        let (silent, film) = (film("a.mp4", "pictures"), film("b.mp4", "1"));
        assert!(sound_samples(&silent).is_none());
        let to = dir.join("out.mp4");
        assert!(cut(&silent, &to, 0, 1_000));
        std::fs::remove_file(&to).unwrap();
        NO_SOUND.set(true);
        let made = cut(&film, &to, 0, 1_000);
        NO_SOUND.set(false);
        assert!(!made && !to.exists(), "a silent copy");
        assert!(cut(&film, &to, 0, 1_000) && sound_samples(&to).is_some_and(|s| !s.0.is_empty()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A recording of a made-up PC that behaves as a real one does (`SKYSHOT_REC_FAKE=pc`): its
    /// screen takes 60 ms to read, and its sound is handed over 100 ms before the speakers play
    /// it, which is when the picture flashes. In the film each beep is at the moment it was heard,
    /// and each flash where the picture that saw it was read: both on the one clock, whatever else
    /// the computer does meanwhile. (Each stamped as it came, the beep was 160 ms and more before
    /// its flash: the sound ahead of the lips, 18 Dec 2026. And after a picture missed on a busy
    /// computer the flash was a place too early, 22 Dec 2026: `mf::Pictures`.) The note it leaves says how long reading took and what the speakers
    /// said.
    #[test]
    fn the_sound_stays_with_the_lips_on_a_slow_screen_and_late_speakers() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "pc");
        let path = std::env::temp_dir().join(format!("skyshot-lips-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), Pauses::default(), AtomicBool::new(false));
        // (the moments, on the film, of the first white picture read of each flash)
        let whites = || -> Vec<i64> {
            let read = &mf::READ.lock().unwrap().1;
            (0..read.len()).filter(|&i| read[i].1 && (i == 0 || !read[i - 1].1)).map(|i| read[i].0 / 10_000).collect()
        };
        mf::READ.lock().unwrap().1.clear();
        // Until three flashes were read, not for a time: a busy computer misses some.
        let made = std::thread::scope(|scope| {
            scope.spawn(|| {
                use std::time::Duration;
                super::super::audio::wait_for(|| stop.load(Ordering::SeqCst) || whites().len() >= 3, Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(500));
                stop.store(true, Ordering::SeqCst);
            });
            let result = mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen());
            stop.store(true, Ordering::SeqCst);
            result
        });
        std::env::remove_var("SKYSHOT_REC_FAKE");
        made.expect("recorded");
        let (flashes, beeps) = super::super::film::flashes_and_beeps(&path).expect("read back");
        let len = super::super::film::clip(&path).map(|c| c.len_ms as i64).expect("its length");
        let _ = std::fs::remove_file(&path);
        eprintln!("flashes {flashes:?}\nbeeps   {beeps:?}");
        assert!(beeps.len() >= 3, "flashes {flashes:?} beeps {beeps:?}");
        // (a beep that begins in the film's last tenth of a second has its flash in a picture
        // that was never read: the sound goes on a frame past the last picture's start, which
        // was read before the flash. Which recordings end so depends on how long starting took)
        let complete = beeps.iter().filter(|b| **b < len - 100);
        assert!(complete.clone().count() >= 3, "expected three complete cues in {len} ms");
        let whites = whites();
        let began = mf::READ.lock().unwrap().0;
        for b in complete {
            // (it was heard 0.3 s past each second of the made-up clock)
            let beat = (b + began / 10_000 - 300).rem_euclid(1000);
            assert!(beat <= 15 || beat >= 985, "a beep at {b} ms, the film begun {} ms in", began / 10_000);
        }
        assert!(whites.len() >= 3, "too few flashes were read: {whites:?}");
        // (the film has a place every 33 ms, so a picture
        // lies up to half of one beside its moment, and a millisecond for the rounding)
        assert_eq!(flashes.len(), whites.len(), "flashes {flashes:?} read {whites:?}");
        for (f, w) in flashes.iter().zip(&whites) {
            assert!((f - w).abs() <= 18, "a flash read at {w} ms lies at {f} ms");
        }
        let note = std::env::temp_dir().join(format!("skyshot-sound-report-test-{}.txt", std::process::id()));
        let note = std::fs::read_to_string(&note).inspect(|_| drop(std::fs::remove_file(&note))).unwrap_or_default();
        let took = note.split("reading one took ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f32>().ok());
        assert!(took.is_some_and(|t| t >= 60.0) && note.contains("placed 100.0 ms after its moment"), "{note}");
    }

    /// Not a test: pictures of a recording's stop for a look at the way back to the menu
    /// (`cargo test --release -- --ignored pictures_of_the_stop`), over a made-up screen
    /// (`SKYSHOT_SELFTEST_SCREEN`), into `SKYSHOT_STRIP_DIR`: the control saving, then leaving
    /// (`stop-ms.png`). `SKYSHOT_STRIP_AREA` is the area (l t r b), `SKYSHOT_STRIP_SCALE` the
    /// scale.
    #[test]
    #[ignore]
    fn pictures_of_the_stop() {
        let (Ok(f), Ok(dir)) = (std::env::var("SKYSHOT_SELFTEST_SCREEN"), std::env::var("SKYSHOT_STRIP_DIR")) else { return };
        let screen = output::decode_png(&std::fs::read(f).unwrap()).unwrap();
        let s: f32 = std::env::var("SKYSHOT_STRIP_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
        let a: Vec<i32> = std::env::var("SKYSHOT_STRIP_AREA").unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
        let (l, t, r, b) = (a[0], a[1], a[2], a[3]);
        let (ww, wh) = (((recpill::PW + 2.0 * PM) * s).round() as i32, ((PH + 2.0 * PM) * s).round() as i32);
        let (px, py, _) = crate::ui::hand::place((l, t, r, b), (0, 0, screen.w as i32, screen.h as i32), ww, wh, true);
        // (a premultiplied picture laid over the screen at x, y)
        let lay = |img: &mut output::Image, buf: &[u8], x: i32, y: i32, w: i32, h: i32, alpha: u8| {
            for j in 0..h {
                for i in 0..w {
                    let (k, d) = (((j * w + i) * 4) as usize, (((y + j) * img.w as i32 + x + i) * 4) as usize);
                    let al = buf[k + 3] as u32 * alpha as u32 / 255;
                    for c in 0..3 {
                        img.px[d + c] = ((buf[k + c] as u32 * alpha as u32 / 255) + img.px[d + c] as u32 * (255 - al) / 255).min(255) as u8;
                    }
                }
            }
        };
        let g = (4.0 * s).ceil() as i32;
        let (w, h) = ((r - l) & !1, (b - t) & !1);
        let (fw, fh) = (w + 2 * g, h + 2 * g);
        let mut frame = vec![0u8; (fw * fh * 4) as usize];
        recpill::render_frame(&mut frame, fw, fh, g, w, h, s);
        for ms in [-1, 0, 40, 80, 120, 160] {
            let mut img = output::Image { w: screen.w, h: screen.h, px: screen.px.clone() };
            let mut pill = vec![0u8; (ww * wh * 4) as usize];
            if ms < 0 {
                // (Stop pressed: saving, the frame still there)
                lay(&mut img, &frame, l - g, t - g, fw, fh, 255);
                recpill::render(&mut pill, ww, wh, s, 0, false, false, true, None);
                lay(&mut img, &pill, px, py, ww, wh, 255);
            } else if ms < 160 {
                let alpha = count::pill_leave(&mut pill, ww, wh, s, ms as f32 / 1000.0 / LEAVE, false);
                lay(&mut img, &pill, px, py, ww, wh, alpha);
            }
            std::fs::write(format!("{dir}/stop{ms}.png"), output::encode_png(&img).unwrap()).unwrap();
        }
    }

    /// Where the system leaves the stop control out of captures it stands where it always did
    /// (under the area, above it, or inside at its bottom) and may flow out of the countdown.
    /// Where it does not, it lies in the area only where there is no room beside it, and then
    /// it says it is in the recording (issue #12: it shows all the same); and it does not flow
    /// out of the countdown across the area.
    #[test]
    fn a_stop_control_in_captures_is_in_a_frame_only_with_no_room_beside() {
        let m = (0, 0, 1920, 1080);
        let (ww, wh) = (300, 60);
        // room below
        let p = plan((400, 300, 1000, 700), m, ww, wh, true, true);
        assert_eq!(p, Plan { pos: (550, 700), in_film: false, intro: true });
        assert_eq!(plan((400, 300, 1000, 700), m, ww, wh, false, true), Plan { pos: (550, 700), in_film: false, intro: false });
        // room above only
        assert_eq!(plan((400, 300, 1000, 1060), m, ww, wh, true, false).pos, (550, 240));
        // no room above or below: inside where left out; beside the area where not
        let tall = (400, 20, 1000, 1060);
        assert_eq!(plan(tall, m, ww, wh, true, false), Plan { pos: (550, 1000), in_film: false, intro: false });
        let p = plan(tall, m, ww, wh, false, true);
        assert!(!p.in_film && !p.intro && p.pos.0 >= 1000, "{p:?}");
        // the whole screen, left out: inside at its bottom, as always
        assert!(!plan((0, 0, 1920, 1080), m, ww, wh, true, true).in_film);
        // the whole screen, in captures: inside at its bottom too, and in the recording
        let p = plan((0, 0, 1920, 1080), m, ww, wh, false, true);
        assert!(p.in_film && !p.intro && p.pos == (810, 1020), "{p:?}");
        let inside = |p: Plan, a: (i32, i32, i32, i32)| p.pos.0 < a.2 && p.pos.0 + ww > a.0 && p.pos.1 < a.3 && p.pos.1 + wh > a.1;
        // in a frame of an area where the control is in captures only when it says so, and
        // always on the screen
        for a in [(400, 300, 1000, 700), tall, (0, 0, 1920, 1080), (1700, 10, 1910, 1070), (5, 5, 300, 1075), (2, 2, 1918, 1078)] {
            let p = plan(a, m, ww, wh, false, true);
            assert_eq!(inside(p, a), p.in_film, "{a:?}: {p:?}");
            assert!(p.pos.0 >= m.0 && p.pos.0 + ww <= m.2 && p.pos.1 >= m.1 && p.pos.1 + wh <= m.3, "{a:?}: {p:?}");
        }
    }

    /// Pause held down is firmer than pointed at until it is let go, then eases back to its
    /// hover in 90 ms; the glyph crosses over in 90 ms; with less motion all at once.
    #[test]
    fn the_control_eases_its_glyph_and_holds_a_press() {
        use crate::ui::anim::{test_clock, test_reduced, Press};
        test_clock(Some(10_000_000));
        let mut press: Press<Button> = Press::new();
        press.down(Some(Button::Pause));
        let held = look_of(1.0, [1.0, 0.0, 0.0, 0.0], &press);
        assert!(held.lit[0] > 1.0 && held.lit[1] == 0.0, "{held:?}");
        press.release();
        test_clock(Some(10_000_000 + 100_000));
        assert_eq!(look_of(1.0, [1.0, 0.0, 0.0, 0.0], &press).lit, [1.0, 0.0], "back to its hover");
        let mut swap = 0.0;
        assert!(crate::ui::anim::approach(&mut swap, 1.0, 0.045, recpill::GLYPH_S));
        assert!((swap - 0.5).abs() < 0.01);
        test_reduced(Some(true));
        let mut swap = 0.0;
        assert!(!crate::ui::anim::approach(&mut swap, 1.0, 0.001, recpill::GLYPH_S));
        assert_eq!(swap, 1.0);
        test_reduced(None);
        test_clock(None);
    }

    /// Issue #12: where Windows will not leave the control out of captures (`count::REFUSE`),
    /// recording the whole screen still shows the control, with its timer and Stop: on the
    /// screen, in the recording, and the note that says so fits above it.
    #[test]
    fn the_whole_screen_recorded_in_captures_still_shows_the_control() {
        use super::super::count::{Pane, REFUSE};
        let pane = Pane::new(true);
        REFUSE.with(|r| r.set(true));
        let m = (0, 0, 1920, 1080);
        let p = pill_plan(pane.hwnd, m, m, 300, 60, true);
        REFUSE.with(|r| r.set(false));
        assert!(p.in_film && p.pos.1 + 60 <= m.3, "{p:?}");
        let (nw, nh) = recpill::note_size(recpill::IN_FILM, 1.0);
        assert!(nw > 0 && nw <= m.2 && nh > 0 && nh < p.pos.1, "{nw}x{nh}");
    }
}
