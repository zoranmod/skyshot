//! Screen recording on a Mac: the selected area to an H.264 MP4 or an animated GIF, with a
//! frame around the area and a small stop control while it runs. ScreenCaptureKit delivers the
//! frames (leaving Skyshot's own windows out of them), AVFoundation writes the film.

use super::audio;
use super::capture::{self, Screen};
use super::ffi::*;
use super::surface::{Ev, Kind, Surface, LEVEL_FLOAT};
use crate::output;
use crate::ui::overlay::count::{self, Handoff};
use crate::ui::recpill::{self, button_at_xy, Button, PH, PM, SOUNDS};
use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, AnyProtocol};
use objc2::{class, define_class, msg_send, AnyThread, ClassType, DefinedClass};
use objc2_foundation::{NSArray, NSObject, NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const FPS: i32 = crate::filmsize::FPS as i32;

/// How long the control takes to flow out of the countdown, and the frame to draw itself (s);
/// with less motion both only fade in, in `INTRO_FADE`. As on Windows (win/rec.rs).
const INTRO: f32 = 0.42;
const INTRO_FRAME: f32 = 0.25;
const INTRO_FADE: f32 = 0.16;
/// How long the control takes to leave once the file is written, as the card comes in (s).
const LEAVE: f32 = 0.16;

/// The way from a countdown into a recording: since when, the countdown's shape and its middle
/// (points on the screen), and how far round the area's edge the frame begins (the point
/// nearest the countdown).
struct Intro {
    t0: Instant,
    from: Handoff,
    at: (f64, f64),
    start: f32,
}

/// The control on its way out once the file is written: it shrinks a little into its own
/// middle and fades (with less motion it only fades).
struct Leaving {
    pill: Surface,
    scale: f32,
    t0: Instant,
    /// Begun by a countdown: the overlay comes back over its area once the control is gone.
    back: Option<super::overlay::Again>,
}

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVVideoCodecKey: &'static NSString;
    static AVVideoColorPropertiesKey: &'static NSString;
    static AVVideoColorPrimariesKey: &'static NSString;
    static AVVideoTransferFunctionKey: &'static NSString;
    static AVVideoYCbCrMatrixKey: &'static NSString;
    static AVVideoWidthKey: &'static NSString;
    static AVVideoHeightKey: &'static NSString;
    static AVVideoCompressionPropertiesKey: &'static NSString;
    static AVVideoAverageBitRateKey: &'static NSString;
    static AVVideoMaxKeyFrameIntervalKey: &'static NSString;
    static AVVideoMaxKeyFrameIntervalDurationKey: &'static NSString;
}

#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetImageBuffer(buf: *mut CMSampleBuffer) -> *mut CVBuffer;
}

#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    fn CVPixelBufferLockBaseAddress(b: *mut CVBuffer, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(b: *mut CVBuffer, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(b: *mut CVBuffer) -> *const u8;
    fn CVPixelBufferGetBytesPerRow(b: *mut CVBuffer) -> usize;
    fn CVPixelBufferGetWidth(b: *mut CVBuffer) -> usize;
    fn CVPixelBufferGetHeight(b: *mut CVBuffer) -> usize;
    fn CVPixelBufferGetPixelFormatType(b: *mut CVBuffer) -> u32;
}

extern "C" {
    fn dispatch_queue_create(label: *const std::ffi::c_char, attr: *const c_void) -> *mut AnyObject;
    fn dispatch_release(object: *mut AnyObject);
}

/// An Objective-C object that is handed between threads (the writer and its parts are made
/// on the main thread and used on the frames' queue, never both at once: the lock sees to it).
struct Obj(Retained<AnyObject>);
unsafe impl Send for Obj {}

/// What the frames' queue and the main thread share.
struct Shared {
    writer: Option<Obj>,
    input: Option<Obj>,
    adaptor: Option<Obj>,
    gif: Option<crate::gifenc::Recorder<std::io::BufWriter<std::fs::File>>>,
    /// When the first frame came.
    t0: Option<Instant>,
    /// Time spent paused: cut out of the film.
    held: Duration,
    pause_at: Option<Instant>,
    /// When the GIF's next frame is due (seconds on the film's timeline; below 0: now), and the
    /// screen as it came before that: written once it is due, if nothing newer came (`overdue`).
    gif_due: f64,
    gif_early: Option<Owned>,
    /// The screen as it came last, when it found no place on the film, and how long after it was
    /// taken (seconds): paused, or the encoder had no room (`missing`).
    missed: Option<(Owned, f64)>,
    /// A refused running picture keeps its own time even if a pause follows.
    refused: Option<(Owned, f64)>,
    frames: u64,
    failed: bool,
    /// macOS ended the stream by itself (its error's code): a display gone, "Stop Sharing".
    stopped: Option<isize>,
    done: bool,
    /// The film's clock on the host clock (seconds), the one ScreenCaptureKit stamps frames
    /// and sound with: when the first frame was taken, the pauses so far, and the one going
    /// on (`film_at`).
    t0_host: Option<f64>,
    /// What each source's moments are moved by (`audio::sane_moment`), seconds.
    shift: [f64; 2],
    /// The microphone's own session where ScreenCaptureKit cannot give it (macOS 14: mic.rs).
    mic_session: Option<Obj>,
    pauses: Vec<(f64, f64)>,
    pause_host: Option<f64>,
    /// Where the last frame was put on the film (seconds): the next goes after it.
    last_at: f64,
    /// The film's sound, when it has any: the encoder's input, and the mix not yet written.
    sound: Option<Sound>,
    /// The sounds asked for (the computer's, the microphone), how many packets each gave,
    /// the microphone's loudest sample, and whether the sound was lost on the way: for the
    /// note said once it is saved (`sound_note`).
    asked: [bool; 2],
    packets: [u64; 2],
    mic_watch: crate::steady::MicWatch,
    mic_peak: f32,
    sound_lost: bool,
}

struct Sound {
    input: Obj,
    mix: audio::Mix,
    /// Where the last packet of each source ended (the computer's, the microphone's): the
    /// next is joined on to it (`audio::join`).
    next: [Option<i64>; 2],
}

impl Shared {
    /// Pauses, or goes on: whether it is paused now.
    fn turn(&mut self) -> bool {
        self.turn_at(audio::host_now())
    }

    fn turn_at(&mut self, host: f64) -> bool {
        match self.pause_at.take() {
            Some(since) => {
                // (paused since before its first picture: there is no time to cut out yet)
                if self.t0.is_some() {
                    self.held += since.elapsed();
                }
                // (the film's clock goes on from where it stopped: sound and picture both)
                if let Some(p) = self.pause_host.take() {
                    self.pauses.push((p, host.max(p)));
                }
            }
            None => {
                self.pause_at = Some(Instant::now());
                // The first picture may still be on its way to us.
                self.pause_host = Some(self.t0_host.map_or(host, |t| t.max(host)));
            }
        }
        self.pause_at.is_some()
    }

    /// Recorded time so far.
    fn now(&self) -> Duration {
        let Some(t0) = self.t0 else { return Duration::ZERO };
        t0.elapsed().saturating_sub(self.held + self.pause_at.map(|p| p.elapsed()).unwrap_or_default())
    }

    /// Where a moment of the host clock lies on the film (seconds), the pauses taken out; None
    /// before the first frame and during a pause.
    fn film_at(&self, host: f64) -> Option<f64> {
        let t0 = self.t0_host?;
        if host < t0 || self.pause_host.is_some_and(|p| host >= p) {
            return None;
        }
        let mut cut = 0.0;
        for &(a, b) in &self.pauses {
            if host >= a && host < b {
                return None;
            }
            if host >= b {
                cut += b - a;
            }
        }
        Some(host - t0 - cut)
    }

    /// The microphone's own session stopped, if there is one.
    fn end_mic(&mut self) {
        if let Some(m) = self.mic_session.take() {
            super::mic::run(m.0, false);
        }
    }

    /// How long the film is now (seconds on its timeline).
    fn film_now(&self) -> f64 {
        let Some(t0) = self.t0_host else { return 0.0 };
        let h = self.pause_host.unwrap_or_else(audio::host_now);
        let cut: f64 = self.pauses.iter().map(|(a, b)| b - a).sum();
        (h - t0 - cut).max(0.0)
    }

    /// One packet of sound (the computer's or the microphone's), put on the film where it was
    /// heard; what is old enough is written.
    unsafe fn sound(&mut self, buf: *mut CMSampleBuffer, source: usize) {
        self.sound_at(buf, source, audio::heard_at(buf));
    }

    /// The same, with the moment the packet was heard already told on the host clock
    /// (`stamped`: from the microphone's own session, mic.rs).
    unsafe fn sound_at(&mut self, buf: *mut CMSampleBuffer, source: usize, stamped: Option<f64>) {
        if self.done || self.failed || self.sound.is_none() {
            return;
        }
        let samples = audio::samples_of(buf);
        // (a moment that cannot be, in the future or long past, is moved to when it came)
        let dur = samples.as_ref().map(|s| (s.len() / audio::CHANNELS) as f64 / audio::RATE as f64).unwrap_or(0.0);
        let heard = stamped.map(|h| audio::sane_moment(&mut self.shift[source.min(1)], h, audio::host_now(), dur));
        let film = heard.and_then(|h| self.film_at(h));
        // (`SKYSHOT_SOUND_LOG`, for the tests: each packet as it comes)
        if super::test_env("SKYSHOT_SOUND_LOG").is_some() {
            let loud = samples.as_ref().map(|s| s.iter().fold(0f32, |m, v| m.max(v.abs()))).unwrap_or(-1.0);
            super::log(&format!("sound packet {source}: stamped {:?}, heard {:?} (now {:.3}), film {film:?}, {} frames, loudest {loud:.2}; t0 {:?}, pauses {:?} {:?}", stamped.map(|h| (h * 1000.0).round() / 1000.0), heard.map(|h| (h * 1000.0).round() / 1000.0), audio::host_now(), samples.as_ref().map(|s| s.len() / 2).unwrap_or(0), self.t0_host, self.pauses, self.pause_host));
        }
        let (Some(heard), Some(zero), Some(mut samples), Some(snd)) = (heard, self.t0_host, samples, self.sound.as_mut()) else { return };
        let source = source.min(1);
        let mut any = false;
        audio::audible(heard, zero, &self.pauses, self.pause_host, &mut samples, |host, at, part| {
            let len = (part.len() / audio::CHANNELS) as i64;
            let peak = part.iter().fold(0f32, |m, v| m.max(v.abs()));
            SOUNDS.heard(source, peak);
            any = true;
            if source == 1 {
                self.mic_peak = self.mic_peak.max(peak);
                self.mic_watch.heard(at + len as f64 / audio::RATE as f64);
            }
            let pos = audio::join(&mut snd.next[source], (at * audio::RATE as f64).round() as i64, len);
            SOUNDS.hush(source, units(host), audio::RATE, part);
            snd.mix.place(pos, part);
        });
        if !any {
            return;
        }
        self.packets[source] += 1;
        let upto = snd.mix.latest - (audio::OPEN_S * audio::RATE as f64) as i64;
        self.write_sound(upto, false);
    }

