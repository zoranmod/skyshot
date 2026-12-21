//! Screen recording: the selected area to an H.264 MP4 (Media Foundation), with a frame around
//! the area and a small stop control while it runs. Both are hidden from the recording itself
//! where the system can leave windows out of captures (`count::left_out`); where it cannot,
//! the frame lies outside the area and the control is put beside the area where there is room.
//! With no room it stands over the area all the same and is in the recording (issue #12: the
//! timer and Stop always show); the first time, a note above it says so.

use crate::glass::Layer;
use super::overlay::Again;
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
const FPS: u32 = 30;

struct Rec {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// What the recording thread came to (saved, and why it ended), once it is done: for the end
    /// of a session, which cannot wait for `WM_REC_DONE` (`session_end`).
    done: Arc<std::sync::Mutex<Option<(bool, Why)>>>,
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
    /// Tells the recording thread to hold on.
    paused: Arc<AtomicBool>,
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

thread_local! {
    static REC: RefCell<Option<Rec>> = const { RefCell::new(None) };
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
    let sound = mf::wants_sound();
    if READY.with(|c| c.borrow().as_ref().is_some_and(|r| (r.w, r.h, r.sound) == (w, h, sound))) {
        return;
    }
    unprepare();
    // (into a hidden file of its own in the recordings folder: no "Recording 5.mp4" shows
    // there until something is recorded, and the film is renamed on the same disk at the end)
    let Ok(dir) = output::videos_place() else { return };
    let ready = mf::prepare(&dir, w, h);
    READY.with(|c| *c.borrow_mut() = ready);
}

/// Takes away, on a thread of its own, the hidden files of films made ready that a Skyshot
/// which ended suddenly left in the recordings folder (`mf::prepare`; older than a minute: one
/// that another Skyshot is using now is not, and could not be removed while open anyway).
pub fn sweep_parts_later() {
    std::thread::spawn(|| {
        if let Ok(dir) = output::videos_place() {
            mf::sweep_parts(&dir, std::time::Duration::from_secs(60));
        }
    });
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
    let ready = ready.filter(|r| !gif && (r.w, r.h, r.sound) == (w, h, mf::wants_sound()));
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
        // (where it goes depends on whether it is in captures: asked first, and looked at)
        let shy = pill_plan(pill, (l, t, r, b), (m.left, m.top, m.right, m.bottom), ww, wh, from.is_some());
        let (px, py) = shy.pos;
        let from = from.filter(|_| shy.intro);
        // (with no way in from the countdown the frame stands at once, as after none)
        if from.is_none() && !frame.is_null() {
            ShowWindow(frame, SW_SHOWNOACTIVATE);
        }
        let Some(layer) = Layer::new(ww, wh) else {
            // (nothing will be recorded: the frame and the control go too)
            for w in [frame, pill] {
                if !w.is_null() {
                    DestroyWindow(w);
                }
            }
            return;
        };
        // (the countdown's windows, if any were in captures, are gone from the screen before the
        // first frame is taken: the screen is drawn once more without them)
        if from.is_some() && !super::count::all_left_out() {
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
        }

        let path = output::reserve(&output::videos_dir(), "Recording", if gif { "gif" } else { "mp4" });
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let first = Arc::new(AtomicBool::new(false));
        let (stop2, paused2, first2, path2, tray) = (stop.clone(), paused.clone(), first.clone(), path.clone(), crate::tray_hwnd() as isize);
        let done = Arc::new(std::sync::Mutex::new(None));
        let done2 = done.clone();
        // (the sound chosen now, chips included: the film's thread does not see the settings)
        let sources = mf::Sources::chosen();
        let thread = std::thread::spawn(move || {
            let (ok, why) = if gif {
                match gif_rec::record(l, t, w, h, &path2, &stop2, &paused2, &first2) {
                    Some(()) => (true, Why::Fine),
                    None => (false, if low_space(&path2) { Why::DiskFull } else { Why::Setup }),
                }
            } else {
                let made = match ready {
                    Some(r) => r.record(l, t, &path2, stop2.clone(), paused2.clone(), first2.clone(), sources),
                    None => mf::record(l, t, w, h, &path2, &stop2, &paused2, &first2, sources),
                };
                match made {
                    Ok(()) => (true, Why::Fine),
                    // (what was recorded until it broke stays when it can be played)
                    Err(e) => (e.kept && super::film::clip(&mf::landed_at(&path2)).is_some(), e.why),
                }
            };
            // (over, with or without a frame: whatever waits for the first need not)
            first2.store(true, Ordering::SeqCst);
            *done2.lock().unwrap_or_else(|e| e.into_inner()) = Some((ok, why));
            PostMessageW(tray as HWND, WM_REC_DONE, ok as usize, why as isize);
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

/// Asks the recording to finish; `finished` follows once the file is written.
pub fn stop() {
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
fn saved(path: &std::path::Path) {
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
            super::thumb::show_film("Recording saved", img, path)
        }
        None => super::toast::show_trim("Recording saved", path),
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
        let (ok, _) = result().unwrap_or((false, Why::Fine));
        finish(ok, Why::Fine, true);
    }
}

/// For the tests: what shows when this recording was just saved.
pub fn selftest_saved(path: &std::path::Path) {
    saved(path)
}

/// For the tests: records the top left 480 x 320 of the screen for `ms` milliseconds into
/// `path` (a GIF when it ends in .gif), with no window and no note.
pub fn selftest_record(path: &std::path::Path, ms: u64) {
    let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false), AtomicBool::new(false));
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
pub fn finished(ok: bool, why: isize) {
    finish(ok, Why::from_code(why), false)
}

/// The same when the program is leaving: the file stays in the recordings folder under its
/// own name, and no dialog or note holds the program up.
pub fn finished_quietly(ok: bool) {
    finish(ok, Why::Fine, true)
}

fn finish(ok: bool, why: Why, quiet: bool) {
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
        if ok {
            crate::config::count(crate::config::Counted::Recording);
            crate::sound::play(crate::sound::Sound::RecordStop);
        } else {
            let _ = std::fs::remove_file(&rec.path);
        }
        return;
    }
    if let (true, Some(at)) = (ok, &landed) {
        let name = at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::notify("Recording saved under another name", &format!("Another program held its name. It is {name}."));
    }
    wrap_up(ok, why, std::mem::take(&mut rec.path), rec.again.take());
}

/// Why the last recording's sound is not what was asked for, said once it is saved (set by the
/// recording thread, taken on the main one): the title and the line of a note.
static SOUND_NOTE: std::sync::Mutex<Option<(&'static str, &'static str)>> = std::sync::Mutex::new(None);

// (the notes it can hold: ui/recpill.rs `SOUND_*`, the same on the Mac but for where to look)

fn sound_note(n: (&'static str, &'static str)) {
    *SOUND_NOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(n);
}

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
}

