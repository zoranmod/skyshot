//! Sound in recordings (Windows): what the computer plays (WASAPI loopback) and the microphone.
//! Each is captured on a thread of its own as 48 kHz stereo float, every packet with the moment
//! it was heard (the same performance counter the film's clock is read from). The recorder
//! places the packets on the film's own timeline (`place`), so the sound stays with the picture
//! whatever the devices do: a source that is silent (loopback gives nothing while nothing
//! plays), starts late or runs a little fast or slow is still where it belongs, and the time of
//! a pause is cut out of the sound as it is out of the picture.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The film's sound: 48 kHz, two channels.
pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

/// The two sources, in this order wherever both are counted: what the computer plays, and the
/// microphone.
pub const SYSTEM: usize = 0;
pub const MIC: usize = 1;

/// What a recording's control shows of each source (how loud, muted or not) is kept by the
/// control itself, the same on every system: `ui::recpill::SOUNDS`.
use crate::ui::recpill::SOUNDS;

/// A packet of sound as its device gave it: the moment it is stamped with (100 ns units of the
/// performance counter) and its samples, two channels interleaved. The computer's sound is
/// stamped when Windows mixed it, `Source::delay` before the speakers play it.
pub struct Packet {
    pub at: u64,
    pub samples: Vec<f32>,
}

/// Some devices return evenly spaced stamps on the wrong clock. The first packet
/// on one USB output landed 4.171 s into the film. Compare against the time of
/// collection, not the film's start: the source may really have been quiet.
#[derive(Default)]
struct PacketClock {
    offset: i128,
    adjusted: u64,
}

impl PacketClock {
    fn align(&mut self, batch: &mut [Packet], now: u64) {
        // Work back from the last packet. Stamping the first as if it had just
        // finished would shift the entire track by the rest of the batch.
        let mut end = now;
        for p in batch.iter_mut().rev() {
            let frames = (p.samples.len() / CHANNELS) as u64;
            end = end.saturating_sub(frames * 10_000_000 / RATE as u64);
            if p.at == 0 {
                p.at = end;
                continue;
            }
            // A packet cannot come from the future. Half a second is already
            // more than twice the capture buffer. Leave good stamps alone.
            let plausible = |t: i128| (0..=5_000_000).contains(&(now as i128 - t));
            let raw = p.at as i128;
            if plausible(raw) && (self.offset == 0 || !plausible(raw + self.offset)) {
                continue;
            }
            // Keep the device's spacing across reads, including real gaps.
            if !plausible(raw + self.offset) {
                self.offset = end as i128 - raw;
            }
            p.at = (raw + self.offset).max(0) as u64;
            self.adjusted += 1;
        }
    }
}

/// A packet placed on the film's timeline: the frame it begins at (may be before the film).
pub struct Piece {
    pub at: i64,
    pub samples: Vec<f32>,
}

/// Mixes into `out` (two channels interleaved, the film's frames from `from` on) what the
/// pieces have there. What lies wholly before `from` came too late and is
/// dropped; a piece reaching past the end of `out` keeps its rest for the next call.
/// Returns how many frames came too late and were dropped.
pub fn place(pieces: &mut VecDeque<Piece>, from: i64, out: &mut [f32]) -> i64 {
    let frames = (out.len() / CHANNELS) as i64;
    let end = from + frames;
    let mut keep = VecDeque::new();
    let mut late = 0;
    while let Some(p) = pieces.pop_front() {
        let len = (p.samples.len() / CHANNELS) as i64;
        if p.at + len <= from {
            // Pre-roll belongs before the film and is never a late delivery.
            late += (p.at + len).max(0) - p.at.max(0);
            continue; // (too late: that part of the film is written)
        }
        late += (from - p.at.max(0)).max(0);
        if p.at >= end {
            keep.push_back(p);
            continue;
        }
        let a = p.at.max(from);
        let b = (p.at + len).min(end);
        for f in a..b {
            for c in 0..CHANNELS {
                out[((f - from) as usize) * CHANNELS + c] += p.samples[((f - p.at) as usize) * CHANNELS + c];
            }
        }
        if p.at + len > end {
            // (the rest of it, for the next part of the film)
            let cut = ((end - p.at) as usize) * CHANNELS;
            keep.push_back(Piece { at: end, samples: p.samples[cut..].to_vec() });
        }
    }
    *pieces = keep;
    late
}

/// How far (frames) a packet's own moment may be from the end of the one before and still be
/// joined straight on to it: 20 ms. The moments a device gives jitter by up to a millisecond or
/// so; placed each by its own, the packets overlapped or left gaps of a few samples, heard as
/// crackling. Further off (a gap in the sound, a device that drifted that far), the packet goes
/// by its own moment again.
pub const JOIN: i64 = RATE as i64 / 50;

/// How far (frames) a packet's own moment may lie *before* where the last one ended and still
/// be joined on: 1 s. Sound runs on, never back: a packet stamped earlier than the end of the one
/// before is the next piece of the same sound, whatever its stamp says. Some systems hand several
/// packets over at once with about the same moment (or none, so the moment it was read); placed
/// by those, each lay over the one before, and the sound was heard twice, some 30 ms apart, as an
/// echo (GitHub issue #10). Only a moment far back (a clock that started again) goes by itself.
pub const BEHIND: i64 = RATE as i64;

/// Where a packet of `len` frames goes whose own moment falls on frame `at`: straight after the
/// one before (`next`, where that one ended) when it is up to `JOIN` after it or up to `BEHIND`
/// before it, else at `at` (a gap: the sound stopped for a while). `next` becomes where this one
/// ends.
pub fn join(next: &mut Option<i64>, at: i64, len: i64) -> i64 {
    let at = match *next {
        Some(n) if at - n <= JOIN && n - at <= BEHIND => n,
        _ => at,
    };
    *next = Some(at + len);
    at
}

/// How far (frames) the joined sound may come off its moments, either way, before it is brought
/// back: 10 ms. A device's clock is never quite the computer's: 50 to 100 parts in a million
/// fast or slow, 180 to 360 ms an hour. Joined on and on (`join`), a fast one's sound fell
/// behind its picture until it was a second off and jumped back; a slow one's went ahead and
/// jumped forward by a gap of 20 ms (`JOIN`) every few minutes. Kept under `JOIN`, so drift
/// never reaches the jump.
pub const SLIP: i64 = RATE as i64 / 100;

/// Brought back to within this: 2 ms.
pub const SETTLED: i64 = RATE as i64 / 500;

/// While it is brought back, one frame in this many is doubled or left out: 0.1 %, a change of
/// pitch under two cents, not heard; ten times what the worst clock drifts.
pub const BEND: i64 = 1000;

/// How much sound (frames) the drift is judged over: half a second.
const WINDOW: i64 = RATE as i64 / 2;

/// One source's sound on its way into the film: packets joined on (`join`), and kept on their
/// moments over a long recording, gently (`SLIP`).
///
/// How far the sound is off is judged by the packet of a window whose moment lies furthest
/// after its place: moments come too early when several packets are handed over at once with
/// one moment (the echo of issue #10, see `BEHIND`), never too late, so that one is the truest.
#[derive(Default)]
pub struct Track {
    /// Where the last packet ended (`join`).
    pub next: Option<i64>,
    /// The window's furthest lead of a moment over its place, and how much sound it has seen.
    most: Option<i64>,
    seen: i64,
    /// How far the moments lie after the places now (frames; above zero the sound is early):
    /// as last judged, less what was put in since.
    off: i64,
    bending: bool,
    /// Frames joined since the last one put in or left out (towards `BEND`).
    owed: i64,
    /// Frames put in (above zero) or left out over the recording, for the note.
    pub bent: i64,
}