    /// Writes the sound up to `upto` (samples), silence where nothing was heard. Only when the
    /// encoder has room, unless `last` (the end of the film: it waits a moment for room).
    unsafe fn write_sound(&mut self, upto: i64, last: bool) {
        let Some(snd) = self.sound.as_mut() else { return };
        // The final flush shares a single wait budget across all pieces.
        const TRIES: usize = 200;
        const RETRY: Duration = Duration::from_millis(5);
        let mut waited = 0;
        while snd.mix.written() < upto {
            let ready: bool = msg_send![&*snd.input.0, isReadyForMoreMediaData];
            let Some(sb) = ready.then(|| snd.mix.try_take(upto, |at, v| audio::film_buffer(at, v))).flatten() else {
                if !last || waited == TRIES {
                    self.sound_lost |= last;
                    return;
                }
                std::thread::sleep(RETRY);
                waited += 1;
                continue;
            };
            let ok: bool = msg_send![&*snd.input.0, appendSampleBuffer: sb as *mut CMSampleBuffer];
            CFRelease(sb);
            if !ok {
                // (the sound is lost, not the film: it goes on without)
                self.sound = None;
                self.sound_lost = true;
                return;
            }
        }
    }

    /// Why the film's sound is not what was asked for, if it is not: as on Windows (win/rec.rs).
    fn sound_note(&self, film_s: f64) -> Option<(&'static str, &'static str)> {
        if self.sound_lost {
            return Some(recpill::SOUND_NO_AAC);
        }
        let mut note = None;
        if self.asked[0] && self.packets[0] == 0 {
            note = Some(recpill::SOUND_SYSTEM_FAILED);
        }
        if self.asked[1] {
            if self.packets[1] == 0 {
                note = Some(recpill::SOUND_MIC_FAILED);
            } else if self.mic_watch.gone(film_s) {
                note = Some(recpill::SOUND_MIC_LOST);
            } else if film_s > recpill::MIC_SILENT_AFTER_S && self.mic_peak < recpill::MIC_SILENT_PEAK {
                note = Some(recpill::SOUND_MIC_SILENT);
            }
        }
        note
    }

    /// One frame from the screen, taken at `host` on the host clock (when the stream says).
    unsafe fn frame(&mut self, pb: *mut CVBuffer, host: Option<f64>) {
        if self.done || self.failed {
            return;
        }
        if self.pause_at.is_some() && !self.pause_host.zip(host).is_some_and(|(end, h)| h < end) {
            return self.miss(pb, host);
        }
        if self.t0.is_none() {
            let start = host.unwrap_or_else(audio::host_now);
            if self.pauses.iter().any(|&(a, b)| (a..b).contains(&start)) {
                return self.miss(pb, host);
            }
            self.pauses.retain(|&(_, b)| b > start);
            self.t0 = Some(Instant::now());
            self.t0_host = Some(start);
        }
        // (where it lies on the film: when it was taken, as the sound is placed)
        let at = match host.and_then(|h| self.film_at(h)) {
            Some(a) => a,
            None if host.is_some() => return self.miss(pb, host),
            None => self.now().as_secs_f64(),
        };
        if at <= self.last_at {
            return self.miss(pb, host);
        }
        if self.pause_at.is_none() {
            self.missed = None;
        }
        self.refused = None;
        if let (Some(input), Some(adaptor)) = (&self.input, &self.adaptor) {
            // (a frame the encoder has no room for waits: a newer one comes in a moment, or it)
            let ready: bool = msg_send![&*input.0, isReadyForMoreMediaData];
            if ready {
                self.last_at = at;
                let t = CMTime { value: (at * 1_000_000.0).round() as i64, timescale: 1_000_000, flags: 1, epoch: 0 };
                let ok: bool = msg_send![&*adaptor.0, appendPixelBuffer: pb, withPresentationTime: t];
                if ok {
                    self.frames += 1;
                } else {
                    self.failed = true;
                }
            }
            if !ready {
                self.refused = Owned::retain(pb as Ref).map(|p| (p, host.unwrap_or_else(audio::host_now)));
            }
            // (the sound follows the picture: what is old enough is written, silence where
            // nothing was heard)
            let upto = ((at - audio::OPEN_S) * audio::RATE as f64) as i64;
            self.write_sound(upto, false);
        } else if self.gif.is_some() {
            self.gif_picture(pb, at, false);
        }
    }

    /// A picture that has no place on the film now: kept until a newer one is written.
    unsafe fn miss(&mut self, pb: *mut CVBuffer, host: Option<f64>) {
        // (a tenth of a second at most: it is there within three of its frames)
        let late = host.map_or(0.0, |h| (audio::host_now() - h).clamp(0.0, 3.0 / FPS as f64));
        self.missed = Owned::retain(pb as Ref).map(|p| (p, late));
    }

    /// The picture kept by `miss` is written, once there is a place for it (asked FPS times a
    /// second, and at the film's end; not while paused: what one did then is not in the film
    /// until it goes on). macOS sends none when nothing changes: a film paused, another page
    /// opened, and gone on with showed the page before until something moved.
    unsafe fn missing(&mut self) {
        if self.pause_at.is_some() || self.missed.is_none() {
            if let Some((pic, host)) = self.refused.take() {
                self.frame(pic.0 as *mut CVBuffer, Some(host));
            }
        }
        if self.pause_at.is_some() {
            return;
        }
        // (dated as the screen's own are, by when it would have been taken, so that the next
        // real one is not older)
        if let Some((pic, late)) = self.missed.take() {
            self.frame(pic.0 as *mut CVBuffer, Some(audio::host_now() - late));
        }
    }

    /// The screen came for the last time before a GIF's next frame was due, and stands still
    /// since: that picture is written once its frame is due (asked FPS times a second), or at the
    /// film's end (`last`). macOS sends none when nothing changes: the GIF showed the one before
    /// it, a menu half open, until something moved again.
    unsafe fn overdue(&mut self, last: bool) {
        let at = self.film_now();
        if self.failed || !last && (self.done || self.pause_at.is_some() || at < self.gif_due) {
            return;
        }
        if let Some(pic) = self.gif_early.take() {
            // Give the last picture its minimum time inside the recorded interval.
            let at = if last { at - GIF_SHORTEST } else { at };
            self.gif_picture(pic.0 as *mut CVBuffer, at.max(self.last_at + GIF_SHORTEST), last);
        }
    }

    /// One picture at `at` (seconds) of a GIF; the `last` one is never left out.
    ///
    /// About 12 frames a second, made by the shared encoder (gifenc.rs: only what changed, a
    /// palette kept while it fits, on threads of its own), each placed on the film's time: a
    /// screen standing still sends no frames, and the one before shows on.
    unsafe fn gif_picture(&mut self, pb: *mut CVBuffer, at: f64, last: bool) {
        // (on a schedule of GIF_STEP, as Windows' timer: the screen's frames come every 33 ms,
        // and the first one 80 ms after the last kept would be 100 ms after it, 10 a second; the
        // one nearest each moment due is kept instead, half a frame early or later)
        let early = !last && self.gif_due >= 0.0 && at < self.gif_due - 0.5 / FPS as f64;
        // (nor is there room while every picture is still being made into a frame)
        let room = if early { None } else { self.gif.as_mut().and_then(|g| g.picture(last)) };
        self.gif_early = if room.is_none() { Owned::retain(pb as Ref) } else { None };
        let Some(pic) = room else { return };
        // (read only: 1; a buffer that cannot be locked, or is not the BGRA the stream was
        // asked for, or not the GIF's size, is skipped rather than read wrongly)
        if CVPixelBufferLockBaseAddress(pb, 1) != 0 {
            return;
        }
        let (w, h, row) = (CVPixelBufferGetWidth(pb), CVPixelBufferGetHeight(pb), CVPixelBufferGetBytesPerRow(pb));
        let base = CVPixelBufferGetBaseAddress(pb);
        let bgra = CVPixelBufferGetPixelFormatType(pb) == u32::from_be_bytes(*b"BGRA");
        if base.is_null() || !bgra || row < w * 4 || w == 0 || h == 0 || pic.len() != w * h {
            CVPixelBufferUnlockBaseAddress(pb, 1);
            return;
        }
        for y in 0..h {
            let src = std::slice::from_raw_parts(base.add(y * row), w * 4);
            for (d, s) in pic[y * w..(y + 1) * w].iter_mut().zip(src.chunks_exact(4)) {
                *d = u32::from_le_bytes([s[0], s[1], s[2], 0]);
            }
        }
        CVPixelBufferUnlockBaseAddress(pb, 1);
        self.last_at = at;
        // (the next one due a step on; after a stretch with no frames, a step from this one)
        self.gif_due = if self.gif_due < 0.0 || self.gif_due + GIF_STEP < at { at + GIF_STEP } else { self.gif_due + GIF_STEP };
        if self.gif.as_mut().is_some_and(|g| g.push(Duration::from_secs_f64(at))) {
            self.frames += 1;
        } else {
            self.failed = true;
        }
    }
}

/// The time between two frames of a GIF (seconds): about 12 a second, as on Windows (win/rec.rs).
const GIF_STEP: f64 = 0.08;
/// And the least one shows (seconds; `gifenc`): the last picture lies this far after the one
/// before it.
const GIF_SHORTEST: f64 = crate::gifenc::SHOWS.0 as f64 / 100.0;

pub struct SinkIvars {
    shared: Arc<Mutex<Shared>>,
}