impl Why {
    fn from_code(n: isize) -> Why {
        [Why::Fine, Why::Setup, Why::DiskFull, Why::Broke].into_iter().find(|w| *w as isize == n).unwrap_or(Why::Setup)
    }
}

/// Why from what failed: its error code, whether the recording's drive is (nearly) full, and
/// whether a picture was written before. A full disk shows itself as many errors (the sink
/// writer passes on whatever the file system said), so the free space is looked at too.
pub fn why_of(code: i32, low_space: bool, framed: bool) -> Why {
    // (ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL as HRESULTs, and STG_E_MEDIUMFULL)
    const FULL: [u32; 3] = [0x8007_0070, 0x8007_0027, 0x8003_0070];
    if low_space || FULL.contains(&(code as u32)) {
        Why::DiskFull
    } else if framed {
        Why::Broke
    } else {
        Why::Setup
    }
}

/// Whether the drive a recording is written to has (nearly) no room left: under 32 MB.
fn low_space(path: &std::path::Path) -> bool {
    let dir = path.parent().unwrap_or(path);
    let mut free = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide(&dir.to_string_lossy()).as_ptr(), &mut free, null_mut(), null_mut()) } != 0;
    ok && free < 32 << 20
}

/// What the note says of a recording that ended for `why`, saved (`kept`, up to where it broke)
/// or not: (title, line). None when nothing went wrong.
pub fn ended_note(why: Why, kept: bool) -> Option<(&'static str, &'static str)> {
    Some(match (why, kept) {
        (Why::Fine, _) => return None,
        (Why::DiskFull, true) => ("Recording stopped early", "The disk is full. What was recorded until then is saved."),
        (Why::DiskFull, false) => ("The recording could not be saved", "The disk is full. Free some space, then record again."),
        (Why::Broke, true) => ("Recording stopped early", "The drive, the graphics driver or the video encoder stopped working. What was recorded until then is saved."),
        (Why::Broke, false) => ("The recording could not be saved", "The drive, the graphics driver or the video encoder stopped working. Try again; if it stays, restart Skyshot."),
        (Why::Setup, _) => ("Skyshot", "The recording could not be saved. Try a smaller area."),
    })
}