impl Track {
    /// Where a packet of `len` frames whose own moment falls on frame `at` goes, and how many
    /// frames are to be put into it (above zero) or left out (`bend`).
    pub fn join(&mut self, at: i64, len: i64) -> (i64, i64) {
        let was = self.next;
        let place = join(&mut self.next, at, len);
        if was != Some(place) {
            // (placed by its own moment: on its moments again)
            *self = Track { next: self.next, bent: self.bent, ..Default::default() };
            return (place, 0);
        }
        let lead = at - place;
        self.most = Some(self.most.map_or(lead, |m| m.max(lead)));
        self.seen += len;
        if self.seen >= WINDOW {
            self.off = self.most.take().unwrap_or(0);
            self.seen = 0;
        }
        if self.off.abs() > SLIP {
            self.bending = true;
        } else if self.off.abs() <= SETTLED {
            self.bending = false;
            self.owed = 0;
        }
        // (a packet too short to bend unheard waits for the next)
        if !self.bending || len < 16 {
            return (place, 0);
        }
        self.owed += len;
        let k = (self.owed / BEND).min(len / 4);
        self.owed -= k * BEND;
        let k = if self.off > 0 { k } else { -k };
        // (frames put in move every later packet that much later: their moments lead less)
        self.off -= k;
        self.bent += k;
        self.next = Some(place + len + k);
        (place, k)
    }
}

/// `samples` (frames of two channels) with `k` frames doubled or, below zero, left out, each
/// where the sound changes least from the frame before to the one after (a peak of a wave,
/// a silence): there neither is heard. A packet keeps at least half its frames.
pub fn bend(mut samples: Vec<f32>, k: i64) -> Vec<f32> {
    for _ in 0..k.unsigned_abs() {
        let n = samples.len() / CHANNELS;
        if n < 3 {
            break;
        }
        let change = |i: usize| (0..CHANNELS).map(|c| (samples[(i + 1) * CHANNELS + c] - samples[(i - 1) * CHANNELS + c]).abs()).sum::<f32>();
        let i = (1..n - 1).min_by(|a, b| change(*a).total_cmp(&change(*b))).unwrap_or(1);
        let at = i * CHANNELS;
        if k > 0 {
            let frame: Vec<f32> = samples[at..at + CHANNELS].to_vec();
            samples.splice(at..at, frame);
        } else {
            samples.drain(at..at + CHANNELS);
        }
    }
    samples
}

/// Whether the computer's sound is every app but Skyshot (`all_but_skyshot`) instead of what the
/// default speakers play. Off since 2.6.1: the process loopback takes each app's sound on its
/// way to *every* device, so on a PC where the same sound also goes a second way (a virtual
/// cable, "Listen to this device", an app playing to two outputs) it came twice, some 20 to 30
/// ms apart: an echo (GitHub issue #10, and on the owner's PC). What the speakers play is what
/// the user hears, as OBS records it. The recorder skips its chime when recording this source.
pub const PROCESS_LOOPBACK: bool = false;

/// The mixed sound as the encoder takes it: 16-bit, clipped.
pub fn to_i16(mix: &[f32]) -> Vec<i16> {
    mix.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect()
}

/// The frame of the film a moment falls on: `at` and `t0` in 100 ns units of the performance
/// counter, `held` the time paused so far (100 ns), cut out of the film.
pub fn frame_of(at: u64, t0: u64, held: u64) -> i64 {
    let t = at as i128 - t0 as i128 - held as i128;
    (t * RATE as i128 / 10_000_000) as i64
}

/// Now, in 100 ns units of the performance counter (the units WASAPI stamps packets with).
pub fn now_100ns() -> u64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn QueryPerformanceCounter(c: *mut i64) -> i32;
        fn QueryPerformanceFrequency(f: *mut i64) -> i32;
    }
    let (mut c, mut f) = (0i64, 0i64);
    unsafe {
        QueryPerformanceCounter(&mut c);
        QueryPerformanceFrequency(&mut f);
    }
    (c as i128 * 10_000_000 / f.max(1) as i128) as u64
}

/// Tests (`SKYSHOT_REC_FAKE`): a made-up screen and sound instead of the real ones. Both flash
/// (the picture white, the sound a 1 kHz beep) for the same 100 ms every second, counted from
/// `FAKE_EPOCH`, so the film shows whether they stay together.
pub static FAKE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
pub static FUTURE: AtomicBool = AtomicBool::new(false);

/// How many made-up sources are capturing now: a test sees that a recording left none behind.
#[cfg(test)]
pub static FAKE_RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The sources the last capture was started with (the computer's sound, the microphone): a
/// test sees that the choice made at Record reaches the recording.
#[cfg(test)]
pub static STARTED_WITH: std::sync::Mutex<Option<(bool, bool)>> = std::sync::Mutex::new(None);

/// Whether the made-up screen and sound flash at `at` (100 ns of the performance counter): at
/// 0.3 s past each second from `FAKE_EPOCH`, for 0.1 s.
pub fn fake_flash(at: u64) -> bool {
    let t = at.saturating_sub(FAKE_EPOCH.load(Ordering::SeqCst));
    #[cfg(test)]
    if FUTURE.load(Ordering::Relaxed) {
        // Whole seconds of error can hide in a test with a regular beat.
        let ms = t / 10_000 % 8000;
        return [250, 920, 1610, 2570, 3060, 4100, 4930, 5640, 6170, 7190]
            .iter().any(|&start| (start..start + 100).contains(&ms));
    }
    (t + 7_000_000) % 10_000_000 < 1_000_000
}

/// `SKYSHOT_REC_FAKE=pc`: the made-up screen and sound behave as a real PC's do. The screen
/// takes `FAKE_GRAB_MS` to read, and the sound is handed over `FAKE_SPEAKERS` (100 ns) before
/// the made-up speakers play it, which is when the picture flashes.
pub const FAKE_GRAB_MS: u64 = 60;
pub const FAKE_SPEAKERS: u64 = 1_000_000;

/// The made-up sound: 10 ms packets, each coming 30 ms after it was "heard", as a device's do.
/// `SKYSHOT_REC_FAKE=tone`: a steady 440 Hz tone instead, in packets of uneven length whose
/// moments jitter by up to 1.5 ms, as a real device's do (the film must have no click in it).
/// `SKYSHOT_REC_FAKE=pc`: each packet stamped `FAKE_SPEAKERS` before it is heard.
/// `SKYSHOT_REC_FAKE=chosen`: the sounds that were asked for, as with real ones; the microphone
/// beeps half a second after the computer's sound, over a quiet hum of 300 Hz.
fn fake(src: &Source, stop: &AtomicBool) {
    let mode = crate::test_env("SKYSHOT_REC_FAKE");
    #[cfg(test)]
    if FUTURE.load(Ordering::Relaxed) {
        future_packets(src, stop);
        return;
    }
    let tone = mode.as_deref() == Some("tone");
    let early = if mode.as_deref() == Some("pc") { FAKE_SPEAKERS } else { 0 };
    let (apart, hum) = if src.which == MIC { (5_000_000, 0.06) } else { (0, 0.0) };
    src.delay.store(early, Ordering::SeqCst);
    let epoch = FAKE_EPOCH.load(Ordering::SeqCst);
    let (mut frame, mut k) = (0u64, 0u64);
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        loop {
            // (440 to 519 frames, a made-up but repeatable pattern)
            let frames = if tone { 440 + (k * 37 % 80) } else { 480 };
            let heard = epoch + frame * 10_000_000 / RATE as u64;
            if now_100ns() < heard + frames * 10_000_000 / RATE as u64 + 300_000 {
                break;
            }
            let mut samples = Vec::with_capacity(frames as usize * CHANNELS);
            for f in 0..frames {
                let n = frame + f;
                let v = if tone {
                    0.4 * (std::f64::consts::TAU * 440.0 * n as f64 / RATE as f64).sin() as f32
                } else if fake_flash(epoch + apart + n * 10_000_000 / RATE as u64) {
                    0.5 * (std::f32::consts::TAU * 1000.0 * f as f32 / RATE as f32).sin()
                } else {
                    0.0
                };
                let v = v + hum * (std::f64::consts::TAU * (n % 160) as f64 / 160.0).sin() as f32;
                samples.extend([v, v]);
            }
            let jitter = if tone { (k * 7919 % 31) as i64 * 1_000 - 15_000 } else { 0 };
            src.packets.lock().unwrap_or_else(|e| e.into_inner()).push(Packet { at: (heard as i64 + jitter) as u64 - early, samples });
            frame += frames;
            k += 1;
        }
    }
}