define_class!(
    // Receives the frames of the stream, on the stream's own queue.
    #[unsafe(super(NSObject))]
    #[name = "SkyshotFrameSink"]
    #[ivars = SinkIvars]
    struct Sink;

    impl Sink {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &AnyObject, buf: *mut CMSampleBuffer, kind: isize) {
            // (kind 0 is the screen, 1 what the computer plays, 2 the microphone; a buffer
            // without a picture only says "nothing changed")
            if buf.is_null() {
                return;
            }
            unsafe {
                if kind == 1 || kind == 2 {
                    if let Ok(mut s) = self.ivars().shared.lock() {
                        s.sound(buf, kind as usize - 1);
                    }
                    return;
                }
                if kind != 0 {
                    return;
                }
                let pb = CMSampleBufferGetImageBuffer(buf);
                if !pb.is_null() {
                    let host = audio::heard_at(buf);
                    if let Ok(mut s) = self.ivars().shared.lock() {
                        s.frame(pb, host);
                    }
                }
            }
        }

        // (the microphone's own session, where the stream cannot hear it: macOS 14, mic.rs)
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn mic_output(&self, _output: &AnyObject, buf: *mut CMSampleBuffer, _connection: &AnyObject) {
            if buf.is_null() {
                return;
            }
            unsafe {
                if let Ok(mut s) = self.ivars().shared.lock() {
                    let clock = s.mic_session.as_ref().map(|m| super::mic::clock(&m.0)).unwrap_or(std::ptr::null());
                    let at = audio::heard_on(buf, clock);
                    s.sound_at(buf, 1, at);
                }
            }
        }

        // (the stream's delegate too: it stopped by itself, a display gone or a failure)
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &AnyObject, err: *mut AnyObject) {
            if let Ok(mut s) = self.ivars().shared.lock() {
                s.stopped = Some(code_of(err));
            }
        }
    }
);

/// An error's code (0 when there is none).
fn code_of(err: *mut AnyObject) -> isize {
    unsafe { err.as_ref().map(|e| msg_send![e, code]).unwrap_or(0) }
}

/// The queue the pictures and the sounds come on; let go with this.
struct Queue(*mut AnyObject);

impl Drop for Queue {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { dispatch_release(self.0) };
        }
    }
}

/// How a recording hears its microphone (the one chosen as it began: its uniqueID and name), to
/// open it again when it went (`Rec::hear`).
struct Mic {
    id: String,
    name: String,
    /// The stream's configuration, where the microphone comes from the stream (macOS 15 and
    /// later); else a session of its own (`Shared::mic_session`) gives its packets on `queue`.
    in_stream: Option<Retained<AnyObject>>,
    queue: Queue,
}

struct Rec {
    shared: Arc<Mutex<Shared>>,
    stream: Retained<AnyObject>,
    sink: Retained<Sink>,
    mic: Option<Mic>,
    path: PathBuf,
    frame: Option<Surface>,
    pill: Surface,
    started: Instant,
    scale: f32,
    hover: Option<Button>,
    /// How lit Pause and Stop are with the pointer on them (0 to 1: 90 ms in, 120 ms out), the
    /// button held down (firmer until let go), how far the Pause/Play glyphs have crossed over
    /// after a pause or a resume (`recpill::GLYPH_S`), and when the look was last eased. As on
    /// Windows (win/rec.rs `ease`).
    hot: [f32; 4],
    /// The level bars of each sound, eased: up at once, down gently (as a level meter's).
    bars: [f32; 2],
    press: crate::ui::anim::Press<Button>,
    swap: f32,
    eased: Instant,
    /// The look is still moving: frames come (`Timer::RecFrame`).
    easing: bool,
    stopping: bool,
    /// The room its drive has left (`tick`).
    room: crate::steady::Room,
    /// Begun by a countdown: where it came from, and the overlay comes back over that area
    /// once the recording is saved (`come_back`).
    again: Option<super::overlay::Again>,
    /// The area recorded (x, y, w, h in points): the recording's card flies in from there, as
    /// on Windows.
    area: [f64; 4],
    /// Where the control stands (points, its window's top left corner).
    pos: (f64, f64),
    /// Started at the end of a countdown: the control flows out of the countdown's shape, from
    /// its place to its own, while the red frame draws itself round the area.
    intro: Option<Intro>,
    /// Held locked while recording: the installer of another copy sees it and leaves this one
    /// running (see `recording_elsewhere`).
    _busy: Option<std::fs::File>,
}

/// The file a recording Skyshot keeps locked.
fn busy_path() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/Skyshot/recording.lock")
}

/// The busy file, locked: by a recording before it starts, and by an installer before it asks
/// the copy in Applications to quit, so that the two never meet. Err when another process
/// holds it; Ok(None) when the file cannot be used at all (then nothing is guarded).
pub fn claim_busy() -> Result<Option<std::fs::File>, ()> {
    let p = busy_path();
    let Some(dir) = p.parent() else { return Ok(None) };
    let _ = std::fs::create_dir_all(dir);
    let Ok(f) = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(p) else { return Ok(None) };
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Err(()),
        Err(_) => Ok(None),
    }
}

/// A file whose name begins with a dot is hidden on a Mac.
pub fn set_hidden(_path: &std::path::Path, _hidden: bool) {}

/// Moves the file `from` to `to`, and never over one that is there.
pub fn move_new(from: &std::path::Path, to: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
    }
    const EXCL: u32 = 4;
    let [Ok(a), Ok(b)] = [from, to].map(|p| std::ffi::CString::new(p.as_os_str().as_bytes())) else { return false };
    if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), EXCL) } == 0 {
        return true;
    }
    if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Unsupported {
        return false;
    }
    // Some network volumes lack RENAME_EXCL. Linking also fails if the name is taken.
    match std::fs::hard_link(from, to) {
        Ok(()) => {
            let _ = std::fs::remove_file(from);
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
        // A memory stick (exFAT, FAT) has no links either.
        Err(_) => move_over_own(from, to),
    }
}

/// The name is taken by an empty file made here, and only that file is moved over: one that
/// took its place meanwhile, or that somebody wrote into, stays.
fn move_over_own(from: &std::path::Path, to: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(held) = std::fs::OpenOptions::new().write(true).create_new(true).open(to) else { return false };
    let own = || {
        let id = |m: std::fs::Metadata| (m.dev(), m.ino(), m.len());
        let now = std::fs::symlink_metadata(to).ok().map(id);
        now.is_some_and(|n| n.2 == 0) && now == held.metadata().ok().map(id)
    };
    if own() && std::fs::rename(from, to).is_ok() {
        return true;
    }
    if own() {
        let _ = std::fs::remove_file(to);
    }
    false
}