/// What follows once a recording's file is written: it is saved (its sound, its card), or
/// said why not. One begun by a countdown (`again`) then has the overlay back over its area,
/// once the control has left: on a fresh picture of the screen, with nothing of Skyshot in it.
pub(super) fn wrap_up(ok: bool, why: Why, path: PathBuf, again: Option<Again>) {
    if ok {
        match output::ask_where_recording(path) {
            Some(path) => {
                crate::config::count(crate::config::Counted::Recording);
                crate::sound::play(crate::sound::Sound::RecordStop);
                saved(&path);
                // (why it ended early, when it did: that matters more than its sound; else why
                // it has less sound than was asked for, when it has)
                let sound = SOUND_NOTE.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some((title, line)) = ended_note(why, true).or(sound) {
                    crate::notify(title, line);
                }
            }
            None => crate::notify("Recording discarded", ""),
        }
    } else {
        let _ = std::fs::remove_file(&path);
        crate::sound::play(crate::sound::Sound::Error);
        let (title, line) = ended_note(why, false).unwrap_or(("Skyshot", "The recording could not be saved."));
        crate::notify(title, line);
    }
    if let Some(a) = again {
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
fn leave_frame() -> bool {
    let done = LEAVING.with(|l| {
        let mut g = l.borrow_mut();
        let Some(lv) = g.as_mut() else { return true };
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
            leave_frame();
            return 0;
        }
        WM_LBUTTONDOWN => {
            // (held down: that button is firmer until it is let go, wherever the pointer goes
            // meanwhile)
            REC.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(r) = g.as_mut() {
                        let b = button_at_xy((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32, r.scale);
                        r.press.down(b.filter(|_| !r.stopping));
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
                    if let Some(r) = g.as_mut() {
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
            let done = REC.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(|r| r.intro_frame())).unwrap_or(true));
            if done {
                KillTimer(hwnd, T_INTRO);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            // Which of the two round buttons was clicked, in design units from the control's
            // left edge.
            // (let go over the button that was pressed: it is done; over another, or beside
            // them, nothing. One whose press was not seen counts as before)
            let over = REC.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else { return None };
                let r = g.as_mut()?;
                let at = button_at_xy((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32, r.scale);
                let held = r.press.held();
                r.press.release();
                r.render();
                at.filter(|b| held.is_none_or(|h| h == *b))
            });
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            match over {
                Some(Button::Stop) => stop(),
                Some(Button::Pause) => toggle_pause(),
                // (a sound muted for this recording, or back)
                Some(Button::Sound(i)) => {
                    crate::ui::recpill::SOUNDS.toggle_mute(i as usize);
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
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                if r.stopping {
                    return;
                }
                match r.paused_since.take() {
                    Some(since) => {
                        r.paused_total += since.elapsed();
                        r.paused.store(false, Ordering::SeqCst);
                    }
                    None => {
                        r.paused_since = Some(Instant::now());
                        r.paused.store(true, Ordering::SeqCst);
                    }
                }
                // (the state and the clock change at once; only the glyph crosses over)
                r.swap = if crate::ui::anim::reduced() { 1.0 } else { 1.0 - r.swap };
                r.render();
            }
        }
    });
}

impl Rec {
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

    pub fn record(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &AtomicBool, first: &AtomicBool) -> Option<()> {
        if w > 65535 || h > 65535 {
            return None;
        }
        let file = std::io::BufWriter::new(std::fs::File::create(path).ok()?);
        let mut gif = crate::gifenc::Recorder::new(file, w as u16, h as u16)?;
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

            let res = (|| -> Option<()> {
                if dib.is_null() || bits.is_null() {
                    return None;
                }
                let step = Duration::from_millis(80);
                let mut fake = crate::test_env("SKYSHOT_REC_FAKE").map(|v| Fake::new(w as usize, h as usize, v == "motion"));
                let t0 = Instant::now();
                // (the time spent paused, left out of the GIF's)
                let mut held = Duration::ZERO;
                // (when the last picture was taken: the GIF ends one step after it)
                let mut last_at = None;
                let end = |gif: crate::gifenc::Recorder<_>, last_at: Option<Duration>| -> Option<()> {
                    let file: std::io::BufWriter<std::fs::File> = gif.finish(last_at.map_or(Duration::ZERO, |a| a + step))?;
                    // (the end of the file written and on the disk, or it does not count)
                    file.into_inner().ok()?.sync_all().ok()
                };
                loop {
                    // Paused: no frames, and the wait does not count towards the next one.
                    if paused.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                        let from = Instant::now();
                        std::thread::sleep(Duration::from_millis(30));
                        held += from.elapsed();
                        continue;
                    }
                    let last = stop.load(Ordering::SeqCst);
                    if last && paused.load(Ordering::SeqCst) {
                        // Stopped while paused: what is on the screen now was not meant to be
                        // recorded. The file ends with the frames it has.
                        return end(gif, last_at);
                    }
                    let tick = Instant::now();
                    // (the frames before this one are still being made: the machine is behind,
                    // and this moment is left out rather than waited for; the frame before
                    // shows until the next, so the GIF keeps its time. The last is waited for)
                    let Some(mut pic) = gif.picture(last) else {
                        std::thread::sleep(step.saturating_sub(tick.elapsed()).max(Duration::from_millis(5)));
                        continue;
                    };
                    let px = std::slice::from_raw_parts_mut(bits as *mut u32, len);
                    if let Some(f) = &mut fake {
                        f.draw(px);
                    // (a frame Windows did not give is left out, not written again as the last one)
                    } else if gdi::BitBlt(mem, 0, 0, w, h, screen, x, y, gdi::SRCCOPY | gdi::CAPTUREBLT) == 0 {
                        if last {
                            return end(gif, last_at);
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
                    let at = tick.duration_since(t0).saturating_sub(held);
                    if !gif.push(pic, at) {
                        return None;
                    }
                    last_at = Some(at);
                    if last {
                        return end(gif, last_at);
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
            res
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
mod mf {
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

    /// How a recording that did not end well ended: why, and whether its file was finished all
    /// the same (with what it had until then: worth keeping when it can be played).
    #[derive(Debug)]
    pub struct Ended {
        pub why: super::Why,
        pub kept: bool,
    }

    /// What failed before (`framed` false) or after the first picture, as an `Ended` whose file
    /// was not finished.
    fn ended(e: &windows::core::Error, path: &Path, framed: bool) -> Ended {
        Ended { why: super::why_of(e.code().0, super::low_space(path), framed), kept: false }
    }

    /// Records the area into `path` on this thread, the film's writer made first.
    #[allow(clippy::too_many_arguments)]
    pub fn record(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &AtomicBool, first: &AtomicBool, sources: Sources) -> std::result::Result<(), Ended> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = match MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                Ok(()) => {
                    let r = run(open(path, w, h, sources.any()), x, y, w, h, path, stop, paused, first, &sources);
                    let _ = MFShutdown();
                    r
                }
                Err(e) => Err(ended(&e, path, false)),
            };
            CoUninitialize();
            r
        }
    }

    /// Whether a film's sound stream is made for the sound chosen now (a test's made-up
    /// recording always has one).
    pub fn wants_sound() -> bool {
        Sources::chosen().any()
    }

    /// The sound a film records: the computer's, the microphone's (which one: empty for the
    /// default). Taken when Record is pressed, on the thread that holds the settings, and
    /// handed to the film's thread: that thread has its own copy of the settings, from when it
    /// was made, which a chip clicked since does not reach.
    pub struct Sources {
        pub system: bool,
        pub mic: bool,
        pub mic_id: String,
    }

    impl Sources {
        pub fn chosen() -> Sources {
            let c = crate::config::get();
            Sources { system: c.rec_sound, mic: c.rec_mic, mic_id: c.rec_mic_id }
        }

        /// A sound stream is wanted (a test's made-up recording always has one).
        fn any(&self) -> bool {
            crate::test_env("SKYSHOT_REC_FAKE").is_some() || self.system || self.mic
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
        paused: std::sync::Arc<AtomicBool>,
        first: std::sync::Arc<AtomicBool>,
        sources: Sources,
    }

    /// What the hidden file of a film made ready is called: a dot first and ".part" last, so
    /// that no one takes it for a recording (and Skyshot's numbered names never count it).
    const PART_HEAD: &str = ".Skyshot film ";
    const PART_TAIL: &str = ".part";

    fn is_part(name: &str) -> bool {
        name.starts_with(PART_HEAD) && name.ends_with(PART_TAIL)
    }

    /// A new hidden file's name in `dir`, for a film made ready.
    fn part_name(dir: &Path) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        dir.join(format!("{PART_HEAD}{}-{}{PART_TAIL}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)))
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

    fn set_hidden(path: &Path, hidden: bool) {
        use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL};
        let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            SetFileAttributesW(w.as_ptr(), if hidden { FILE_ATTRIBUTE_HIDDEN } else { FILE_ATTRIBUTE_NORMAL });
        }
    }

    /// The finished film, out of its hidden file and under its own name (over the empty file
    /// that reserved the name). Media Foundation holds the file open, without leave to rename
    /// it, until the writer is let go: so only now. Waits a little for a virus scanner that
    /// looks at the new file; copies it when it cannot be moved.
    pub(super) fn settle(part: &Path, to: &Path) -> std::path::PathBuf {
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
        if !part.exists() {
            return to.to_path_buf();
        }
        set_hidden(part, false);
        let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
        let (from, into) = (wide(part), wide(to));
        for _ in 0..20 {
            if unsafe { MoveFileExW(from.as_ptr(), into.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) } != 0 {
                return to.to_path_buf();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // (a copy counts only when it is whole)
        let len = std::fs::metadata(part).map(|m| m.len()).ok();
        if std::fs::copy(part, to).ok().is_some_and(|n| Some(n) == len) {
            let _ = std::fs::remove_file(part);
            return to.to_path_buf();
        }
        // Neither: another program holds the name. The film goes whole under another name
        // beside it ("Recording 5 (2).mp4"; never over a file that is there), and the file that
        // held the name goes if it can: it is not the film. Failing that too, the film stays
        // where it is, no longer hidden, and that is where it is said to be.
        let (dir, stem) = (to.parent().unwrap_or(Path::new(".")), to.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        let ext = to.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
        for n in 2..50 {
            let other = dir.join(format!("{stem} ({n}).{ext}"));
            if unsafe { MoveFileExW(from.as_ptr(), wide(&other).as_ptr(), MOVEFILE_WRITE_THROUGH) } != 0 {
                let _ = std::fs::remove_file(to);
                return other;
            }
        }
        part.to_path_buf()
    }

    /// Where a film landed when it could not go under the name reserved for it: (that name,
    /// where it is). Set by the film's thread, taken when the recording is finished.
    pub(super) static LANDED: std::sync::Mutex<Option<(std::path::PathBuf, std::path::PathBuf)>> = std::sync::Mutex::new(None);

    /// Where the film meant for `to` is: there, or where it landed instead.
    pub(super) fn landed_at(to: &Path) -> std::path::PathBuf {
        LANDED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(t, _)| t == to).map(|(_, at)| at.clone()).unwrap_or_else(|| to.to_path_buf())
    }

    /// Starts making the writer of a `w` x `h` film, into a hidden file of its own in `dir`.
    pub fn prepare(dir: &Path, w: i32, h: i32) -> Option<Ready> {
        let (go, wait) = std::sync::mpsc::channel::<Go>();
        let path = part_name(dir);
        let path2 = path.clone();
        let sound = wants_sound();
        READY_THREADS.fetch_add(1, Ordering::SeqCst);
        let thread = std::thread::Builder::new().name("film".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = match MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                Ok(()) => {
                    let opened = open(&path2, w, h, sound);
                    // (hidden once it is made: Media Foundation makes the file anew, which a
                    // hidden one already there would refuse)
                    set_hidden(&path2, true);
                    let r = match wait.recv() {
                        Ok(g) => {
                            // (the writer is let go inside `run`: the file can then be renamed)
                            let r = run(opened, g.x, g.y, w, h, &path2, &g.stop, &g.paused, &g.first, &g.sources);
                            let at = settle(&path2, &g.to);
                            if at != g.to {
                                *LANDED.lock().unwrap_or_else(|e| e.into_inner()) = Some((g.to.clone(), at));
                            }
                            Some(r)
                        }
                        // Not recorded after all: the writer goes unfinished, and its file
                        // with it (once the writer has let go of it).
                        Err(_) => {
                            drop(opened);
                            None
                        }
                    };
                    let _ = MFShutdown();
                    r
                }
                Err(e) => wait.recv().ok().map(|_| Err(ended(&e, &path2, false))),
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
            Ok(t) => Some(Ready { w, h, sound, part: path, go: Some(go), thread: Some(t) }),
            Err(_) => {
                READY_THREADS.fetch_sub(1, Ordering::SeqCst);
                let _ = std::fs::remove_file(&path);
                None
            }
        }
    }

    impl Ready {
        /// Records the area at (x, y) with the writer made ready, until `stop`, into `to` (a
        /// name already reserved); on the writer's own thread, waited for here.
        #[allow(clippy::too_many_arguments)]
        pub fn record(mut self, x: i32, y: i32, to: &Path, stop: std::sync::Arc<AtomicBool>, paused: std::sync::Arc<AtomicBool>, first: std::sync::Arc<AtomicBool>, sources: Sources) -> std::result::Result<(), Ended> {
            let go = self.go.take().expect("not sent before");
            let thread = self.thread.take().expect("not taken before");
            let _ = go.send(Go { x, y, to: to.to_path_buf(), stop, paused, first, sources });
            thread.join().unwrap_or_else(|_| Err(Ended { why: super::Why::Setup, kept: false }))
        }
    }

    impl Drop for Ready {
        fn drop(&mut self) {
            // (the thread sees the channel closed: it throws the writer away, removes the
            // file and ends, without being waited for here)
            self.go.take();
        }
    }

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
        out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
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
            // (a test's made-up recording leaves the user's own last note alone)
            let name = if crate::test_env("SKYSHOT_REC_FAKE").is_some() { "skyshot-sound-report-test.txt" } else { "skyshot-sound-report.txt" };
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
        /// heard, a muted source left out).
        unsafe fn write_to(&mut self, writer: &IMFSinkWriter, stream: u32, cap: &super::super::audio::Capture, t0q: u64, upto: i64) -> Result<()> {
            use super::super::audio::{bend, frame_of, place, to_i16, Piece, CHANNELS, RATE};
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
                    let own = frame_of(p.at + delay, t0q, 0);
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
            if upto <= self.cuts.read {
                return Ok(());
            }
            let frames = (upto - self.cuts.read) as usize;
            let mut mix = vec![0.0f32; frames * CHANNELS];
            for (which, q, _) in &mut self.pieces {
                let gain = if crate::ui::recpill::SOUNDS.is_muted(*which) { 0.0 } else { 1.0 };
                self.notes[*which].4 += place(q, self.cuts.read, &mut mix, gain);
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
            let pcm = to_i16(&mix);
            let bytes = (pcm.len() * 2) as u32;
            let buf = MFCreateMemoryBuffer(bytes)?;
            let mut p: *mut u8 = null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, p, bytes as usize);
            buf.Unlock()?;
            buf.SetCurrentLength(bytes)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(self.written * 10_000_000 / RATE as i64)?;
            sample.SetSampleDuration(end * 10_000_000 / RATE as i64 - self.written * 10_000_000 / RATE as i64)?;
            writer.WriteSample(stream, &sample)?;
            self.written = end;
            Ok(())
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
    unsafe fn open(path: &Path, w: i32, h: i32, want: bool) -> Result<(IMFSinkWriter, u32, Option<u32>, bool)> {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        // (an MP4 whatever the file is called: a film made ready is written as ".part")
        attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        let url = HSTRING::from(path.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, &attrs)?;

        let out = video_type(&MFVideoFormat_H264, w, h)?;
        let bitrate = ((w as f64 * h as f64 * FPS as f64 * 0.18) as u32).clamp(1_500_000, 40_000_000);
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
        // The sound, when it is chosen: its own stream beside the picture's. (No AAC encoder,
        // as on Windows "N" without its media pack: the film is made without sound.)
        // (tests: a made-up screen and sound, see audio::fake_flash)
        let sound = if want { sound_stream(&writer).ok() } else { None };
        writer.BeginWriting()?;
        Ok((writer, stream, sound, want && sound.is_none()))
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn run(opened: Result<(IMFSinkWriter, u32, Option<u32>, bool)>, x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &AtomicBool, first: &AtomicBool, sources: &Sources) -> std::result::Result<(), Ended> {
        let (writer, stream, sound, no_aac) = opened.map_err(|e| ended(&e, path, false))?;
        // (said when this recording starts: a writer made ahead must not touch the note of
        // the recording before it)
        *super::SOUND_NOTE.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
            let capture = sound.and_then(|_| super::super::audio::Capture::start(sources.system, sources.mic, &sources.mic_id));
            use super::super::audio::{frame_of, now_100ns, RATE};
            let mut ear = Ear::default();
            let t0q = now_100ns();
            let mut held = 0u64;
            let mut last_ts = 0i64;
            let mut end = 0;
            let frame = Duration::from_nanos(1_000_000_000 / FPS as u64);
            let mut n = 0u64;
            let mut grabs = Grabs::default();
            // (pictures written: a film with none is not worth keeping)
            let mut framed = 0u64;
            // A failure halfway (a full disk, a graphics device lost) ends the loop, not the
            // film: what was recorded until then is finished below and kept if it plays.
            let mut went = (|| -> Result<()> {
                loop {
                    if paused.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                        let start = now_100ns();
                        let cut = frame_of(start, t0q, 0);
                        ear.cuts.pauses.push_back(cut..i64::MAX);
                        while paused.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(10));
                            // Keep draining. Packets still in flight can belong before the cut.
                            if let (Some(s), Some(cap)) = (sound, &capture) {
                                let now = frame_of(now_100ns(), t0q, 0);
                                ear.write_to(&writer, s, cap, t0q, now - SOUND_LAG)?;
                            }
                        }
                        if stop.load(Ordering::SeqCst) {
                            end = cut;
                            break;
                        }
                        let resume = now_100ns();
                        held += resume - start;
                        ear.cuts.pauses.back_mut().unwrap().end = frame_of(resume, t0q, 0);
                        continue;
                    }
                    let last = stop.load(Ordering::SeqCst);
                    if last && paused.load(Ordering::SeqCst) {
                        // Stopped while paused: what is on the screen now was not meant to be
                        // recorded. The film ends with the frames it has.
                        break;
                    }
                    // The picture's moment is when its reading begins: what comes back is the screen
                    // as it stood then or a little later, and reading a large area takes tens of
                    // milliseconds. Stamped once it was read, every picture lay that much late in
                    // the film, behind its sound.
                    let grab = now_100ns();
                    let ts = (grab - t0q - held) as i64;
                    if fake {
                        let v = if super::super::audio::fake_flash(super::super::audio::now_100ns()) { 0xff } else { 0 };
                        std::ptr::write_bytes(bits as *mut u8, v, len as usize);
                        if fake_pc {
                            std::thread::sleep(Duration::from_millis(super::super::audio::FAKE_GRAB_MS));
                        }
                    // (a frame Windows did not give is left out, not written again as the last one)
                    } else if gdi::BitBlt(mem, 0, 0, w, h, screen, x, y, gdi::SRCCOPY | gdi::CAPTUREBLT) == 0 {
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
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buf)?;
                    sample.SetSampleTime(ts)?;
                    sample.SetSampleDuration(10_000_000 / FPS as i64)?;
                    #[cfg(test)]
                    if FAIL_AFTER.load(Ordering::SeqCst) == framed + 1 {
                        return Err(windows::core::HRESULT(0x8007_0070_u32 as i32).into());
                    }
                    writer.WriteSample(stream, &sample)?;
                    framed += 1;
                    last_ts = ts;
                    end = frame_of(grab, t0q, 0) + RATE as i64 / FPS as i64;
                    // (the sound up to a little before now: what was heard until then has come)
                    if let (Some(s), Some(cap)) = (sound, &capture) {
                        let now = frame_of(now_100ns(), t0q, 0);
                        ear.write_to(&writer, s, cap, t0q, end.min(now - SOUND_LAG))?;
                    }
                    if last {
                        break;
                    }

                    // Sleep to the next frame; when the machine fell behind, skip the missed ones.
                    let elapsed = now_100ns() - t0q - held;
                    n = n.max(elapsed * FPS as u64 / 10_000_000) + 1;
                    let next = n * 10_000_000 / FPS as u64;
                    if next > elapsed {
                        std::thread::sleep(Duration::from_nanos((next - elapsed) * 100));
                    }
                }
                Ok(())
            })();
            // The sound to the end of the last frame: what was heard last is waited for, then
            // the sources stop (after a failure too: the microphone is not left open).
            if let (Some(s), Some(cap)) = (sound, capture) {
                if went.is_ok() {
                    std::thread::sleep(Duration::from_millis((SOUND_LAG * 1000 / super::super::audio::RATE as i64) as u64));
                    went = ear.write_to(&writer, s, &cap, t0q, end);
                }
                let sources = cap.sources.clone();
                cap.stop();
                ear.report(&sources, last_ts, &grabs);
            }
            match went {
                Ok(()) => writer.Finalize().map_err(|e| ended(&e, path, true)),
                Err(e) => {
                    let why = super::why_of(e.code().0, super::low_space(path), framed > 0);
                    Err(Ended { why, kept: framed > 0 && writer.Finalize().is_ok() })
                }
            }
        })();

        gdi::SelectObject(mem, old);
        if !dib.is_null() {
            gdi::DeleteObject(dib);
        }
        gdi::DeleteDC(mem);
        gdi::ReleaseDC(null_mut(), screen);
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One made-up recording at a time: the switches they set (`SKYSHOT_REC_FAKE`) are the
    /// process's, and one recording without them would read the real screen and sound.
    static RECORDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A GIF recorded from made-up pictures: about 12 frames a second, the first one whole and
    /// the rest only what changed, its length the time recorded, and readable by the trimmer.
    #[test]
    fn a_gif_recording_keeps_its_frames_and_its_time() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-gif-rec-{}.gif", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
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
        assert!(made.is_some() && first.load(Ordering::SeqCst));
        let clip = clip.expect("it reads");
        assert!(clip.keys.len() >= 10, "{} frames", clip.keys.len());
        assert!((950..=1_250).contains(&clip.len_ms), "{} ms", clip.len_ms);
        assert!(whole[0] && !whole[1..].iter().any(|&w| w), "{whole:?}");
    }

    /// Measuring, not a check (run alone, with `SKYSHOT_REC_START_MEASURE=1` and
    /// `--nocapture`): how long a film takes from the call that records it to its first picture,
    /// three times in a row, made-up pictures and sound.
    #[test]
    fn record_start_measured() {
        if std::env::var("SKYSHOT_REC_START_MEASURE").is_err() {
            return;
        }
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        for (w, h, made) in [(1920, 1080, false), (1920, 1080, false), (3840, 2160, false), (1920, 1080, true), (1920, 1080, true), (3840, 2160, true)] {
            let path = std::env::temp_dir().join(format!("skyshot-start-{}.mp4", std::process::id()));
            let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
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
        std::thread::sleep(std::time::Duration::from_millis(1_500));
        let before = names(&dir);
        let was_hidden = hidden(&ready.part);
        let path = output::reserve(&dir, "Recording", "mp4");
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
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

    /// The sound chosen when Record is pressed is the sound recorded, even with a writer made
    /// ready before: switching the microphone off with its chip after the area was chosen
    /// keeps it out of the film (and the other way round).
    #[test]
    fn the_sound_chosen_at_record_is_recorded_by_a_film_made_ready() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let dir = folder("chosen");
        let mut seen = Vec::new();
        for (before, after) in [((true, true), (true, false)), ((true, false), (false, true))] {
            crate::config::update(|c| (c.rec_sound, c.rec_mic) = before);
            let ready = mf::prepare(&dir, 320, 240).expect("made ready");
            std::thread::sleep(std::time::Duration::from_millis(800));
            crate::config::update(|c| (c.rec_sound, c.rec_mic) = after);
            *super::super::audio::STARTED_WITH.lock().unwrap() = None;
            let path = output::reserve(&dir, "Recording", "mp4");
            let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
            let made = std::thread::scope(|sc| {
                sc.spawn(|| {
                    super::super::audio::wait_for(|| first.load(Ordering::SeqCst), std::time::Duration::from_secs(5));
                    stop.store(true, Ordering::SeqCst);
                });
                ready.record(0, 0, &path, stop.clone(), paused.clone(), first.clone(), mf::Sources::chosen())
            });
            assert!(made.is_ok(), "{made:?}");
            seen.push(*super::super::audio::STARTED_WITH.lock().unwrap());
        }
        std::env::remove_var("SKYSHOT_REC_FAKE");
        crate::config::update(|c| (c.rec_sound, c.rec_mic) = (false, false));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(seen, [Some((true, false)), Some((false, true))]);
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
        let at = mf::settle(&part, &to);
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

    /// Measuring, not a check (run alone, with `SKYSHOT_GIF_MEASURE=1` and `--nocapture`): how
    /// many frames a second a GIF of made-up pictures gets at 1080p and 4K, and the CPU it costs.
    #[test]
    fn gif_speed_measured() {
        if std::env::var("SKYSHOT_GIF_MEASURE").is_err() {
            return;
        }
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        for (w, h) in [(1920, 1080), (3840, 2160)] {
            for mode in ["window", "motion"] {
                std::env::set_var("SKYSHOT_REC_FAKE", mode);
                let path = std::env::temp_dir().join(format!("skyshot-gif-speed-{}.gif", std::process::id()));
                let (stop, paused, first) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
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

    /// A recording whose writing fails halfway, as on a full disk (`mf::FAIL_AFTER`): the film
    /// is finished with what it had and plays, the note says the disk is full (not "Try a
    /// smaller area"), and its sound's sources are stopped (they ran on, the microphone open).
    #[test]
    fn a_recording_that_breaks_halfway_keeps_what_it_had_and_says_why() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "1");
        let path = std::env::temp_dir().join(format!("skyshot-broken-{}.mp4", std::process::id()));
        let (stop, paused, first) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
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
        assert!(e.kept, "the film was not finished");
        let clip = clip.expect("the film it had plays");
        assert!(clip.len_ms >= 400, "{} ms", clip.len_ms);
        assert_eq!(running, 0, "its sound is still being captured");
        assert_eq!(ended_note(e.why, true).unwrap().0, "Recording stopped early");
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
        assert_eq!(ended_note(Why::Fine, true), None);
        assert!(ended_note(Why::DiskFull, false).unwrap().1.contains("disk is full"));
        assert!(ended_note(Why::Broke, true).unwrap().1.contains("is saved"));
        assert!(!ended_note(Why::DiskFull, true).unwrap().1.contains("smaller area"));
        for w in [Why::Fine, Why::Setup, Why::DiskFull, Why::Broke] {
            assert_eq!(Why::from_code(w as isize), w);
        }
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
        let (stop, paused, first) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let ms = |n| std::thread::sleep(std::time::Duration::from_millis(n));
                ms(1300);
                paused.store(true, Ordering::SeqCst);
                ms(500);
                paused.store(false, Ordering::SeqCst);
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
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false), AtomicBool::new(false));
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
        let (stop, paused, first) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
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
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
        let (s2, p2) = (stop.clone(), paused.clone());
        let t = std::thread::spawn(move || {
            let ms = |n| std::thread::sleep(std::time::Duration::from_millis(n));
            ms(1600);
            p2.store(true, Ordering::SeqCst);
            ms(800);
            p2.store(false, Ordering::SeqCst);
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

    /// A recording of a made-up PC that behaves as a real one does (`SKYSHOT_REC_FAKE=pc`): its
    /// screen takes 60 ms to read, and its sound is handed over 100 ms before the speakers play
    /// it, which is when the picture flashes. In the film each beep still has its flash: the
    /// picture is stamped when its reading begins and the sound placed when it is heard. (Each
    /// stamped as it came, the beep was 160 ms and more before its flash: the sound ahead of the
    /// lips, 18 Dec 2026.) The note it leaves says how long reading took and what the speakers
    /// said.
    #[test]
    fn the_sound_stays_with_the_lips_on_a_slow_screen_and_late_speakers() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SKYSHOT_TESTS", "1");
        std::env::set_var("SKYSHOT_REC_FAKE", "pc");
        let path = std::env::temp_dir().join(format!("skyshot-lips-{}.mp4", std::process::id()));
        let (stop, paused, first) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false), AtomicBool::new(false));
        let s2 = stop.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(3600));
            s2.store(true, Ordering::SeqCst);
        });
        let made = mf::record(0, 0, 320, 240, &path, &stop, &paused, &first, mf::Sources::chosen());
        std::env::remove_var("SKYSHOT_REC_FAKE");
        t.join().unwrap();
        made.expect("recorded");
        let (flashes, beeps) = super::super::film::flashes_and_beeps(&path).expect("read back");
        let len = super::super::film::clip(&path).map(|c| c.len_ms as i64).expect("its length");
        let _ = std::fs::remove_file(&path);
        eprintln!("flashes {flashes:?}\nbeeps   {beeps:?}");
        assert!(beeps.len() >= 2, "flashes {flashes:?} beeps {beeps:?}");
        // (a beep that begins in the film's last tenth of a second has its flash in a picture
        // that was never read: the sound goes on a frame past the last picture's start, which
        // was read before the flash. Which recordings end so depends on how long starting took)
        for b in beeps.iter().filter(|b| **b < len - 100) {
            // (a picture every 67 ms, on the 33 ms grid: the flash is in the first read after it began)
            let f = flashes.iter().min_by_key(|f| (*f - b).abs()).expect("a flash");
            assert!((-15..=55).contains(&(f - b)), "a beep at {b} ms, its flash at {f} ms");
        }
        let note = std::fs::read_to_string(std::env::temp_dir().join("skyshot-sound-report-test.txt")).unwrap_or_default();
        assert!(note.contains("reading one took 6") && note.contains("placed 100.0 ms after its moment"), "{note}");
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