/// Six 10 ms packets at a time, stamped 4.171 s ahead, heard 3 ms before collection.
#[cfg(test)]
fn future_packets(src: &Source, stop: &AtomicBool) {
    let mut clock = PacketClock::default();
    let mut at = FAKE_EPOCH.load(Ordering::SeqCst);
    while !stop.load(Ordering::SeqCst) {
        let read = at + 630_000;
        if now_100ns() < read {
            std::thread::sleep(std::time::Duration::from_millis(2));
            continue;
        }
        let mut batch = Vec::new();
        for _ in 0..6 {
            let mut samples = Vec::with_capacity(480 * CHANNELS);
            for i in 0..480 {
                let loud = fake_flash(at + i * 10_000_000 / RATE as u64);
                let v = if loud { 0.5 * (std::f32::consts::TAU * i as f32 / 48.0).sin() } else { 0.0 };
                samples.extend([v, v]);
            }
            batch.push(Packet { at: at + 41_710_000, samples });
            at += 100_000;
        }
        clock.align(&mut batch, read);
        src.packets.lock().unwrap_or_else(|e| e.into_inner()).append(&mut batch);
    }
}

/// What a source's capture saw, for the note a recording leaves of its sound (`report`):
/// numbers only, nothing of the sound itself.
#[derive(Default, Clone, Debug)]
pub struct Seen {
    /// The device and the format it has of its own (before Windows converts it).
    pub device: String,
    pub packets: u64,
    pub frames: u64,
    /// Packets without their moment, silent ones, and ones after a gap the device reported.
    pub no_moment: u64,
    pub adjusted: u64,
    pub silent: u64,
    pub broken: u64,
    /// The sizes of the packets, smallest and largest (frames).
    pub sizes: (u64, u64),
    /// The loudest sample of all (0 to 1): a microphone that gave none was silent throughout.
    pub peak: f32,
    /// The moments of the first and the last packet (100 ns).
    pub first: u64,
    pub last: u64,
    /// What the speakers say of themselves (100 ns): the latency of a stream played on them
    /// and how often Windows mixes for them (`Source::delay` comes of the two, `delay_of`).
    pub speakers: (i64, i64),
    /// How often its device changed during the recording (another default, or the one it had
    /// gone) and the source was opened again on the new one.
    pub changes: u64,
}

/// One source being captured: its packets wait here for the recorder.
pub struct Source {
    pub which: usize,
    pub packets: Mutex<Vec<Packet>>,
    /// Set when the device could not be opened at the start.
    pub failed: AtomicBool,
    /// Set while the device it had is gone (unplugged, or the default changed) and no other
    /// could be opened in its place.
    pub lost: AtomicBool,
    pub seen: Mutex<Seen>,
    /// How long after the moment its packets are stamped with the sound is heard (100 ns): for
    /// the computer's sound the speakers' latency (`speakers_delay`), else nothing.
    pub delay: AtomicU64,
}

impl Source {
    fn new(which: usize) -> Arc<Source> {
        Arc::new(Source { which, packets: Mutex::new(Vec::new()), failed: AtomicBool::new(false), lost: AtomicBool::new(false), seen: Mutex::new(Seen { sizes: (u64::MAX, 0), ..Default::default() }), delay: AtomicU64::new(0) })
    }