/// `SKYSHOT_TEST_VOLUME=folder` tries it on another disk, such as an exFAT image.
#[test]
fn a_disk_without_links_still_gives_a_finished_file_its_name() {
    let base = std::env::var_os("SKYSHOT_TEST_VOLUME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("skyshot-move-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (part, to) = (dir.join("a.part"), dir.join("Recording 1.mp4"));
    for moves in [move_new, move_over_own] {
        std::fs::write(&part, b"film").unwrap();
        assert!(moves(&part, &to));
        assert_eq!((std::fs::read(&to).unwrap(), part.exists()), (b"film".to_vec(), false));
        // (a name that is taken, by an empty file too, is left alone)
        for other in [&b"other"[..], b""] {
            std::fs::write(&part, b"film").unwrap();
            std::fs::write(&to, other).unwrap();
            assert!(!moves(&part, &to));
            assert_eq!((std::fs::read(&to).unwrap(), std::fs::read(&part).unwrap()), (other.to_vec(), b"film".to_vec()));
        }
        std::fs::remove_file(&to).unwrap();
        // (nothing to move leaves no empty file under the name)
        std::fs::remove_file(&part).unwrap();
        assert!(!moves(&part, &to) && !to.exists());
        // An automatic picture goes the same way.
        assert!(crate::config::write_whole(&to, b"picture", false));
        assert!(!crate::config::write_whole(&to, b"later", false));
        assert_eq!(std::fs::read(&to).unwrap(), b"picture");
        std::fs::remove_file(&to).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Whether the program `pid`, which wrote `_part`, still runs.
pub fn at_work(_part: &std::path::Path, pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    // (signal 0 only asks; a program of somebody else's cannot be asked, and is there)
    pid <= i32::MAX as u32 && (unsafe { kill(pid as i32, 0) } == 0 || std::io::Error::last_os_error().kind() == std::io::ErrorKind::PermissionDenied)
}

/// The recordings a sudden end left waiting, to be said (`found`): where each is, and whether
/// it plays.
static FOUND: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());

/// At the start: the recordings whose save dialog was still up when Skyshot ended suddenly are
/// put back under their names and said, once, and half written trims go (looked for on a thread
/// of its own: the folder may be on a slow drive).
pub fn find_waiting() {
    std::thread::spawn(|| {
        let Ok(dir) = output::videos_place() else { return };
        crate::trim::sweep(&dir);
        let films = output::put_waiting_back(&dir, super::trim::plays);
        if !films.is_empty() {
            *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = films;
            super::rec_found();
        }
    });
}

/// Says what was found, and where.
pub fn found() {
    let films = std::mem::take(&mut *FOUND.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some((title, line)) = crate::steady::found_note(&films) {
        crate::notify(&title, &line);
    }
}

/// Whether some Skyshot (another copy) is recording right now.
pub fn recording_elsewhere() -> bool {
    let Ok(f) = std::fs::OpenOptions::new().write(true).open(busy_path()) else { return false };
    matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

const REC: crate::ui::lit::Control<Rec> = crate::ui::lit::Control(&CURRENT);
thread_local! {
    static CURRENT: crate::ui::lit::Window<Rec> = const { crate::ui::lit::Window::empty() };
    static LEAVING: RefCell<Option<Leaving>> = const { RefCell::new(None) };
}

/// Less motion: macOS's Reduce motion (or the shared switch).
fn reduced() -> bool {
    crate::ui::anim::reduced() || super::settings::reduce_motion()
}

pub fn active() -> bool {
    REC.with(|r| r.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// The display of a screen and Skyshot itself, as ScreenCaptureKit knows them.
fn shareable(screen: &Screen) -> Option<(Retained<AnyObject>, Vec<Retained<AnyObject>>)> {
    let (tx, rx) = mpsc::channel::<Option<Obj>>();
    let done = RcBlock::new(move |content: *mut AnyObject, _err: *mut AnyObject| {
        let _ = tx.send(unsafe { Retained::retain(content) }.map(Obj));
    });
    unsafe {
        let _: () = msg_send![class!(SCShareableContent), getShareableContentExcludingDesktopWindows: false, onScreenWindowsOnly: true, completionHandler: &*done];
    }
    let content = rx.recv_timeout(Duration::from_secs(3)).ok()??.0;
    unsafe {
        let displays: Retained<NSArray<AnyObject>> = msg_send![&*content, displays];
        let apps: Retained<NSArray<AnyObject>> = msg_send![&*content, applications];
        let display = displays.iter().find(|d| {
            let id: u32 = msg_send![&**d, displayID];
            id == screen.id
        })?;
        let me = std::process::id() as i32;
        let own = apps
            .iter()
            .filter(|a| {
                let pid: i32 = msg_send![&**a, processID];
                pid == me
            })
            .collect();
        Some((display, own))
    }
}

/// Use the screen’s sRGB transfer curve with BT.709 primaries and matrix.
/// Otherwise a player can guess the matrix from the dimensions and change the colours.
unsafe fn colours() -> Retained<AnyObject> {
    let c: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
    for (key, v) in [(AVVideoColorPrimariesKey, "ITU_R_709_2"), (AVVideoTransferFunctionKey, "IEC_sRGB"), (AVVideoYCbCrMatrixKey, "ITU_R_709_2")] {
        let _: () = msg_send![&*c, setObject: &*NSString::from_str(v), forKey: key];
    }
    c
}

/// The writer of the MP4, with its input and the adaptor frames are handed to.
unsafe fn mp4_writer(path: &std::path::Path, w: i32, h: i32, sound: bool) -> Option<(Obj, Obj, Obj, Option<Obj>)> {
    let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*NSString::from_str(&path.to_string_lossy())];
    let kind = NSString::from_str("public.mpeg-4");
    let writer: Option<Retained<AnyObject>> = msg_send![class!(AVAssetWriter), assetWriterWithURL: &*url, fileType: &*kind, error: std::ptr::null_mut::<*mut AnyObject>()];
    let writer = writer?;
    let num = |v: i64| -> Retained<AnyObject> { msg_send![class!(NSNumber), numberWithLongLong: v] };
    let bitrate = crate::filmsize::bits(w, h, crate::config::get().rec_quality) as i64;
    let props: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
    let _: () = msg_send![&*props, setObject: &*num(bitrate), forKey: AVVideoAverageBitRateKey];
    // (a key frame at least every second: a recording can then be trimmed, without being
    // encoded again, to within a second; see mac/trim.rs)
    let _: () = msg_send![&*props, setObject: &*num(FPS as i64), forKey: AVVideoMaxKeyFrameIntervalKey];
    let one: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble: 1.0f64];
    let _: () = msg_send![&*props, setObject: &*one, forKey: AVVideoMaxKeyFrameIntervalDurationKey];
    let settings: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
    let _: () = msg_send![&*settings, setObject: &*NSString::from_str("avc1"), forKey: AVVideoCodecKey];
    let _: () = msg_send![&*settings, setObject: &*num(w as i64), forKey: AVVideoWidthKey];
    let _: () = msg_send![&*settings, setObject: &*num(h as i64), forKey: AVVideoHeightKey];
    let _: () = msg_send![&*settings, setObject: &*props, forKey: AVVideoCompressionPropertiesKey];
    let _: () = msg_send![&*settings, setObject: &*colours(), forKey: AVVideoColorPropertiesKey];
    let media = NSString::from_str("vide");
    let input: Retained<AnyObject> = msg_send![class!(AVAssetWriterInput), assetWriterInputWithMediaType: &*media, outputSettings: &*settings];
    let _: () = msg_send![&*input, setExpectsMediaDataInRealTime: true];
    let adaptor: Retained<AnyObject> =
        msg_send![class!(AVAssetWriterInputPixelBufferAdaptor), assetWriterInputPixelBufferAdaptorWithAssetWriterInput: &*input, sourcePixelBufferAttributes: std::ptr::null::<AnyObject>()];
    let can: bool = msg_send![&*writer, canAddInput: &*input];
    if !can {
        return None;
    }
    let _: () = msg_send![&*writer, addInput: &*input];
    // The sound, as on Windows: AAC, 48 kHz, two channels, 192 kbit/s.
    let snd = if sound {
        let settings: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
        let num32 = |v: u32| -> Retained<AnyObject> { msg_send![class!(NSNumber), numberWithUnsignedInt: v] };
        let _: () = msg_send![&*settings, setObject: &*num32(u32::from_be_bytes(*b"aac ")), forKey: &*NSString::from_str("AVFormatIDKey")];
        let rate: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble: audio::RATE as f64];
        let _: () = msg_send![&*settings, setObject: &*rate, forKey: &*NSString::from_str("AVSampleRateKey")];
        let _: () = msg_send![&*settings, setObject: &*num(audio::CHANNELS as i64), forKey: &*NSString::from_str("AVNumberOfChannelsKey")];
        let _: () = msg_send![&*settings, setObject: &*num(crate::filmsize::SOUND_BITS as i64), forKey: &*NSString::from_str("AVEncoderBitRateKey")];
        let media = NSString::from_str("soun");
        let a: Retained<AnyObject> = msg_send![class!(AVAssetWriterInput), assetWriterInputWithMediaType: &*media, outputSettings: &*settings];
        let _: () = msg_send![&*a, setExpectsMediaDataInRealTime: true];
        let can: bool = msg_send![&*writer, canAddInput: &*a];
        if can {
            let _: () = msg_send![&*writer, addInput: &*a];
            Some(Obj(a))
        } else {
            None
        }
    } else {
        None
    };
    let started: bool = msg_send![&*writer, startWriting];
    if !started {
        return None;
    }
    let _: () = msg_send![&*writer, startSessionAtSourceTime: CMTime::millis(0)];
    Some((Obj(writer), Obj(input), Obj(adaptor), snd))
}

/// Starts recording the rectangle (points on the screen), as an MP4 or as an animated GIF.
pub fn start(x: f64, y: f64, w: f64, h: f64, scale: f64, gif: bool) {
    start_from(x, y, w, h, scale, gif, None)
}

/// Starts recording the area (points on the screen). At the end of a countdown (`from`: its
/// shape as it stood at zero, and its middle in points) the recording starts at once all the
/// same, and what shows of it arrives from the countdown: the control flows out of the shape
/// and travels to its place, and the frame draws itself round the area. Neither is in the
/// recording. As on Windows (win/rec.rs `start_from`).
pub fn start_from(x: f64, y: f64, w: f64, h: f64, _scale: f64, gif: bool, from: Option<(Handoff, (f64, f64))>) {
    if active() {
        return;
    }
    // (a control still on its way out of the last recording goes at once)
    leave_now();
    let all = capture::screens();
    let boxes: Vec<_> = all.iter().map(|s| [s.x, s.y, s.w, s.h]).collect();
    let Some((n, [x, y, w, h], cut)) = crate::steady::on_one_screen([x, y, w, h], &boxes) else { return };
    let screen = all[n];
    let k = screen.scale;
    // The film has the screen's own pixels; a GIF has one pixel to the point, or it gets huge.
    let fk = if gif { 1.0 } else { k };
    let (fw, fh) = (((w * fk).round() as i32) & !1, ((h * fk).round() as i32) & !1);
    if w < 32.0 || h < 32.0 || fw < 32 || fh < 32 {
        crate::notify("Skyshot", "That area is too small to record.");
        return;
    }
    // (the lock first: an installer that holds it is about to replace this copy)
    let Ok(busy) = claim_busy() else {
        crate::notify("Skyshot is being updated", "Record again once the new version has started.");
        return;
    };
    let Some((display, own)) = shareable(&screen) else {
        crate::sound::play(crate::sound::Sound::Error);
        crate::notify("Skyshot", "The recording could not be started.");
        return;
    };
    if cut {
        crate::notify("Recording one screen", "Your selection crosses screens. Only the larger part will be recorded.");
    }
    let path = output::begin_film(if gif { "gif" } else { "mp4" });
    // (sound only in a film; a GIF has none)
    let cfg_now = crate::config::get();
    let (with_system, with_mic) = (!gif && cfg_now.rec_sound, !gif && cfg_now.rec_mic);
    // (in case it was turned on where nothing asked: macOS asks once; until it is answered, the
    // film has the computer's sound only)
    if with_mic {
        super::audio::ask_microphone();
    }
    // (the control shows a button for each sound the film has; a GIF has none)
    // (from the stream on macOS 15 and later, from a session of its own on 14: mic.rs)
    let mic_ok = with_mic;
    let mic_in_stream = with_mic && super::mic::from_stream();
    // (the microphone chosen in Settings, by its uniqueID; empty: the default one, also when the
    // chosen one is not connected)
    let mic_id = if with_mic { super::mic::chosen_id(&cfg_now.rec_mic_id, &cfg_now.rec_mic_name) } else { String::new() };
    SOUNDS.reset([with_system, mic_ok]);
    let mut shared = Shared { writer: None, input: None, adaptor: None, gif: None, t0: None, held: Duration::ZERO, pause_at: None, gif_due: -1.0, gif_early: None, missed: None, refused: None, frames: 0, failed: false, stopped: None, done: false, t0_host: None, shift: [0.0; 2], mic_session: None, pauses: Vec::new(), pause_host: None, last_at: -1.0, sound: None, asked: [false; 2], packets: [0; 2], mic_watch: Default::default(), mic_peak: 0.0, sound_lost: false };
    if gif {
        let enc = std::fs::File::create_new(&path).ok().and_then(|f| crate::gifenc::Recorder::new(std::io::BufWriter::new(f), fw as u16, fh as u16));
        let Some(enc) = enc else {
            crate::sound::play(crate::sound::Sound::Error);
            crate::notify("Skyshot", "The recording could not be saved.");
            return;
        };
        shared.gif = Some(enc);
    } else {
        // AVAssetWriter refuses an existing file.
        let Some((writer, input, adaptor, snd)) = (unsafe { mp4_writer(&path, fw, fh, with_system || with_mic) }) else {
            crate::sound::play(crate::sound::Sound::Error);
            crate::notify("Skyshot", "The recording could not be saved.");
            return;
        };
        shared.writer = Some(writer);
        shared.input = Some(input);
        shared.adaptor = Some(adaptor);
        shared.sound = snd.map(|input| Sound { input, mix: audio::Mix::default(), next: [None; 2] });
        shared.asked = [with_system, mic_ok];
        // (sound was asked for and the film cannot have it: said once it is saved)
        shared.sound_lost = (with_system || mic_ok) && shared.sound.is_none();
    }
    let shared = Arc::new(Mutex::new(shared));

    let (stream, sink, mic) = unsafe {
        // (`SKYSHOT_REC_OWN`, for the sound test: Skyshot's own windows and sound are filmed too)
        let own_too = super::test_env("SKYSHOT_REC_OWN").is_some();
        let apps = if own_too { NSArray::new() } else { NSArray::from_retained_slice(&own) };
        let none: Retained<NSArray<AnyObject>> = NSArray::new();
        let filter: Allocated<AnyObject> = msg_send![class!(SCContentFilter), alloc];
        let filter: Retained<AnyObject> = msg_send![filter, initWithDisplay: &*display, excludingApplications: &*apps, exceptingWindows: &*none];
        let cfg: Retained<AnyObject> = msg_send![class!(SCStreamConfiguration), new];
        // (the part of the display to film, in points from the display's own corner)
        let src = NSRect::new(NSPoint::new(x - screen.x, y - screen.y), NSSize::new(fw as f64 / fk, fh as f64 / fk));
        let _: () = msg_send![&*cfg, setSourceRect: src];
        let _: () = msg_send![&*cfg, setWidth: fw as usize];
        let _: () = msg_send![&*cfg, setHeight: fh as usize];
        let _: () = msg_send![&*cfg, setMinimumFrameInterval: CMTime { value: 1, timescale: FPS, flags: 1, epoch: 0 }];
        let _: () = msg_send![&*cfg, setPixelFormat: u32::from_be_bytes(*b"BGRA")];
        let _: () = msg_send![&*cfg, setShowsCursor: true];
        let _: () = msg_send![&*cfg, setQueueDepth: 5isize];
        let _: () = msg_send![&*cfg, setColorSpaceName: kCGColorSpaceSRGB as *const CFString];
        // What the computer plays (not Skyshot's own sounds), and the microphone.
        if with_system {
            let _: () = msg_send![&*cfg, setCapturesAudio: true];
            let _: () = msg_send![&*cfg, setSampleRate: audio::RATE as isize];
            let _: () = msg_send![&*cfg, setChannelCount: audio::CHANNELS as isize];
            let _: () = msg_send![&*cfg, setExcludesCurrentProcessAudio: !own_too];
        }
        let mic = mic_in_stream;
        if mic {
            let _: () = msg_send![&*cfg, setCaptureMicrophone: true];
            super::mic::of_stream(&cfg, &mic_id);
        }
        // (the class says it is a stream output and a stream delegate, for a stream that asks)
        for name in [c"SCStreamOutput", c"SCStreamDelegate", c"AVCaptureAudioDataOutputSampleBufferDelegate"] {
            if let Some(p) = AnyProtocol::get(name) {
                objc2::ffi::class_addProtocol(Sink::class() as *const _ as *mut _, p);
            }
        }
        let sink = Sink::alloc().set_ivars(SinkIvars { shared: shared.clone() });
        let sink: Retained<Sink> = msg_send![super(sink), init];
        // (the sink also hears when the stream stops by itself: see `tick`)
        let stream: Allocated<AnyObject> = msg_send![class!(SCStream), alloc];
        let stream: Retained<AnyObject> = msg_send![stream, initWithFilter: &*filter, configuration: &*cfg, delegate: &*sink];
        let kept = Queue(dispatch_queue_create(c"skyshot.frames".as_ptr(), std::ptr::null()));
        let queue = kept.0;
        let mut added: bool = msg_send![&*stream, addStreamOutput: &*sink, type: 0isize, sampleHandlerQueue: queue, error: std::ptr::null_mut::<*mut AnyObject>()];
        // (the sound on the same queue as the frames: one lock, one clock)
        for (on, kind) in [(with_system, 1isize), (mic, 2isize)] {
            if on && added {
                added = msg_send![&*stream, addStreamOutput: &*sink, type: kind, sampleHandlerQueue: queue, error: std::ptr::null_mut::<*mut AnyObject>()];
            }
        }
        // (the microphone where the stream cannot hear it, on the same queue)
        if added && with_mic && !mic {
            match super::mic::open(&sink, queue, &mic_id) {
                Some(session) => {
                    if let Ok(mut s) = shared.lock() {
                        s.mic_session = Some(Obj(session.clone()));
                    }
                    super::mic::run(session, true);
                }
                None => super::log("recording: the microphone's own session could not be opened"),
            }
        }
        // (the stream and the session keep the queue as long as they need it; the recording
        // keeps it only to open its microphone again)
        let mic = with_mic.then(|| Mic { id: cfg_now.rec_mic_id.clone(), name: cfg_now.rec_mic_name.clone(), in_stream: mic.then(|| cfg.clone()), queue: kept });
        if !added {
            crate::sound::play(crate::sound::Sound::Error);
            crate::notify("Skyshot", "The recording could not be started.");
            let _ = std::fs::remove_file(&path);
            return;
        }
        let failed = shared.clone();
        let began = RcBlock::new(move |err: *mut AnyObject| {
            if !err.is_null() {
                if let Ok(mut s) = failed.lock() {
                    s.stopped = Some(code_of(err));
                }
            }
        });
        let _: () = msg_send![&*stream, startCaptureWithCompletionHandler: &*began];
        (stream, sink, mic)
    };

    // (what comes when the screen sends no more pictures: one that waited for its place on the
    // film, and a GIF's last one)
    let late = shared.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs_f64(1.0 / FPS as f64));
        let Ok(mut s) = late.lock() else { return };
        if s.done || s.failed || s.stopped.is_some() {
            return;
        }
        objc2::rc::autoreleasepool(|_| unsafe {
            s.missing();
            s.overdue(false);
        });
    });

    // A red frame just outside the recorded area; the mouse goes through it.
    let s = k as f32;
    let g = 4.0;
    let arriving = from.is_some();
    let frame = Surface::new(Kind::Frame, x - g, y - g, w + 2.0 * g, h + 2.0 * g, k, LEVEL_FLOAT, false, false).map(|mut f| {
        let (lw, lh) = (f.w, f.h);
        // (arriving from a countdown it draws itself: `intro_frame`)
        if !arriving {
            recpill::render_frame(&mut f.buf, lw, lh, (g * k).round() as i32, (w * k).round() as i32, (h * k).round() as i32, s);
        }
        f.click_through();
        if !super::filmed() {
            f.hide_from_capture();
        }
        f.show(false);
        f
    });

    // The stop control: under the area, or above it, or inside it at the bottom.
    // (longer by a button for each sound the film has: `SOUNDS.reset` at its start)
    let (ww, wh) = ((recpill::pill_w() + 2.0 * PM) as f64, (PH + 2.0 * PM) as f64);
    let px = (x + w / 2.0 - ww / 2.0).min(screen.x + screen.w - ww).max(screen.x);
    let mut py = y + h;
    if py + wh > screen.y + screen.h {
        py = y - wh;
        if py < screen.y {
            py = y + h - wh;
        }
    }
    let Some(pill) = Surface::new(Kind::Pill, px, py, ww, wh, k, LEVEL_FLOAT, false, false) else {
        // (no control to stop it with: the stream stops and its own file goes)
        if let Ok(mut s) = shared.lock() {
            s.done = true;
            s.end_mic();
        }
        unsafe {
            let _: () = msg_send![&*stream, stopCaptureWithCompletionHandler: std::ptr::null::<AnyObject>()];
        }
        if let Some(f) = &frame {
            f.close();
        }
        let _ = std::fs::remove_file(&path);
        crate::sound::play(crate::sound::Sound::Error);
        crate::notify("Skyshot", "The recording could not be started.");
        return;
    };
    if !super::filmed() {
        pill.hide_from_capture();
    }
    let intro = from.map(|(from, at)| Intro { t0: Instant::now(), from, at, start: count::box_near(x as f32, y as f32, w as f32, h as f32, at.0 as f32, at.1 as f32) });
    let mut rec = Rec { shared, stream, sink, mic, path, frame, pill, started: Instant::now(), scale: s, hover: None, hot: [0.0; 4], bars: [0.0; 2], press: crate::ui::anim::Press::new(), swap: 1.0, eased: Instant::now(), easing: false, stopping: false, room: Default::default(), again: None, area: [x, y, w, h], pos: (px, py), intro, _busy: busy };
    if arriving {
        rec.intro_frame();
    } else {
        rec.render();
    }
    rec.pill.show(false);
    REC.with(|c| *c.borrow_mut() = Some(rec));
    crate::sound::play(crate::sound::Sound::RecordStart);
    super::start_timer(super::Timer::Rec, 0.25);
    if arriving {
        super::start_timer(super::Timer::RecFrame, 1.0 / 60.0);
    }
}

/// The frames of the control's way in (from a countdown) and of its way out.
pub fn frame() {
    let arriving = REC.with(|c| !recpill::arrived(c, Rec::intro_frame));
    // (the buttons' light and the glyphs easing)
    let easing = REC.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut g| {
                g.as_mut().map(|r| {
                    if r.easing {
                        r.render();
                    }
                    r.easing
                })
            })
            .unwrap_or(false)
    });
    let leaving = leave_frame();
    if !arriving && !leaving && !easing {
        super::stop_timer(super::Timer::RecFrame);
    }
}

/// A control still on its way out goes at once (another recording begins). The overlay it
/// was to bring back comes now.
fn leave_now() {
    if let Some(l) = LEAVING.with(|l| l.borrow_mut().take()) {
        l.pill.close();
        if let Some(a) = l.back {
            super::later(0.1, move || super::overlay::open_again(a));
        }
    }
}

/// One frame of the control's way out; true while it is still leaving.
fn leave_frame() -> bool {
    let done = LEAVING.with(|l| {
        let Ok(mut g) = l.try_borrow_mut() else { return false };
        let Some(lv) = g.as_mut() else { return false };
        let k = lv.t0.elapsed().as_secs_f32() / LEAVE;
        if k >= 1.0 {
            return true;
        }
        let (lw, lh, s) = (lv.pill.w, lv.pill.h, lv.scale);
        let alpha = if reduced() {
            // (less motion: the control as it stood, only fading)
            recpill::render(&mut lv.pill.buf, lw, lh, s, 0, false, false, true, None);
            ((1.0 - k) * 255.0) as u8
        } else {
            count::pill_leave(&mut lv.pill.buf, lw, lh, s, k, false)
        };
        lv.pill.invalidate(None);
        lv.pill.set_alpha(alpha);
        false
    });
    if done {
        leave_now();
        return false;
    }
    LEAVING.with(|l| l.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// The recording that runs was begun by a countdown (overlay.rs `count_frame`): once it is
/// saved, the overlay comes back over the same area, with the same menu.
pub fn come_back(a: super::overlay::Again) {
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                r.again = Some(a);
            }
        }
    });
}