    /// The packets heard so far, taken out.
    pub fn take(&self) -> Vec<Packet> {
        std::mem::take(&mut *self.packets.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// The sources of a recording, captured until `stop`.
pub struct Capture {
    pub sources: Vec<Arc<Source>>,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Capture {
    /// Starts capturing what is chosen: the computer's sound and/or the microphone (the one
    /// chosen in Settings, `mic_id` and `mic_name`, found by its id or else its name; empty, or
    /// not there, the default one). None when nothing is chosen.
    pub fn start(system: bool, mic: bool, mic_id: &str, mic_name: &str) -> Option<Capture> {
        #[cfg(test)]
        {
            *STARTED_WITH.lock().unwrap_or_else(|e| e.into_inner()) = Some((system, mic));
        }
        if crate::test_env("SKYSHOT_REC_FAKE").is_some() {
            let chosen = crate::test_env("SKYSHOT_REC_FAKE").as_deref() == Some("chosen");
            let mut c = Capture { sources: Vec::new(), stop: Arc::new(AtomicBool::new(false)), threads: Vec::new() };
            for (which, _) in [(SYSTEM, system || !chosen), (MIC, mic && chosen)].into_iter().filter(|(_, on)| *on) {
                let src = Source::new(which);
                let (s, st) = (src.clone(), c.stop.clone());
                #[cfg(test)]
                FAKE_RUNNING.fetch_add(1, Ordering::SeqCst);
                c.threads.push(std::thread::spawn(move || {
                    fake(&s, &st);
                    #[cfg(test)]
                    FAKE_RUNNING.fetch_sub(1, Ordering::SeqCst);
                }));
                c.sources.push(src);
            }
            return Some(c);
        }
        if !system && !mic {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut c = Capture { sources: Vec::new(), stop: stop.clone(), threads: Vec::new() };
        // Let the devices start before the picture. Otherwise opening a device costs
        // the recording its first sounds. A stuck driver must not prevent recording.
        let (ready, wait) = std::sync::mpsc::channel::<()>();
        for (which, wanted) in [(SYSTEM, system), (MIC, mic)] {
            if !wanted {
                continue;
            }
            let src = Source::new(which);
            let started = ready.clone();
            let (s, st, id, name) = (src.clone(), stop.clone(), mic_id.to_string(), mic_name.to_string());
            if let Ok(t) = std::thread::Builder::new().name("recording sound".into()).spawn(move || {
                // (the chosen microphone among those there now, looked for here and not on the
                // recording's own thread: by its id, else its name, else the default one)
                let id = if which == MIC { crate::ui::mics::open_now(&id, &name) } else { String::new() };
                if unsafe { capture(&s, &st, &id, Some(started)) }.is_err() {
                    s.failed.store(true, Ordering::SeqCst);
                }
            }) {
                c.threads.push(t);
                c.sources.push(src);
            }
        }
        drop(ready);
        // Each worker drops its sender once ready or on failure.
        let _ = wait.recv_timeout(std::time::Duration::from_secs(1));
        Some(c)
    }

    /// Stops the sources and waits for them, at most `STOP_WAIT`. (Dropping the capture does the
    /// same, so a recording that fails halfway leaves no device open.)
    pub fn stop(self) {
        drop(self)
    }

    fn halt(&mut self, limit: std::time::Duration) {
        self.stop.store(true, Ordering::SeqCst);
        let threads = std::mem::take(&mut self.threads);
        let gone = wait_for(|| threads.iter().all(|t| t.is_finished()), limit);
        if gone {
            for t in threads {
                let _ = t.join();
            }
        }
        // (else a driver holds a thread up: it is let go, the recording is not held with it)
    }
}

/// How long stopping waits for the sources' threads: a driver that hangs must not hold the
/// recording's file up (nor the end of a session).
pub const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

impl Drop for Capture {
    // A recording that fails halfway (a full disk, a lost graphics device) returns at once and
    // drops its capture: without this its threads ran on, the microphone open, the privacy
    // light on, and the packets piling up unread (some 384 KB a second for each source).
    fn drop(&mut self) {
        self.halt(STOP_WAIT);
    }
}

/// Waits until `done` is true, at most `limit`; whether it came true.
pub fn wait_for(done: impl Fn() -> bool, limit: std::time::Duration) -> bool {
    let until = std::time::Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The microphones (and other inputs: a virtual cable's output too) that work now, the default
/// first, for Settings' choice of microphone (ui/mics.rs): each by its endpoint id and its
/// friendly name.
pub fn microphones() -> Vec<crate::ui::mics::Mic> {
    unsafe { list().unwrap_or_default() }
}

/// Windows' sound devices, with COM on this thread for as long as this is held: it is held
/// longer than anything that is asked of it.
struct Devices {
    en: windows::Win32::Media::Audio::IMMDeviceEnumerator,
    _com: super::film::Com,
}

impl std::ops::Deref for Devices {
    type Target = windows::Win32::Media::Audio::IMMDeviceEnumerator;
    fn deref(&self) -> &Self::Target {
        &self.en
    }
}

unsafe fn enumerator() -> windows::core::Result<Devices> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    let com = super::film::Com::start();
    Ok(Devices { en: CoCreateInstance(&windows::Win32::Media::Audio::MMDeviceEnumerator, None, CLSCTX_ALL)?, _com: com })
}

unsafe fn list() -> windows::core::Result<Vec<crate::ui::mics::Mic>> {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
    const FRIENDLY: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let en = enumerator()?;
    let default_id = en.GetDefaultAudioEndpoint(eCapture, eConsole).ok().and_then(|d| d.GetId().ok()).map(|p| {
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    });
    let all = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
    let mut out = Vec::new();
    for i in 0..all.GetCount()? {
        let d = all.Item(i)?;
        let p = d.GetId()?;
        let id = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        let name = d.OpenPropertyStore(windows::Win32::System::Com::STGM_READ).ok().and_then(|s| s.GetValue(&FRIENDLY).ok()).map(|v| v.to_string()).unwrap_or_else(|| "Microphone".into());
        let default = default_id.as_deref() == Some(id.as_str());
        out.push(crate::ui::mics::Mic { id, name, default });
    }
    // (the default first)
    if let Some(i) = out.iter().position(|x| x.default) {
        let x = out.remove(i);
        out.insert(0, x);
    }
    Ok(out)
}

/// Tells the thread that asked for the computer's sound without Skyshot's own that Windows has
/// it ready (`ActivateAudioInterfaceAsync` answers on a thread of its own).
#[windows::core::implement(windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler, windows::Win32::System::Com::IAgileObject)]
struct Ready(std::sync::mpsc::Sender<()>);

// (agile: Windows may call it from any thread; it only sends on a channel)
impl windows::Win32::System::Com::IAgileObject_Impl for Ready_Impl {}

impl windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _op: Option<&windows::Win32::Media::Audio::IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// What the computer plays, without what Skyshot itself plays (its start chime, the countdown's
/// ticks, the shutter): Windows' process loopback, every process but this one (Windows 10 build
/// 20348 and Windows 11). None where it is not there: then all of it, Skyshot's own sounds too.
/// (The thread has COM on, `enumerator`, as the activation asks.)
unsafe fn all_but_skyshot() -> Option<windows::Win32::Media::Audio::IAudioClient> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::*;
    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: std::process::id(), ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE },
        },
    };
    // (a PROPVARIANT that holds a blob, VT_BLOB, pointing at the parameters)
    #[repr(C)]
    struct Blob {
        vt: u16,
        reserved: [u16; 3],
        size: u32,
        data: *const u8,
    }
    let blob = Blob { vt: 65, reserved: [0; 3], size: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, data: &params as *const _ as *const u8 };
    let (tx, rx) = std::sync::mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
    let op = match ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&blob as *const Blob as *const windows::core::PROPVARIANT), &handler) {
        Ok(op) => op,
        Err(_) => return None,
    };
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok()?;
    let (mut hr, mut unk) = (windows::core::HRESULT(0), None);
    op.GetActivateResult(&mut hr, &mut unk).ok()?;
    hr.ok().ok()?;
    unk?.cast().ok()
}

/// The longest the speakers' latency is taken to be (100 ns): 0.5 s. A device that says more
/// is not believed.
pub const DELAY_MAX: u64 = 5_000_000;

/// How long after Windows mixed it the computer's sound is heard (100 ns), from what the
/// speakers say of themselves (`speakers_delay`): one period of mixing, which Windows keeps
/// ahead of the device (measured with a silent stream on Realtek USB speakers, 18 Dec 2026: the
/// device's clock plays a period 9.5 to 10 ms after Windows took it, while it says its latency
/// is 0), and the latency it admits to. Never negative, at most `DELAY_MAX`.
pub fn delay_of(latency: i64, period: i64) -> u64 {
    (latency.max(0) as u64).saturating_add(period.max(0) as u64).min(DELAY_MAX)
}

/// What the speakers say of a stream played on them (100 ns): its latency, and how often
/// Windows mixes for them. Loopback hands the computer's sound over as Windows mixes it, before
/// it is heard; a player (a browser, a film) shows its picture when its sound is *heard*, so in
/// a recording the sound ran ahead of the lips. Only asked: nothing is played or captured.
unsafe fn speakers_delay(device: &windows::Win32::Media::Audio::IMMDevice) -> Option<(i64, i64)> {
    use windows::Win32::Media::Audio::*;
    let client: IAudioClient = device.Activate(windows::Win32::System::Com::CLSCTX_ALL, None).ok()?;
    let mix = client.GetMixFormat().ok()?;
    let opened = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 0, 0, mix, None);
    windows::Win32::System::Com::CoTaskMemFree(Some(mix as *const _));
    opened.ok()?;
    let mut period = 0i64;
    let _ = client.GetDevicePeriod(Some(&mut period), None);
    Some((client.GetStreamLatency().ok()?, period))
}