/// For the live test: the recording's frame and its control, each as (its window's sharing
/// type, 0 being none; whether Skyshot's own captures leave it out). None while nothing is
/// recorded; the frame is None when it could not be made.
pub fn test_windows() -> Option<(Option<(usize, bool)>, (usize, bool))> {
    REC.with(|c| {
        let g = c.try_borrow().ok()?;
        let r = g.as_ref()?;
        let of = |s: &Surface| -> (usize, bool) {
            let sharing: usize = unsafe { msg_send![&*s.win, sharingType] };
            (sharing, capture::kept_out_of_captures(s.number() as u32))
        };
        Some((r.frame.as_ref().map(of), of(&r.pill)))
    })
}

/// Asks the recording to finish; `finished` follows once the file is written.
pub fn stop() {
    if REC.when_busy(stop) {
        return;
    }
    REC.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return };
        let Some(r) = g.as_mut() else { return };
        if r.stopping {
            return;
        }
        r.stopping = true;
        r.render();
        let shared = r.shared.clone();
        if let Ok(mut s) = shared.lock() {
            s.end_mic();
        }
        // Once the stream has stopped, the film is closed (on the stream's side), and the main
        // thread hears how it went.
        // (a stream that ended by itself, or never began, has nothing to stop, and need not
        // answer: the film is closed here, on a thread of its own as the end of the sound waits
        // for room)
        let path = r.path.clone();
        if shared.lock().is_ok_and(|s| s.stopped.is_some()) {
            unsafe {
                let _: () = msg_send![&*r.stream, stopCaptureWithCompletionHandler: std::ptr::null::<AnyObject>()];
            }
            std::thread::spawn(move || close_film(&shared, &path));
            return;
        }
        let stopped = RcBlock::new(move |_err: *mut AnyObject| close_film(&shared, &path));
        unsafe {
            let _: () = msg_send![&*r.stream, stopCaptureWithCompletionHandler: &*stopped];
        }
    });
}

/// The stream gives nothing more: the film is closed, and the main thread hears how it went
/// (`steady::ended`: whatever ended it, a film that plays is kept).
fn close_film(shared: &Arc<Mutex<Shared>>, path: &std::path::Path) {
    use crate::steady::{empty_film, ended, Outcome, Why};
    let Ok(mut s) = shared.lock() else { return super::rec_done(Outcome::Unsure, Why::Broke) };
    unsafe { s.missing() };
    // (once only: the stream may end by itself just as it is asked to)
    if std::mem::replace(&mut s.done, true) {
        return;
    }
    // Include the last pending picture in both the frame count and the write result.
    unsafe { s.overdue(true) };
    let (frames, stopped, failed) = (s.frames, s.stopped, s.failed);
    let path = path.to_path_buf();
    let over = move |written: bool| {
        let low = crate::steady::low_space(free_space(&path));
        let flush = if written && !crate::trim::is_gif(&path) {
            crate::steady::sync_film(&path, || !low && super::trim::plays(&path))
        } else { Ok(()) };
        let written = written && flush.is_ok();
        let full = low || flush.is_err_and(|e| e.kind() == std::io::ErrorKind::StorageFull);
        let (left, why) = ended(frames, written, || super::trim::plays(&path), || empty_film(&path), stopped, failed, full);
        super::log(&format!("recording: over, {frames} pictures, written {written}, stopped by itself {stopped:?}, failed {failed}: {left:?}, {why:?}"));
        super::rec_done(left, why);
    };
    if let Some(g) = s.gif.take() {
        // (the last frame shows to the end of the film; the end of the file written out
        // and on the disk, or it is not saved)
        let end = s.film_now().max(s.last_at + GIF_SHORTEST);
        let written = g.finish(Duration::from_secs_f64(end)).and_then(|w| w.into_inner().ok()).map(|f| f.sync_all().is_ok()).unwrap_or(false);
        return over(written);
    }
    // (the sound to the end of the film, silence where nothing more was heard)
    let film = s.film_now().max(s.last_at.max(0.0));
    unsafe {
        s.write_sound((film * audio::RATE as f64).round() as i64, true);
    }
    *SOUNDS.warning() = s.sound_note(film);
    let sound = s.sound.take();
    let (Some(writer), Some(input)) = (s.writer.take(), s.input.take()) else { return over(false) };
    s.adaptor = None;
    let end = CMTime { value: (film * 1_000_000.0).round() as i64, timescale: 1_000_000, flags: 1, epoch: 0 };
    unsafe {
        // (1 is "writing", 2 "completed"; a writer that failed takes no more words: macOS
        // throws at them)
        let status: isize = msg_send![&*writer.0, status];
        if status != 1 {
            return over(false);
        }
        let _: () = msg_send![&*writer.0, endSessionAtSourceTime: end];
        let _: () = msg_send![&*input.0, markAsFinished];
        if let Some(snd) = sound {
            let _: () = msg_send![&*snd.input.0, markAsFinished];
        }
        let keep = Obj(writer.0.clone());
        let written = RcBlock::new(move || {
            // (all of `keep`, not its insides: it is what may go to another thread)
            let keep = &keep;
            let status: isize = msg_send![&*keep.0, status];
            over(status == 2);
        });
        let _: () = msg_send![&*writer.0, finishWritingWithCompletionHandler: &*written];
    }
}

/// How much room the drive a recording is written to has left, if macOS says.
fn free_space(path: &std::path::Path) -> Option<u64> {
    let dir = path.parent()?;
    unsafe {
        let fm: Retained<AnyObject> = msg_send![class!(NSFileManager), defaultManager];
        let all: Option<Retained<AnyObject>> = msg_send![&*fm, attributesOfFileSystemForPath: &*NSString::from_str(&dir.to_string_lossy()), error: std::ptr::null_mut::<*mut AnyObject>()];
        let free: Option<Retained<AnyObject>> = all.and_then(|a| msg_send![&*a, objectForKey: &*NSString::from_str("NSFileSystemFreeSize")]);
        free.map(|n| msg_send![&*n, unsignedLongLongValue])
    }
}

/// For the tests: the note the last recording left, if any.
pub fn test_sound_note() -> Option<(&'static str, &'static str)> {
    *SOUNDS.warning()
}

/// The film is written (or not), and `why` it ended: tidy up and say where the file is.
pub fn finished(left: crate::steady::Outcome, why: crate::steady::Why) {
    if REC.when_busy(move || finished(left, why)) {
        return;
    }
    use crate::steady::Outcome;
    let Some(rec) = REC.with(|c| c.borrow_mut().take()) else { return };
    super::stop_timer(super::Timer::Rec);
    let Rec { frame, pill, scale, mut path, mut again, area, .. } = rec;
    if let Some(f) = &frame {
        f.close();
    }
    // The control leaves as the card comes in: it shrinks a little into its own middle and
    // fades (with less motion it only fades). As on Windows (win/rec.rs `finish`).
    leave_now();
    LEAVING.with(|l| *l.borrow_mut() = Some(Leaving { pill, scale, t0: Instant::now(), back: None }));
    super::start_timer(super::Timer::RecFrame, 1.0 / 60.0);
    let sound = SOUNDS.warning().take();
    if left == Outcome::Plays {
        match output::ask_where_recording(std::mem::take(&mut path)) {
            Some(path) => {
                crate::config::count(crate::config::Counted::Recording);
                crate::sound::play(crate::sound::Sound::RecordStop);
                // (its card in the corner: its first picture, Trim, its folder, flying in from
                // the area recorded)
                super::fly::fly_from(area);
                super::thumb::show_film(output::recording_title(crate::ui::thumb::film_title(why)), &path);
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
        let (title, line) = crate::steady::ended_note(why, false).unwrap_or(("Skyshot", "The recording could not be saved."));
        crate::notify(title, line);
    }
    // Begun by a countdown: the overlay comes back over its area, on a fresh picture taken
    // once the control has left and the frame is off the screen (a moment for the window
    // server to show the screen without them: `leave_now`).
    if let Some(a) = recpill::selection_after(again.take(), why) {
        LEAVING.with(|l| match l.borrow_mut().as_mut() {
            Some(lv) => lv.back = Some(a),
            None => super::later(0.15, move || super::overlay::open_again(a)),
        });
    }
}

/// For the live test: as if macOS ended the stream by itself, with this error.
pub fn test_stream_ends(code: isize) {
    REC.with(|c| {
        if let Some(r) = c.borrow().as_ref() {
            if let Ok(mut s) = r.shared.lock() {
                s.stopped = Some(code);
            }
        }
    });
}

/// A moment of the host clock (s) in 100 ns.
fn units(secs: f64) -> u64 {
    (secs.max(0.0) * 1e7).round() as u64
}

/// Mutes sound `i`, or brings it back, from now on.
fn mute(i: u8) {
    SOUNDS.toggle_mute(i as usize, units(audio::host_now()));
}

/// For the live tests: as if sound `i`'s button on the control was clicked.
pub fn test_click_sound(i: u8) {
    mute(i);
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                r.render();
            }
        }
    });
}

/// For the live tests: the control's window (points: x, y, w, h) and its bars now.
pub fn test_pill() -> Option<([f64; 4], [f32; 2])> {
    REC.with(|c| c.borrow().as_ref().map(|r| (super::fly::frame_of(&r.pill), r.bars)))
}

/// Pauses the recording, or carries on with it. The paused time is left out of the file.
pub fn toggle_pause() {
    if REC.when_busy(toggle_pause) {
        return;
    }
    REC.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return };
        let Some(r) = g.as_mut() else { return };
        if r.stopping {
            return;
        }
        if let Ok(mut s) = r.shared.lock() {
            s.turn();
        }
        // (the state and the clock change at once; only the glyph crosses over)
        r.swap = if crate::ui::anim::reduced() { 1.0 } else { 1.0 - r.swap };
        r.render();
    });
}

impl Rec {
    /// Closes the microphone, or opens it again: the one chosen, or the default one when that
    /// went meanwhile. The moments of its packets place them on the film as before.
    fn hear(&self, on: bool) {
        let Some(m) = &self.mic else { return };
        let id = if on { super::mic::chosen_id(&m.id, &m.name) } else { String::new() };
        if let Some(cfg) = &m.in_stream {
            super::mic::turn_in_stream(&self.stream, cfg, on.then_some(&*id));
            return;
        }
        let session = if on { unsafe { super::mic::open(&self.sink, m.queue.0, &id) } } else { None };
        if on && session.is_none() {
            super::log("recording: the microphone could not be opened again");
        }
        let Ok(mut s) = self.shared.lock() else { return };
        s.end_mic();
        if let Some(session) = session {
            // (another session's clock: what the last one was moved by is not for it)
            s.shift[1] = 0.0;
            s.mic_session = Some(Obj(session.clone()));
            super::mic::run(session, true);
        }
    }
}

/// The clock of the control. A recording whose writer or stream failed is not left running
/// with its clock going: it stops at once and says so (`finished`), and so does one whose drive
/// is nearly full, while there is room to finish it. A microphone that went (unplugged,
/// headphones taken out) gives way to the default one (`steady::MicWatch`).
pub fn tick() {
    let failed = REC.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return false };
        let Some(r) = g.as_mut() else { return false };
        r.render();
        let mic = r.shared.lock().ok().filter(|s| !r.stopping && s.pause_at.is_none()).and_then(|mut s| {
            let film = s.film_now();
            s.mic_watch.turn(film)
        });
        if let Some(on) = mic {
            super::log(&format!("recording: the microphone gives nothing more: {}", if on { "opened anew" } else { "closed" }));
            r.hear(on);
        }
        let full = !r.stopping && r.room.is_gone(|| free_space(&r.path));
        let Ok(mut s) = r.shared.lock() else { return false };
        s.failed |= full;
        !r.stopping && (s.failed || s.stopped.is_some())
    });
    if failed {
        super::log("recording: the writer or the stream failed: stopped");
        stop();
    }
}

pub fn event(kind: Kind, ev: Ev) {
    if let Ev::Draw(dirty) = ev {
        REC.with(|c| {
            if let Ok(g) = c.try_borrow() {
                if let Some(r) = g.as_ref() {
                    match kind {
                        Kind::Frame => {
                            if let Some(f) = &r.frame {
                                f.blit(dirty)
                            }
                        }
                        _ => r.pill.blit(dirty),
                    }
                }
            }
        });
        return;
    }
    if kind != Kind::Pill {
        return;
    }
    let clicked = REC.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return None };
        let r = g.as_mut()?;
        match ev {
            // (the buttons answer only on the control's own height, not in the shadow above or
            // below it: `button_at_xy`, as on Windows; positions count from the top)
            Ev::MouseMove(x, y) => {
                let h = button_at_xy(x, y, r.scale);
                if h != r.hover {
                    r.hover = h;
                    r.render();
                }
                None
            }
            Ev::Exited => {
                if r.hover.take().is_some() {
                    r.render();
                }
                None
            }
            // (held down: that button is firmer until it is let go, wherever the pointer goes
            // meanwhile)
            Ev::MouseDown(x, y) => {
                let b = button_at_xy(x, y, r.scale);
                r.press.down(b.filter(|_| !r.stopping));
                r.render();
                None
            }
            // (let go over the button that was pressed: it is done; over another, or beside
            // them, nothing)
            Ev::MouseUp(x, y) => {
                let at = button_at_xy(x, y, r.scale);
                let held = r.press.held();
                r.press.release();
                r.render();
                crate::ui::lit::clicked(held, at).filter(|_| !r.stopping)
            }
            _ => None,
        }
    });
    match clicked {
        Some(Button::Stop) => stop(),
        Some(Button::Pause) => toggle_pause(),
        // (a sound muted for this recording, or back: silence in the film meanwhile, its bars
        // still moving)
        Some(Button::Sound(i)) => mute(i),
        None => {}
    }
}

impl Rec {
    /// One frame of the way from the countdown into the recording; true once it is over and
    /// the control and the frame stand as they always do. As on Windows (win/rec.rs).
    fn intro_frame(&mut self) -> bool {
        let Some(intro) = self.intro.as_ref() else { return true };
        let t = intro.t0.elapsed().as_secs_f32();
        let (from, at, start) = (intro.from, intro.at, intro.start);
        let reduced = from.reduced || reduced();
        let s = self.scale;
        let k = t / if reduced { INTRO_FADE } else { INTRO };
        let [_, _, w, h] = self.area;
        let g = 4.0;
        if k >= 1.0 || self.stopping {
            self.intro = None;
            if let Some(f) = self.frame.as_mut() {
                let (lw, lh, fk) = (f.w, f.h, f.scale);
                recpill::render_frame(&mut f.buf, lw, lh, (g * fk).round() as i32, (w * fk).round() as i32, (h * fk).round() as i32, s);
                f.set_alpha(255);
                f.invalidate(None);
            }
            let (pw, ph) = (self.pill.w as f64 / self.pill.scale, self.pill.h as f64 / self.pill.scale);
            self.pill.resize(self.pos.0, self.pos.1, pw, ph);
            self.pill.set_alpha(255);
            self.render();
            return true;
        }
        // The control: out of the countdown's shape, from its place to the control's own.
        let (lw, lh) = (self.pill.w, self.pill.h);
        let from = Handoff { reduced, ..from };
        count::pill_morph(&mut self.pill.buf, lw, lh, s, k, &from);
        let e = if reduced { 1.0 } else { crate::ui::anim::ease_in_out(k) as f64 };
        let (pw, ph) = (lw as f64 / self.pill.scale, lh as f64 / self.pill.scale);
        let (fx, fy) = (at.0 - pw / 2.0, at.1 - ph / 2.0);
        let (px, py) = (fx + (self.pos.0 - fx) * e, fy + (self.pos.1 - fy) * e);
        // (on whole pixels, as Windows has it)
        let ks = self.pill.scale;
        self.pill.resize((px * ks).round() / ks, (py * ks).round() / ks, pw, ph);
        self.pill.invalidate(None);
        // The frame: it draws itself round the area from the point nearest the countdown
        // (with less motion it fades in whole).
        if let Some(f) = self.frame.as_mut() {
            let (fw, fh, fk) = (f.w, f.h, f.scale);
            let (run, alpha) = if reduced { (1.0, (k * 255.0) as u8) } else { (crate::ui::anim::ease_out((t / INTRO_FRAME).min(1.0)), 255) };
            let gp = (g * fk).round() as f32;
            let bw = (2.0 * s).round().max(2.0);
            f.buf.fill(0);
            if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(&mut f.buf, fw as u32, fh as u32) {
                count::box_run(&mut pm, gp, gp, (w * fk).round() as f32, (h * fk).round() as f32, bw, crate::draw::RED, 255, start, run);
            }
            f.set_alpha(alpha);
            // (only its edges change: the area inside stays clear)
            let gi = gp as i32 + 1;
            for part in [(0, 0, fw, gi), (0, fh - gi, fw, fh), (0, 0, gi, fh), (fw - gi, 0, fw, fh)] {
                f.invalidate(Some(part));
            }
        }
        false
    }

    fn render(&mut self) {
        // (still arriving from a countdown: that draws it)
        if self.intro.is_some() && !self.stopping {
            return;
        }
        let (lw, lh) = (self.pill.w, self.pill.h);
        // The clock counts recorded time only.
        let (secs, paused) = self.shared.lock().map(|s| (s.now().as_secs(), s.pause_at.is_some())).unwrap_or((0, false));
        let blink = (self.started.elapsed().as_millis() / 500).is_multiple_of(2);
        let (s, stopping) = (self.scale, self.stopping);
        let look = self.ease();
        recpill::render_with(&mut self.pill.buf, lw, lh, s, secs, paused, blink, stopping, look);
        self.pill.invalidate(None);
    }