/// Tells a source's capture that the default device it follows changed: a headset plugged in
/// takes the speakers' sound with it, and loopback on the old device recorded silence.
#[windows::core::implement(windows::Win32::Media::Audio::IMMNotificationClient)]
struct Watch {
    flow: windows::Win32::Media::Audio::EDataFlow,
    moved: Arc<AtomicBool>,
}

impl windows::Win32::Media::Audio::IMMNotificationClient_Impl for Watch_Impl {
    fn OnDefaultDeviceChanged(&self, flow: windows::Win32::Media::Audio::EDataFlow, role: windows::Win32::Media::Audio::ERole, _id: &windows::core::PCWSTR) -> windows::core::Result<()> {
        if concerns(self.flow, flow, role) {
            self.moved.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _id: &windows::core::PCWSTR, _state: windows::Win32::Media::Audio::DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &windows::core::PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &windows::core::PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &windows::core::PCWSTR, _key: &windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Tells `moved` when the default device of `flow` changes, for as long as this is held.
struct Watching<'a> {
    en: &'a windows::Win32::Media::Audio::IMMDeviceEnumerator,
    watch: windows::Win32::Media::Audio::IMMNotificationClient,
}

impl Watching<'_> {
    unsafe fn start(en: &windows::Win32::Media::Audio::IMMDeviceEnumerator, flow: windows::Win32::Media::Audio::EDataFlow, moved: Arc<AtomicBool>) -> Option<Watching<'_>> {
        let watch = Watch { flow, moved }.into();
        en.RegisterEndpointNotificationCallback(&watch).is_ok().then_some(Watching { en, watch })
    }
}

impl Drop for Watching<'_> {
    fn drop(&mut self) {
        let _ = unsafe { self.en.UnregisterEndpointNotificationCallback(&self.watch) };
    }
}

/// Whether a change of the default device (`flow`, `role`) is one a source of `watched` follows:
/// the console role, the one it opens (Windows tells each role apart).
fn concerns(watched: windows::Win32::Media::Audio::EDataFlow, flow: windows::Win32::Media::Audio::EDataFlow, role: windows::Win32::Media::Audio::ERole) -> bool {
    flow == watched && role == windows::Win32::Media::Audio::eConsole
}

/// A device opened for capture: its client, where its packets are read, the event they come
/// by (process loopback only), its id (empty when it has none) and whether it is the default
/// one, which is followed when it changes.
struct Opened {
    client: windows::Win32::Media::Audio::IAudioClient,
    cap: windows::Win32::Media::Audio::IAudioCaptureClient,
    event: Option<windows_sys::Win32::Foundation::HANDLE>,
    id: String,
    follows: bool,
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            if let Some(e) = self.event {
                windows_sys::Win32::Foundation::CloseHandle(e);
            }
        }
    }
}

/// Why reading a device ended.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Gone {
    /// The recording stopped.
    Stopped,
    /// The default device it followed is another one now.
    Moved,
    /// The device stopped giving sound (unplugged, disabled: AUDCLNT_E_DEVICE_INVALIDATED).
    Lost,
}

/// A device's id, as Windows names it.
unsafe fn id_of(d: &windows::Win32::Media::Audio::IMMDevice) -> String {
    d.GetId().ok().map(|p| {
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    }).unwrap_or_default()
}

/// The default device of `which` now.
unsafe fn default_of(en: &windows::Win32::Media::Audio::IMMDeviceEnumerator, which: usize) -> windows::core::Result<windows::Win32::Media::Audio::IMMDevice> {
    use windows::Win32::Media::Audio::*;
    en.GetDefaultAudioEndpoint(if which == SYSTEM { eRender } else { eCapture }, eConsole)
}

/// Opens `src`'s device (the chosen microphone `mic_id`, else the default one) and starts it.
unsafe fn open(src: &Source, en: &windows::Win32::Media::Audio::IMMDeviceEnumerator, mic_id: &str) -> windows::core::Result<Opened> {
    use windows::core::HSTRING;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::CLSCTX_ALL;
    // (the computer's sound: what the speakers play, see `PROCESS_LOOPBACK`)
    let own_left_out = if src.which == SYSTEM && PROCESS_LOOPBACK { all_but_skyshot() } else { None };
    let event = own_left_out.as_ref().map(|_| windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null())).filter(|e| !e.is_null());
    let mut device_name = if own_left_out.is_some() { "every app but Skyshot (process loopback)".to_string() } else { String::new() };
    let (mut id, mut follows) = (String::new(), false);
    let client: IAudioClient = match &own_left_out {
        Some(c) => c.clone(),
        None => {
            // (the chosen microphone; gone, the default one, followed from then on)
            let chosen = if src.which == MIC && !mic_id.is_empty() { en.GetDevice(&HSTRING::from(mic_id)).ok().filter(|d| d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE)) } else { None };
            follows = chosen.is_none();
            let device = match chosen {
                Some(d) => d,
                None => default_of(en, src.which)?,
            };
            id = id_of(&device);
            {
                use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
                const FRIENDLY: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
                device_name = device.OpenPropertyStore(windows::Win32::System::Com::STGM_READ).ok().and_then(|s| s.GetValue(&FRIENDLY).ok()).map(|v| v.to_string()).unwrap_or_default();
            }
            if src.which == SYSTEM {
                if let Some(said) = speakers_delay(&device) {
                    src.delay.store(delay_of(said.0, said.1), Ordering::SeqCst);
                    src.seen.lock().unwrap_or_else(|e| e.into_inner()).speakers = said;
                }
            }
            device.Activate(CLSCTX_ALL, None)?
        }
    };
    // (the device's own format, for the note: what Windows converts from)
    if let Ok(m) = client.GetMixFormat() {
        if !m.is_null() {
            let f = *m;
            let (hz, ch, bits) = (f.nSamplesPerSec, f.nChannels, f.wBitsPerSample);
            device_name = format!("{device_name}: {hz} Hz, {ch} channels, {bits} bits");
            windows::Win32::System::Com::CoTaskMemFree(Some(m as *const _));
        }
    }
    // (Windows converts whatever the device has to this: 48 kHz stereo float)
    let fmt = WAVEFORMATEX {
        wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
        nChannels: CHANNELS as u16,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if src.which == SYSTEM {
        flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
    }
    // (the process loopback hands its packets over by an event)
    if event.is_some() {
        flags |= AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
    }
    let opened = |client: IAudioClient| -> windows::core::Result<Opened> {
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &fmt, None)?;
        if let Some(e) = event {
            client.SetEventHandle(windows::Win32::Foundation::HANDLE(e))?;
        }
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Opened { client, cap, event: None, id: id.clone(), follows })
    };
    match opened(client) {
        Ok(mut o) => {
            o.event = event;
            // (a device opened again in the place of another is added to the note's line)
            let mut s = src.seen.lock().unwrap_or_else(|e| e.into_inner());
            s.device = if s.device.is_empty() { device_name } else { format!("{}; then {device_name}", s.device) };
            Ok(o)
        }
        Err(e) => {
            if let Some(e) = event {
                windows_sys::Win32::Foundation::CloseHandle(e);
            }
            Err(e)
        }
    }
}

/// Reads an opened device's packets into `src` until the recording stops, the default device
/// it follows changes (`moved`), or the device stops giving sound.
unsafe fn read(src: &Source, en: &windows::Win32::Media::Audio::IMMDeviceEnumerator, o: &Opened, stop: &AtomicBool, moved: &AtomicBool, started: &mut Option<std::sync::mpsc::Sender<()>>) -> Gone {
    use windows::Win32::Media::Audio::*;
    // Start may return several periods before the first useful sound. Give a
    // playing source time to fill the queue. A silent endpoint may never send data.
    let opened = std::time::Instant::now();
    let mut batch = Vec::new();
    // (a clock of its own for each device: another one's packets come on another)
    let mut clock = PacketClock::default();
    let mut gone = Gone::Stopped;
    'reading: while !stop.load(Ordering::SeqCst) {
        match o.event {
            Some(e) => {
                windows_sys::Win32::System::Threading::WaitForSingleObject(e, 50);
            }
            None => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
        if started.is_some() && opened.elapsed() >= std::time::Duration::from_millis(80) {
            started.take();
        }
        // (told the default changed: only another device is a change; Windows also says so
        // when the same one is chosen again)
        if moved.swap(false, Ordering::SeqCst) && o.follows && default_of(en, src.which).map(|d| id_of(&d)).ok().as_deref() != Some(o.id.as_str()) {
            gone = Gone::Moved;
            break;
        }
        loop {
            // (any failure here is the device's: unplugged, disabled, its driver started again)
            let Ok(n) = o.cap.GetNextPacketSize() else {
                gone = Gone::Lost;
                break 'reading;
            };
            if n == 0 {
                break;
            }
            let (mut data, mut frames, mut fl, mut qpc) = (std::ptr::null_mut::<u8>(), 0u32, 0u32, 0u64);
            if o.cap.GetBuffer(&mut data, &mut frames, &mut fl, None, Some(&mut qpc)).is_err() {
                gone = Gone::Lost;
                break 'reading;
            }
            let count = frames as usize * CHANNELS;
            let samples = if fl & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null() {
                vec![0.0; count]
            } else {
                std::slice::from_raw_parts(data as *const f32, count).to_vec()
            };
            if o.cap.ReleaseBuffer(frames).is_err() {
                gone = Gone::Lost;
                break 'reading;
            }
            if fl & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 {
                qpc = 0;
            }
            {
                let mut s = src.seen.lock().unwrap_or_else(|e| e.into_inner());
                s.packets += 1;
                s.frames += frames as u64;
                s.no_moment += (qpc == 0) as u64;
                s.silent += (fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0) as u64;
                s.broken += (fl & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0) as u64;
                s.sizes = (s.sizes.0.min(frames as u64), s.sizes.1.max(frames as u64));
                if s.first == 0 {
                    s.first = qpc;
                }
                s.last = qpc;
            }
            let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            SOUNDS.heard(src.which, peak);
            {
                let mut s = src.seen.lock().unwrap_or_else(|e| e.into_inner());
                s.peak = s.peak.max(peak);
            }
            batch.push(Packet { at: qpc, samples });
            if peak > 0.0 {
                started.take();
            }
        }
        if !batch.is_empty() {
            clock.align(&mut batch, now_100ns());
            src.packets.lock().unwrap_or_else(|e| e.into_inner()).append(&mut batch);
        }
    }
    // (what was read before the device went still counts)
    if !batch.is_empty() {
        clock.align(&mut batch, now_100ns());
        src.packets.lock().unwrap_or_else(|e| e.into_inner()).append(&mut batch);
    }
    src.seen.lock().unwrap_or_else(|e| e.into_inner()).adjusted += clock.adjusted;
    gone
}