    /// Eases the glyph and the buttons by the time since the last frame, and keeps frames
    /// coming while any of them moves (as on Windows).
    fn ease(&mut self) -> recpill::Look {
        use crate::ui::anim;
        let dt = self.eased.elapsed().as_secs_f32().min(0.05);
        self.eased = Instant::now();
        let mut moving = anim::approach(&mut self.swap, 1.0, dt, recpill::GLYPH_S);
        for (i, b) in [Button::Pause, Button::Stop, Button::Sound(0), Button::Sound(1)].into_iter().enumerate() {
            let want = if self.hover == Some(b) { 1.0 } else { 0.0 };
            moving |= anim::approach(&mut self.hot[i], want, dt, if want > 0.0 { anim::HOVER_IN } else { anim::HOVER_OUT });
        }
        moving |= self.press.busy();
        // The bars of each sound: up at once with what is heard, down gently. As on Windows
        // (win/rec.rs `ease`).
        for i in 0..2 {
            let heard = SOUNDS.level(i);
            self.bars[i] = if heard > self.bars[i] { self.bars[i] + (heard - self.bars[i]) * (dt * 30.0).min(1.0) } else { (self.bars[i] - dt * 1.8).max(heard) };
        }
        // (while it records sound and runs, the bars move: frames come; with less motion asked
        // for, they stand still at their level, drawn with the clock)
        let paused = self.shared.lock().map(|s| s.pause_at.is_some()).unwrap_or(false);
        moving |= !SOUNDS.shown().is_empty() && !paused && !self.stopping && !anim::reduced();
        if moving && !self.easing {
            super::start_timer(super::Timer::RecFrame, 1.0 / 60.0);
        }
        self.easing = moving;
        let lit = |i: usize, b: Button| anim::lit(self.hot[i], self.press.of(b));
        recpill::Look { swap: self.swap, lit: [lit(0, Button::Pause), lit(1, Button::Stop)], sound_lit: [lit(2, Button::Sound(0)), lit(3, Button::Sound(1))], bars: self.bars, t: self.started.elapsed().as_secs_f32() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_queued_around_the_first_pause_keep_their_own_times() {
        for (first, start, end) in [(9.95, 9.95, 0.1), (10.05, 10.45, 0.0)] {
            let mut s = shared([false; 2], [0; 2], 0.0, false);
            s.turn_at(10.0);
            s.turn_at(10.4);
            unsafe {
                let pic = grey(90);
                s.frame(pic.0 as *mut CVBuffer, Some(first));
                s.frame(pic.0 as *mut CVBuffer, Some(10.45));
            }
            assert_eq!(s.t0_host, Some(start));
            assert_eq!(s.film_at(10.1), None);
            assert!((s.film_at(10.45).unwrap() - end).abs() < 1e-6);
        }
    }

    #[test]
    fn a_refused_picture_survives_a_pause_but_a_paused_picture_waits() {
        let mut s = shared([false; 2], [0; 2], 0.0, false);
        s.turn_at(10.0);
        unsafe {
            s.refused = Some((grey(200), 9.95));
            s.frame(grey(90).0 as *mut CVBuffer, Some(10.05));
            s.missing();
        }
        assert_eq!(s.t0_host, Some(9.95));
        assert!(s.missed.is_some() && s.refused.is_none());
        assert!((s.film_now() - 0.05).abs() < 1e-6);
    }

    fn shared(asked: [bool; 2], packets: [u64; 2], mic_peak: f32, lost: bool) -> Shared {
        Shared { writer: None, input: None, adaptor: None, gif: None, t0: None, held: Duration::ZERO, pause_at: None, gif_due: -1.0, gif_early: None, missed: None, refused: None, frames: 0, failed: false, stopped: None, done: false, t0_host: None, shift: [0.0; 2], mic_session: None, pauses: Vec::new(), pause_host: None, last_at: -1.0, sound: None, asked, packets, mic_watch: Default::default(), mic_peak, sound_lost: lost }
    }

    /// The note after a recording says what Windows says, by the same rules (win/rec.rs).
    #[test]
    fn a_recording_whose_sound_is_missing_says_why_as_on_windows() {
        // (all well: nothing to say, even with a silent computer)
        assert_eq!(shared([true, true], [40, 40], 0.3, false).sound_note(10.0), None);
        assert_eq!(shared([false, false], [0, 0], 0.0, false).sound_note(10.0), None);
        // (the encoder could not take the sound)
        assert_eq!(shared([true, false], [40, 0], 0.0, true).sound_note(10.0), Some(recpill::SOUND_NO_AAC));
        // (a source that gave nothing at all)
        assert_eq!(shared([true, false], [0, 0], 0.0, false).sound_note(10.0), Some(recpill::SOUND_SYSTEM_FAILED));
        assert_eq!(shared([false, true], [0, 0], 0.0, false).sound_note(10.0), Some(recpill::SOUND_MIC_FAILED));
        // (a microphone that gave only silence, in a film long enough to tell)
        assert_eq!(shared([false, true], [0, 300], 0.0001, false).sound_note(10.0), Some(recpill::SOUND_MIC_SILENT));
        assert_eq!(shared([false, true], [0, 50], 0.0001, false).sound_note(2.0), None);
        assert_eq!(shared([false, true], [0, 300], 0.01, false).sound_note(10.0), None);
        assert!(recpill::SOUND_MIC_FAILED.1.contains("System Settings"));
        // (a microphone that went 20 s before the end, with none in its place)
        let mut s = shared([true, true], [40, 300], 0.3, false);
        s.mic_watch.heard(10.0);
        assert_eq!((s.sound_note(10.5), s.sound_note(30.0)), (None, Some(recpill::SOUND_MIC_LOST)));
    }

    #[link(name = "CoreVideo", kind = "framework")]
    extern "C" {
        fn CVPixelBufferCreate(alloc: Ref, w: usize, h: usize, kind: u32, attrs: Ref, out: *mut *mut CVBuffer) -> i32;
    }

    /// A grey screen of 200 by 160, as the stream gives it.
    unsafe fn grey(level: u8) -> Owned {
        let mut pb: *mut CVBuffer = std::ptr::null_mut();
        assert_eq!(CVPixelBufferCreate(std::ptr::null(), 200, 160, u32::from_be_bytes(*b"BGRA"), std::ptr::null(), &mut pb), 0);
        assert_eq!(CVPixelBufferLockBaseAddress(pb, 0), 0);
        std::ptr::write_bytes(CVPixelBufferGetBaseAddress(pb) as *mut u8, level, CVPixelBufferGetBytesPerRow(pb) * 160);
        CVPixelBufferUnlockBaseAddress(pb, 0);
        Owned(pb as Ref)
    }

    /// The screen changed while a recording was paused, and stands still since (macOS sends no
    /// more pictures): once it goes on the film shows it, an MP4 as a GIF. Stopped while paused it
    /// does not: what was done then was not to be in it.
    #[test]
    fn what_changed_during_a_pause_is_in_the_film_once_it_goes_on() {
        let dir = std::env::temp_dir().join(format!("skyshot-paused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (gif, goes_on) in [(false, true), (false, false), (true, true), (true, false)] {
            let path = dir.join(format!("{goes_on}.{}", if gif { "gif" } else { "mp4" }));
            let mut s = shared([false; 2], [0; 2], 0.0, false);
            let last = unsafe {
                if gif {
                    s.gif = crate::gifenc::Recorder::new(std::io::BufWriter::new(std::fs::File::create(&path).unwrap()), 200, 160);
                } else {
                    let (writer, input, adaptor, _) = mp4_writer(&path, 200, 160, false).unwrap();
                    (s.writer, s.input, s.adaptor) = (Some(writer), Some(input), Some(adaptor));
                }
                s.frame(grey(200).0 as *mut CVBuffer, Some(audio::host_now()));
                std::thread::sleep(Duration::from_millis(120));
                s.turn();
                s.frame(grey(90).0 as *mut CVBuffer, Some(audio::host_now()));
                s.missing();
                assert_eq!((s.frames, s.missed.is_some()), (1, true));
                if goes_on {
                    s.turn();
                    std::thread::sleep(Duration::from_millis(120));
                    s.missing();
                    s.overdue(false);
                    assert_eq!((s.frames, s.missed.is_some()), (2, false));
                }
                close_film(&Arc::new(Mutex::new(s)), &path);
                if gif {
                    crate::trim::gif_frame(&path, crate::trim::gif_clip(&path).unwrap().len_ms).unwrap().px[0]
                } else {
                    let began = Instant::now();
                    while !super::super::trim::plays(&path) {
                        assert!(began.elapsed() < Duration::from_secs(30), "the film is not closed");
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    let bytes = std::fs::read(&path).unwrap();
                    let tag = bytes.windows(8).position(|b| b == b"colrnclx").expect("MP4 colour description");
                    assert_eq!(bytes[tag + 8..tag + 14], [0, 1, 0, 13, 0, 1]);
                    super::super::trim::mp4_last(&path).unwrap().px[0]
                }
            };
            let want = if goes_on { 90u8 } else { 200 };
            // (a film's own colours make a dark grey a little lighter)
            assert!(last.abs_diff(want) < 20, "gif {gif}, goes on {goes_on}: {last}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_a_gif_does_not_add_a_whole_frame_at_the_end() {
        let dir = std::env::temp_dir().join(format!("skyshot-gif-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (pending, ms) in [(false, 50), (true, 40), (true, 60), (true, 2_000)] {
            let path = dir.join(format!("{ms}.gif"));
            let mut s = shared([false; 2], [0; 2], 0.0, false);
            s.gif = crate::gifenc::Recorder::new(std::io::BufWriter::new(std::fs::File::create(&path).unwrap()), 200, 160);
            unsafe {
                s.frame(grey(200).0 as *mut CVBuffer, Some(1.0));
                if pending { s.frame(grey(90).0 as *mut CVBuffer, Some(1.033)); }
            }
            s.turn_at(1.0 + ms as f64 / 1_000.0);
            close_film(&Arc::new(Mutex::new(s)), &path);
            let clip = crate::trim::gif_clip(&path).unwrap();
            assert_eq!(clip.len_ms, ms);
            assert_eq!(clip.keys.len(), 1 + usize::from(pending));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The screen changed for the last time 33 ms after a GIF's frame, before the next was due,
    /// and stood still from then on: the GIF shows it, from when that one was due on, and also
    /// when it is stopped before that or while paused. It ended with the picture before.
    #[test]
    fn a_gif_shows_how_the_screen_stood_in_the_end() {
        unsafe {
            let film = std::env::temp_dir().join(format!("skyshot-gif-end-{}.gif", std::process::id()));
            let ends = |ago: f64, waits: bool, paused: bool| {
                let mut s = shared([false; 2], [0; 2], 0.0, false);
                s.gif = crate::gifenc::Recorder::new(std::io::BufWriter::new(std::fs::File::create(&film).unwrap()), 200, 160);
                let t0 = audio::host_now() - ago;
                s.frame(grey(200).0 as *mut CVBuffer, Some(t0));
                s.frame(grey(90).0 as *mut CVBuffer, Some(t0 + 0.033));
                assert_eq!((s.frames, s.gif_early.is_some()), (1, true));
                if waits {
                    s.overdue(false);
                    assert_eq!((s.frames, s.gif_early.is_some()), (2, false));
                }
                if paused {
                    (s.pause_at, s.pause_host) = (Some(Instant::now()), Some(audio::host_now()));
                }
                close_film(&Arc::new(Mutex::new(s)), &film);
                let clip = crate::trim::gif_clip(&film).unwrap();
                let grey_at = |ms| crate::trim::gif_frame(&film, ms).unwrap().px[0];
                assert_eq!((clip.keys.len(), grey_at(0), grey_at(clip.len_ms)), (2, 200, 90), "{ago} s, {waits}, {paused}");
                clip.len_ms
            };
            assert!((2_000..2_400).contains(&ends(2.0, true, false)));
            assert!((2_000..2_400).contains(&ends(2.0, false, true)));
            ends(0.04, false, false);
            let _ = std::fs::remove_file(&film);
        }
    }
}