/// Captures one source until `stop`: packets with their moment into `src`. When its device
/// goes (unplugged) or the default one it follows changes (a headset plugged in), it is opened
/// again on the default one: the recording goes on with the new device's sound, each packet
/// on the film's timeline by its moment as before. With none to be had it waits for one.
unsafe fn capture(src: &Source, stop: &AtomicBool, mic_id: &str, started: Option<std::sync::mpsc::Sender<()>>) -> windows::core::Result<()> {
    use windows::Win32::Media::Audio::*;
    let en = enumerator()?;
    let moved = Arc::new(AtomicBool::new(false));
    let _watching = Watching::start(&en, if src.which == SYSTEM { eRender } else { eCapture }, moved.clone());
    let mut started = started;
    // (the first device must open: one that does not is said as before, privacy and all)
    let mut device = Some(open(src, &en, mic_id)?);
    let mut tried = std::time::Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let Some(o) = device.take() else {
            // (none to be had: tried again when the default changes, and each second)
            std::thread::sleep(std::time::Duration::from_millis(20));
            if moved.swap(false, Ordering::SeqCst) || tried.elapsed() >= std::time::Duration::from_secs(1) {
                tried = std::time::Instant::now();
                if let Ok(o) = open(src, &en, "") {
                    src.lost.store(false, Ordering::SeqCst);
                    src.seen.lock().unwrap_or_else(|e| e.into_inner()).changes += 1;
                    device = Some(o);
                }
            }
            continue;
        };
        match read(src, &en, &o, stop, &moved, &mut started) {
            Gone::Stopped => break,
            gone => {
                drop(o);
                // (a microphone chosen in Settings that went: the default one in its place)
                let again = if gone == Gone::Moved { open(src, &en, mic_id) } else { open(src, &en, "") };
                tried = std::time::Instant::now();
                match again {
                    Ok(o) => {
                        src.seen.lock().unwrap_or_else(|e| e.into_inner()).changes += 1;
                        device = Some(o);
                    }
                    Err(_) => src.lost.store(true, Ordering::SeqCst),
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound muted on the control stays so when the film's thread opens it: it was turned on
    /// again if the click came first.
    #[test]
    fn opening_the_sound_forgets_no_mute() {
        let _one = crate::win::rec::tests::RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        SOUNDS.reset([false, false]);
        SOUNDS.toggle_mute(1, 5);
        let none = Capture::start(false, false, "", "").is_none();
        let muted = SOUNDS.is_muted(1);
        SOUNDS.reset([false, false]);
        assert!(none && muted);
    }

    #[test]
    fn a_wrong_clock_does_not_move_a_burst_or_close_a_real_silence() {
        let mut clock = PacketClock::default();
        let start = 200_000_000;
        let packet = |at| Packet { at, samples: vec![0.0; 480 * CHANNELS] };
        for (gap, late) in [(0, 0), (40_000_000, 90_000)] {
            let mut batch: Vec<_> = (0..6).map(|n| packet(start + gap + n * 100_000 + 41_710_000)).collect();
            clock.align(&mut batch, start + gap + 600_000 + late);
            for (i, p) in batch.iter().enumerate() {
                assert_eq!(p.at, start + gap + i as u64 * 100_000);
            }
        }
        assert_eq!(clock.adjusted, 12);
        let mut normal = [packet(start), packet(0), packet(0)];
        clock.align(&mut normal, start + 350_000);
        assert_eq!(normal.map(|p| p.at), [start, start + 150_000, start + 250_000]);
    }

    /// The watch over the default devices goes with what holds it, whatever ended that: a first
    /// device that did not open left it with Windows for good, which has no more than its address.
    /// (Asks for the list alone: nothing is opened.)
    #[test]
    fn the_watch_over_the_devices_is_taken_back() {
        let Ok(en) = (unsafe { enumerator() }) else { return };
        let watching = unsafe { Watching::start(&en, windows::Win32::Media::Audio::eCapture, Arc::default()) }.expect("it is watched");
        let watch = watching.watch.clone();
        drop(watching);
        assert!(unsafe { en.UnregisterEndpointNotificationCallback(&watch) }.is_err(), "Windows still had it");
    }

    fn piece(at: i64, frames: usize, v: f32) -> Piece {
        Piece { at, samples: vec![v; frames * CHANNELS] }
    }

    #[test]
    fn a_piece_lands_on_its_own_frames() {
        let mut q: VecDeque<Piece> = [piece(10, 5, 0.5)].into();
        let mut out = vec![0.0; 20 * CHANNELS];
        place(&mut q, 0, &mut out);
        for f in 0..20 {
            let want = if (10..15).contains(&f) { 0.5 } else { 0.0 };
            assert_eq!(out[f * CHANNELS], want, "frame {f}");
        }
        assert!(q.is_empty());
    }

    #[test]
    fn silence_where_nothing_was_heard_and_the_rest_waits() {
        // (a source silent for a while, as loopback is while nothing plays: zeros there)
        let mut q: VecDeque<Piece> = [piece(18, 10, 0.25)].into();
        let mut out = vec![0.0; 20 * CHANNELS];
        place(&mut q, 0, &mut out);
        assert!(out[..18 * CHANNELS].iter().all(|v| *v == 0.0));
        assert_eq!(out[19 * CHANNELS], 0.25);
        // (its rest begins the next part of the film)
        assert_eq!(q.len(), 1);
        assert_eq!((q[0].at, q[0].samples.len() / CHANNELS), (20, 8));
        let mut next = vec![0.0; 20 * CHANNELS];
        place(&mut q, 20, &mut next);
        assert_eq!(next[7 * CHANNELS], 0.25);
        assert_eq!(next[8 * CHANNELS], 0.0);
    }

    #[test]
    fn what_came_too_late_is_dropped_and_two_sources_add_up() {
        let mut late: VecDeque<Piece> = [piece(-30, 10, 0.9), piece(-5, 10, 0.3)].into();
        let mut out = vec![0.0; 10 * CHANNELS];
        assert_eq!(place(&mut late, 0, &mut out), 0);
        // (the first wholly before the film's part: gone; the second's last five frames in)
        assert_eq!(out[0], 0.3);
        assert_eq!(out[4 * CHANNELS], 0.3);
        assert_eq!(out[5 * CHANNELS], 0.0);
        let mut mic: VecDeque<Piece> = [piece(0, 10, 0.2)].into();
        place(&mut mic, 0, &mut out);
        assert!((out[0] - 0.5).abs() < 1e-6 && (out[9 * CHANNELS] - 0.2).abs() < 1e-6);
        assert_eq!(to_i16(&[2.0, -2.0, 0.5]), vec![32767, -32767, 16384]);
    }

    #[test]
    fn packets_whose_moments_jitter_join_without_gaps_or_overlaps() {
        // (10 ms packets of a steady tone, each stamped up to 1 ms off: the film's sound has no
        // sample twice and none missing)
        let mut next = None;
        let mut q = VecDeque::new();
        let jitter = [0i64, 37, -41, 12, -48, 29, 0, -5, 44, -30];
        for (k, j) in jitter.iter().enumerate() {
            let at = join(&mut next, k as i64 * 480 + j, 480);
            assert_eq!(at, k as i64 * 480, "packet {k}");
            q.push_back(piece(at, 480, 0.25));
        }
        let mut out = vec![0.0; 4800 * CHANNELS];
        place(&mut q, 0, &mut out);
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 1e-6), "a gap or an overlap");
        // (a packet far from where the last ended, after a silence of loopback: its own moment)
        assert_eq!(join(&mut next, 4800 + 9600, 480), 4800 + 9600);
        assert_eq!(join(&mut next, 4800 + 9600 + 480 + 10, 480), 4800 + 9600 + 480);
    }

    /// Two hours of 10 ms packets from a device whose clock runs fast or slow (up to 100 parts
    /// in a million, moments jittering by a millisecond): the sound stays within `SLIP` and a
    /// little of its moments throughout, with no packet placed by its own moment (a jump: a
    /// gap or a second gone). Joined on alone, a fast clock was soon 40 ms and more behind.
    #[test]
    fn a_device_clock_that_drifts_stays_on_its_moments_for_hours() {
        let packets = 2 * 3600 * 100;
        for ppm in [100.0, -100.0, 50.0, -30.0, 0.0] {
            let mut track = Track::default();
            let mut old = None;
            let (mut worst, mut worst_old) = (0i64, 0i64);
            let mut held = 0i64;
            for k in 0..packets as i64 {
                // (the device's 480 frames take a little less or more than 10 ms of the computer's)
                let at = (k as f64 * 480.0 / (1.0 + ppm * 1e-6)).round() as i64 + (k * 7919 % 97 - 48);
                let was = track.next;
                let (place, bent) = track.join(at, 480);
                assert!(k == 0 || was == Some(place), "{ppm} ppm: packet {k} placed by its own moment");
                assert!(bent.abs() <= 1);
                held += bent;
                worst = worst.max((at - place).abs());
                worst_old = worst_old.max((at - join(&mut old, at, 480)).abs());
            }
            assert!(worst <= SLIP + 120, "{ppm} ppm: {:.1} ms off", worst as f64 / 48.0);
            assert_eq!(held, track.bent);
            if ppm == 100.0 {
                assert!(worst_old > 2 * RATE as i64 / 50, "joined alone it drifted {:.1} ms", worst_old as f64 / 48.0);
                // (left out: about the frames the fast clock gave too many, 0.72 s of two hours)
                assert!((-36_000..=-33_000).contains(&track.bent), "{}", track.bent);
            }
            if ppm == 0.0 {
                assert_eq!(track.bent, 0, "a true clock is left alone");
            }
        }
    }

    /// The echo's packets (issue #10) and a jittering device of packets of uneven length, ten
    /// minutes of each: nothing is bent, every packet follows the one before.
    #[test]
    fn packets_handed_over_at_once_or_jittering_are_never_bent() {
        let mut track = Track::default();
        let mut want = 0i64;
        for burst in 0..10 * 60 * 100 / 6i64 {
            let read = burst * 6 * 480;
            for _ in 0..6 {
                let (at, bent) = track.join(read + (burst % 2) * 7, 480);
                assert_eq!((at, bent), (want, 0), "burst {burst}");
                want += 480;
            }
        }
        let mut track = Track::default();
        let (mut frame, mut k) = (0i64, 0i64);
        while frame < 10 * 60 * RATE as i64 {
            let len = 440 + (k * 37 % 80);
            // (the first one on its moment: the rest follow it)
            let jitter = if k == 0 { 0 } else { (k * 7919 % 31) * 48 / 10 - 72 };
            assert_eq!(track.join(frame + jitter, len), (frame, 0), "packet {k}");
            frame += len;
            k += 1;
        }
    }

    /// A frame doubled or left out of a loud tone, where it changes least: the packet is that
    /// much longer or shorter and no step in it is larger than the tone's own (no click).
    #[test]
    fn a_bent_packet_has_no_click() {
        let tone: Vec<f32> = (0..480).flat_map(|n| {
            let v = 0.4 * (std::f64::consts::TAU * 440.0 * n as f64 / RATE as f64).sin() as f32;
            [v, v]
        }).collect();
        let step = |s: &[f32]| s.chunks_exact(CHANNELS).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
        let own = step(&tone);
        for k in [1i64, -1, 3, -3] {
            let b = bend(tone.clone(), k);
            assert_eq!(b.len() as i64, (480 + k) * CHANNELS as i64);
            assert!(step(&b) <= own * 1.05, "{k}: a step of {} in a tone of {own}", step(&b));
        }
        assert_eq!(bend(vec![0.0; 480 * CHANNELS], -2).len(), 478 * CHANNELS);
    }

    /// A source follows the default device of its own kind, in the role it opened it in: a
    /// headset plugged in as the speakers moves the computer's sound, not the microphone's, and
    /// not when it becomes only the device for calls.
    #[test]
    fn a_source_follows_its_own_default_device() {
        use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole, eMultimedia, eRender};
        assert!(concerns(eRender, eRender, eConsole));
        assert!(!concerns(eRender, eRender, eCommunications));
        assert!(!concerns(eRender, eRender, eMultimedia));
        assert!(!concerns(eRender, eCapture, eConsole));
        assert!(concerns(eCapture, eCapture, eConsole));
    }

    /// A recording that fails halfway drops its capture without stopping it: the sources stop
    /// all the same (the microphone is not left open), and one whose driver hangs holds the
    /// recording up no longer than `STOP_WAIT`.
    #[test]
    fn a_dropped_capture_stops_its_sources_and_a_hung_one_is_let_go() {
        use std::sync::atomic::AtomicUsize;
        let running = Arc::new(AtomicUsize::new(0));
        let make = |hangs: bool, release: Arc<AtomicBool>| {
            let stop = Arc::new(AtomicBool::new(false));
            let (st, run) = (stop.clone(), running.clone());
            run.fetch_add(1, Ordering::SeqCst);
            let t = std::thread::spawn(move || {
                while !(if hangs { release.load(Ordering::SeqCst) } else { st.load(Ordering::SeqCst) }) {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                run.fetch_sub(1, Ordering::SeqCst);
            });
            Capture { sources: vec![Source::new(MIC)], stop, threads: vec![t] }
        };
        let release = Arc::new(AtomicBool::new(false));
        // (dropped, as by a `?` in the recorder)
        drop(make(false, release.clone()));
        assert_eq!(running.load(Ordering::SeqCst), 0, "a source still running");
        // (a driver that never returns: stopping gives up after `STOP_WAIT`)
        let hung = make(true, release.clone());
        let t0 = std::time::Instant::now();
        hung.stop();
        let took = t0.elapsed();
        assert!(took >= STOP_WAIT && took < STOP_WAIT + std::time::Duration::from_millis(500), "{took:?}");
        release.store(true, Ordering::SeqCst);
        assert!(wait_for(|| running.load(Ordering::SeqCst) == 0, std::time::Duration::from_secs(1)));
    }

    #[test]
    fn computer_sound_comes_from_one_endpoint() {
        assert!(!PROCESS_LOOPBACK, "the echo of issue #10");
    }

    /// Packets handed over several at once, all with about the moment they were read: they follow
    /// one another and none lies over another, so nothing is heard twice (the echo of issue #10).
    #[test]
    fn packets_handed_over_at_once_are_not_heard_twice() {
        let mut next = None;
        let mut q = VecDeque::new();
        let mut want = 0i64;
        // (five bursts of six 10 ms packets, each burst stamped as read: 60 ms of sound a time)
        for burst in 0..5i64 {
            let read = burst * 6 * 480;
            for _ in 0..6 {
                let at = join(&mut next, read + (burst % 2) * 7, 480);
                assert_eq!(at, want, "a packet out of its place");
                want += 480;
                q.push_back(piece(at, 480, 0.25));
            }
        }
        let mut out = vec![0.0; 5 * 6 * 480 * CHANNELS];
        place(&mut q, 0, &mut out);
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 1e-6), "a gap, or a part heard twice");
        // (a clock that started again, far back: that packet goes by its own moment)
        assert_eq!(join(&mut next, want - 2 * RATE as i64, 480), want - 2 * RATE as i64);
    }

    /// The computer's sound without Skyshot's own opens on this Windows, and its packets come
    /// with their moments, on the counter's clock, at the rate asked for. (Only counted: nothing
    /// of the sound is kept. Run by hand: `cargo test --release -- --ignored all_but_skyshot`.)
    #[test]
    #[ignore]
    fn all_but_skyshot_opens_and_its_packets_have_their_moments() {
        let en = unsafe { enumerator() }.expect("COM");
        assert!(unsafe { all_but_skyshot() }.is_some(), "process loopback did not open");
        drop(en);
        let src = Source::new(SYSTEM);
        let stop = AtomicBool::new(false);
        let begun = now_100ns();
        std::thread::scope(|sc| {
            sc.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(1000));
                stop.store(true, Ordering::SeqCst);
            });
            unsafe { capture(&src, &stop, "", None) }.expect("captured");
        });
        let got = src.take();
        let frames: usize = got.iter().map(|p| p.samples.len() / CHANNELS).sum();
        let late = got.iter().filter(|p| p.at < begun.saturating_sub(5_000_000) || p.at > now_100ns()).count();
        eprintln!("{} packets, {frames} frames in about a second, {late} with a moment out of place", got.len());
        // (a second of 48 kHz, give or take what was still on its way)
        assert!(got.len() > 10 && (30_000..60_000).contains(&frames) && late == 0);
    }

    /// The computer's sound goes into the film when the speakers play it: what they say of
    /// their latency after the moment Windows mixed it, never before it and never absurdly late.
    #[test]
    fn the_computers_sound_is_placed_when_the_speakers_play_it() {
        assert_eq!(delay_of(0, 100_000), 100_000);
        assert_eq!(delay_of(120_000, 100_000), 220_000);
        assert_eq!(delay_of(-1, -1), 0);
        assert_eq!(delay_of(i64::MAX, i64::MAX), DELAY_MAX);
        // (a packet mixed at 1 s and heard 22 ms later lies 1056 frames further on in the film)
        let t0 = 1_000_000_000;
        assert_eq!(frame_of(t0 + 10_000_000 + delay_of(120_000, 100_000), t0, 0), 48_000 + 1056);
    }

    #[test]
    fn a_moment_falls_on_its_frame_with_the_pause_cut_out() {
        // (one second after the start: frame 48000; with half a second paused: 24000)
        let t0 = 1_000_000_000;
        assert_eq!(frame_of(t0 + 10_000_000, t0, 0), 48_000);
        assert_eq!(frame_of(t0 + 10_000_000, t0, 5_000_000), 24_000);
        assert_eq!(frame_of(t0 - 10_000_000, t0, 0), -48_000);
        // (and the counter's clock runs forward)
        let (a, b) = (now_100ns(), now_100ns());
        assert!(b >= a && a > 0);
    }
}

