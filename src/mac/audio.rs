//! Sound in recordings (Mac): what the computer plays and the microphone, both from
//! ScreenCaptureKit (the stream that films the screen hears them too), mixed into one AAC
//! track of the MP4. As on Windows (win/audio.rs): every packet carries the moment it was
//! heard, on the same clock as the picture's frames (the host clock), and is placed on the
//! film's own timeline at that moment (`Mix::place`). So a source that gives nothing leaves
//! silence, what comes too late for the part already written is dropped, two sources add up,
//! and the time of a pause is cut out of the sound as it is out of the picture (rec.rs
//! `Shared::film_at`).

use super::ffi::{CFRelease, CMSampleBuffer, CMTime, Ref};
use std::collections::VecDeque;
use std::ffi::c_void;

pub use crate::ui::recpill::{CHANNELS, RATE};
use crate::ui::recpill::{place, Piece, SOUND_BLOCK};
/// How long a part of the timeline stays open for packets still on their way: what is older is
/// written out (a microphone's packets come a little later than the computer's).
pub const OPEN_S: f64 = 0.3;

/// How far (samples) a packet's own moment may be from the end of the one before from the same
/// source and still be joined straight on to it: 20 ms. As on Windows (win/audio.rs `JOIN`):
/// the moments jitter a little, and packets each placed by its own overlap or leave gaps of a
/// few samples, heard as crackling. Further off (a silence, a drift that far), the packet goes
/// by its own moment again.
pub const JOIN: i64 = RATE as i64 / 50;

/// How far (samples) a packet's own moment may lie *before* where the last one from the same
/// source ended and still be joined on: 1 s. As on Windows (win/audio.rs `BEHIND`): sound runs
/// on, never back, so a packet stamped earlier than the end of the one before is the next piece
/// of the same sound. Placed by its stamp it would lie over the one before and be added to it,
/// heard twice as an echo (GitHub issue #10). Only a moment far back goes by itself.
pub const BEHIND: i64 = RATE as i64;

/// Where a packet of `len` samples goes whose own moment falls on `at`: straight after the one
/// before (`next`, where that one ended) when it is up to `JOIN` after it or up to `BEHIND`
/// before it, else at `at`. `next` becomes where this one ends.
pub fn join(next: &mut Option<i64>, at: i64, len: i64) -> i64 {
    let at = match *next {
        Some(n) if at - n <= JOIN && n - at <= BEHIND => n,
        _ => at,
    };
    *next = Some(at + len);
    at
}

/// How far after the moment it came a packet's own moment may lie (its end, seconds): a little,
/// for the clocks' rounding. Later is impossible: it was heard before it came.
pub const AHEAD_S: f64 = 0.05;
/// How long before the moment it came a packet's own moment may lie (its start, seconds).
pub const OLD_S: f64 = 0.5;

/// A packet's moment on the host clock, `heard` as it says plus `shift`, where that is possible:
/// it ended by `now` (when it came) and began no more than `OLD_S` before. As on Windows
/// (win/audio.rs `PacketClock`, issue #10): some devices stamp every packet seconds in the
/// future (or long past), and trusted, the whole track was moved by that, silent at the start
/// or lost. An impossible moment sets `shift` so the packet ends as it came; the packets after
/// keep their spacing by the same shift, until one is impossible again.
pub fn sane_moment(shift: &mut f64, heard: f64, now: f64, dur: f64) -> f64 {
    let h = heard + *shift;
    if h + dur > now + AHEAD_S || h < now - dur - OLD_S {
        *shift = now - dur - heard;
        return now - dur;
    }
    h
}

/// Give the mixer only the parts of this packet on the film, with each
/// part's own host time for mute clicks and film time for placement.
pub fn audible(
    heard: f64, zero: f64, pauses: &[(f64, f64)], open: Option<f64>, samples: &mut [f32],
    mut put: impl FnMut(f64, f64, &mut [f32]),
) {
    // The first stereo frame at each boundary. Converting once per click
    // also keeps both channels on the same side of a cut.
    let frames = samples.len() / CHANNELS;
    let edge = |t: f64| ((t - heard) * RATE as f64).round().clamp(0.0, frames as f64) as usize;
    let end = open.map(edge).unwrap_or(frames);
    let mut from = edge(zero);
    let mut cut = 0.0;
    let mut emit = |a: usize, b: usize, removed: f64| {
        if a < b {
            let host = heard + a as f64 / RATE as f64;
            put(host, (host - zero - removed).max(0.0), &mut samples[a * CHANNELS..b * CHANNELS]);
        }
    };
    for &(a, b) in pauses {
        if from >= end || edge(a) >= end {
            break;
        }
        emit(from, edge(a), cut);
        from = from.max(edge(b));
        cut += b - a;
    }
    emit(from, end, cut);
}

#[test]
fn one_sound_packet_can_cross_both_pause_clicks() {
    let at = |i: i32| 100.0 + i as f64 / RATE as f64;
    let frame = |t: f64| (t * RATE as f64).round() as i32;
    let take = |first: i32, pauses: &[(f64, f64)], open: Option<f64>| {
        let mut packet: Vec<f32> = (first..first + 10).flat_map(|x| [x as f32, -(x as f32)]).collect();
        let mut out = Vec::new();
        audible(at(first), at(0), pauses, open, &mut packet, |host, film, part| {
            for (i, pair) in part.chunks_exact(CHANNELS).enumerate() {
                assert_eq!(pair[0], -pair[1]);
                assert_eq!(frame(host - at(0)) + i as i32, pair[0] as i32);
                out.push((frame(film) + i as i32, pair[0] as i32));
            }
        });
        out
    };
    let cuts = [(at(2), at(4)), (at(6), at(7))];
    assert_eq!(take(0, &cuts, Some(at(9))), [(0, 0), (1, 1), (2, 4), (3, 5), (4, 7), (5, 8)], "paused samples reached the mixer");
    assert_eq!(take(3, &cuts, Some(at(6))), [(2, 4), (3, 5)]);
    assert_eq!(take(-3, &[], Some(at(2))), [(0, 0), (1, 1)]);
    assert!(take(1, &[], Some(at(1))).is_empty());
    assert_eq!(take(10, &cuts, None)[0], (7, 10));
}

/// The sound of a film still being made: two channels interleaved, from `start` (in samples
/// on the film's timeline: what is before it is written) on.
#[derive(Default)]
pub struct Mix {
    start: i64,
    // Keep the packets themselves. A gap needs no samples until it is written.
    buf: VecDeque<Piece>,
    /// The end of the latest packet placed (samples).
    pub latest: i64,
}

impl Mix {
    /// Adds a packet heard at `pos` (samples on the film's timeline), two channels
    /// interleaved, to whatever is there. What falls before `start` came too late: dropped.
    pub fn place(&mut self, pos: i64, samples: &[f32]) {
        let n = (samples.len() / CHANNELS) as i64;
        if n == 0 {
            return;
        }
        self.latest = self.latest.max(pos + n);
        let first = (self.start - pos).max(0);
        if first >= n {
            return;
        }
        self.buf.push_back(Piece {
            at: pos + first,
            samples: samples[first as usize * CHANNELS..].to_vec(),
        });
    }

    /// Takes up to a second of the sound before `upto`: where it was, and the samples
    /// (silence where nothing was heard). None when there is nothing to take.
    #[cfg(test)]
    pub fn take(&mut self, upto: i64) -> Option<(i64, Vec<f32>)> {
        self.try_take(upto, |at, v| Some((at, v.to_vec())))
    }

    /// Advance only once Core Media has taken this piece.
    pub fn try_take<T>(&mut self, upto: i64, accept: impl FnOnce(i64, &[f32]) -> Option<T>) -> Option<T> {
        if upto <= self.start {
            return None;
        }
        let at = self.start;
        let end = upto.min(at + SOUND_BLOCK);
        let mut out = vec![0.0; (end - at) as usize * CHANNELS];
        place(&mut self.buf, at, &mut out);
        for v in &mut out {
            *v = v.clamp(-1.0, 1.0);
        }
        let result = accept(at, &out);
        if result.is_some() {
            self.start = end;
        } else {
            self.buf.push_front(Piece { at, samples: out });
        }
        result
    }

    /// Where the written part ends (samples).
    pub fn written(&self) -> i64 {
        self.start
    }
}

/// Samples of `channels` channels at `rate` (interleaved), made two channels at `RATE`: one
/// channel goes to both, more than two keep the first two; another rate is met by drawing
/// straight lines between its samples.
pub fn to_film(samples: &[f32], channels: usize, rate: f64) -> Vec<f32> {
    if channels == 0 || samples.is_empty() || rate <= 0.0 {
        return Vec::new();
    }
    let frames = samples.len() / channels;
    let at = |f: usize, c: usize| samples[f * channels + c.min(channels - 1)];
    if (rate - RATE as f64).abs() < 0.5 {
        let mut out = Vec::with_capacity(frames * CHANNELS);
        for f in 0..frames {
            for c in 0..CHANNELS {
                out.push(at(f, c));
            }
        }
        return out;
    }
    let n = ((frames as f64) * RATE as f64 / rate).round() as usize;
    let mut out = Vec::with_capacity(n * CHANNELS);
    for i in 0..n {
        let src = i as f64 * rate / RATE as f64;
        let f = (src.floor() as usize).min(frames - 1);
        let g = (f + 1).min(frames - 1);
        let t = (src - f as f64) as f32;
        for c in 0..CHANNELS {
            out.push(at(f, c) * (1.0 - t) + at(g, c) * t);
        }
    }
    out
}

/// Core Audio's description of a stream of samples.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Asbd {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioBuffer {
    channels: u32,
    bytes: u32,
    data: *mut c_void,
}

/// An AudioBufferList with room for 8 buffers.
#[repr(C)]
struct BufferList {
    count: u32,
    buffers: [AudioBuffer; 8],
}

const FLAG_FLOAT: u32 = 1;
const FLAG_SIGNED: u32 = 4;
const FLAG_PACKED: u32 = 8;
const FLAG_NON_INTERLEAVED: u32 = 32;

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMSampleBufferGetPresentationTimeStamp(b: *mut CMSampleBuffer) -> CMTime;
    fn CMSampleBufferGetFormatDescription(b: *mut CMSampleBuffer) -> Ref;
    fn CMSampleBufferGetNumSamples(b: *mut CMSampleBuffer) -> isize;
    fn CMAudioFormatDescriptionGetStreamBasicDescription(d: Ref) -> *const Asbd;
    fn CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(b: *mut CMSampleBuffer, size_needed: *mut usize, list: *mut BufferList, size: usize, a: Ref, b2: Ref, flags: u32, block: *mut Ref) -> i32;
    fn CMAudioFormatDescriptionCreate(a: Ref, asbd: *const Asbd, layout_size: usize, layout: *const c_void, magic_size: usize, magic: *const c_void, ext: Ref, out: *mut Ref) -> i32;
    fn CMBlockBufferCreateWithMemoryBlock(a: Ref, mem: *mut c_void, len: usize, block_alloc: Ref, custom: *const c_void, offset: usize, data_len: usize, flags: u32, out: *mut Ref) -> i32;
    fn CMBlockBufferReplaceDataBytes(src: *const c_void, dest: Ref, offset: usize, len: usize) -> i32;
    fn CMAudioSampleBufferCreateReadyWithPacketDescriptions(a: Ref, data: Ref, fmt: Ref, n: isize, pts: CMTime, packets: *const c_void, out: *mut Ref) -> i32;
    fn CMClockGetHostTimeClock() -> Ref;
    fn CMSyncConvertTime(t: CMTime, from: Ref, to: Ref) -> CMTime;
    fn CMClockGetTime(clock: Ref) -> CMTime;
}

/// Seconds of a time of Core Media; None when it is not a valid time.
pub fn secs(t: CMTime) -> Option<f64> {
    (t.flags & 1 != 0 && t.timescale > 0).then(|| t.value as f64 / t.timescale as f64)
}

/// The host clock now (seconds): the clock ScreenCaptureKit stamps its frames and sound with.
pub fn host_now() -> f64 {
    unsafe { secs(CMClockGetTime(CMClockGetHostTimeClock())).unwrap_or(0.0) }
}

/// When a buffer of the stream was taken (seconds on the host clock).
pub unsafe fn heard_at(buf: *mut CMSampleBuffer) -> Option<f64> {
    secs(CMSampleBufferGetPresentationTimeStamp(buf))
}

/// When a buffer was taken whose moment is told on `clock` (a capture session's own, mic.rs),
/// brought to the host clock (seconds). A null clock is the host clock.
pub unsafe fn heard_on(buf: *mut CMSampleBuffer, clock: Ref) -> Option<f64> {
    let t = CMSampleBufferGetPresentationTimeStamp(buf);
    if clock.is_null() {
        return secs(t);
    }
    secs(CMSyncConvertTime(t, clock, CMClockGetHostTimeClock()))
}

/// The samples of a buffer of sound, made two channels at `RATE` (float, interleaved). None
/// for what is not linear PCM of 16-bit integers or 32-bit floats.
pub unsafe fn samples_of(buf: *mut CMSampleBuffer) -> Option<Vec<f32>> {
    let desc = CMSampleBufferGetFormatDescription(buf);
    if desc.is_null() {
        return None;
    }
    let asbd = *CMAudioFormatDescriptionGetStreamBasicDescription(desc).as_ref()?;
    if asbd.format_id != u32::from_be_bytes(*b"lpcm") || asbd.channels_per_frame == 0 {
        return None;
    }
    let float = asbd.format_flags & FLAG_FLOAT != 0 && asbd.bits_per_channel == 32;
    let int16 = asbd.format_flags & FLAG_SIGNED != 0 && asbd.bits_per_channel == 16;
    if !float && !int16 {
        return None;
    }
    let frames = CMSampleBufferGetNumSamples(buf).max(0) as usize;
    // (asked first how large the list must be: exactly that, or it is refused)
    let mut need = 0usize;
    let mut block: Ref = std::ptr::null();
    CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(buf, &mut need, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null(), 0, std::ptr::null_mut());
    if need == 0 || need > std::mem::size_of::<BufferList>() {
        return None;
    }
    let mut list = BufferList { count: 0, buffers: [AudioBuffer { channels: 0, bytes: 0, data: std::ptr::null_mut() }; 8] };
    let err = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(buf, std::ptr::null_mut(), &mut list, need, std::ptr::null(), std::ptr::null(), 0, &mut block);
    if err != 0 {
        return None;
    }
    let ch = asbd.channels_per_frame as usize;
    let planar = asbd.format_flags & FLAG_NON_INTERLEAVED != 0;
    let read = |b: &AudioBuffer, i: usize| -> f32 {
        if float {
            *(b.data as *const f32).add(i)
        } else {
            *(b.data as *const i16).add(i) as f32 / 32768.0
        }
    };
    let width = if float { 4 } else { 2 };
    let mut inter = vec![0f32; frames * ch];
    let count = (list.count as usize).min(8);
    if planar {
        for c in 0..ch.min(count) {
            let b = &list.buffers[c];
            let n = (b.bytes as usize / width).min(frames);
            if b.data.is_null() {
                continue;
            }
            for f in 0..n {
                inter[f * ch + c] = read(b, f);
            }
        }
    } else if count > 0 && !list.buffers[0].data.is_null() {
        let b = &list.buffers[0];
        let n = (b.bytes as usize / width).min(frames * ch);
        for i in 0..n {
            inter[i] = read(b, i);
        }
    }
    if !block.is_null() {
        CFRelease(block);
    }
    Some(to_film(&inter, ch, asbd.sample_rate))
}

/// For the tests: what a buffer of sound says of itself.
pub unsafe fn describe(buf: *mut CMSampleBuffer) -> String {
    let desc = CMSampleBufferGetFormatDescription(buf);
    let Some(a) = (!desc.is_null()).then(|| CMAudioFormatDescriptionGetStreamBasicDescription(desc)).and_then(|p| p.as_ref().copied()) else { return "no format".into() };
    let mut need = 0usize;
    CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(buf, &mut need, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null(), 0, std::ptr::null_mut());
    let mut list = BufferList { count: 0, buffers: [AudioBuffer { channels: 0, bytes: 0, data: std::ptr::null_mut() }; 8] };
    let mut block: Ref = std::ptr::null();
    let err = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(buf, std::ptr::null_mut(), &mut list, need.min(std::mem::size_of::<BufferList>()), std::ptr::null(), std::ptr::null(), 0, &mut block);
    if !block.is_null() {
        CFRelease(block);
    }
    format!("{} Hz, {:?}, flags {:#x}, {} bits, {} ch, {} frames; the list ({need} bytes): error {err}, {} buffers, first {} bytes", a.sample_rate, String::from_utf8_lossy(&a.format_id.to_be_bytes()), a.format_flags, a.bits_per_channel, a.channels_per_frame, CMSampleBufferGetNumSamples(buf), list.count, list.buffers[0].bytes)
}

/// The format of what is handed to the encoder: two channels of 32-bit floats, interleaved,
/// at `RATE` (made once; never let go).
pub fn film_format() -> Option<Ref> {
    static FORMAT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *FORMAT.get_or_init(|| unsafe {
        let asbd = Asbd {
            sample_rate: RATE as f64,
            format_id: u32::from_be_bytes(*b"lpcm"),
            format_flags: FLAG_FLOAT | FLAG_PACKED,
            bytes_per_packet: 4 * CHANNELS as u32,
            frames_per_packet: 1,
            bytes_per_frame: 4 * CHANNELS as u32,
            channels_per_frame: CHANNELS as u32,
            bits_per_channel: 32,
            reserved: 0,
        };
        let mut out: Ref = std::ptr::null();
        if CMAudioFormatDescriptionCreate(std::ptr::null(), &asbd, 0, std::ptr::null(), 0, std::ptr::null(), std::ptr::null(), &mut out) == 0 {
            out as usize
        } else {
            0
        }
    });
    (p != 0).then_some(p as Ref)
}

/// A buffer for the encoder holding `samples` (two channels interleaved), at `at` samples on
/// the film's timeline. The caller lets it go (`CFRelease`).
pub unsafe fn film_buffer(at: i64, samples: &[f32]) -> Option<Ref> {
    let fmt = film_format()?;
    let len = std::mem::size_of_val(samples);
    if len == 0 {
        return None;
    }
    let mut block: Ref = std::ptr::null();
    // (kCMBlockBufferAssureMemoryNowFlag: the memory is there at once)
    if CMBlockBufferCreateWithMemoryBlock(std::ptr::null(), std::ptr::null_mut(), len, std::ptr::null(), std::ptr::null(), 0, len, 1, &mut block) != 0 || block.is_null() {
        return None;
    }
    if CMBlockBufferReplaceDataBytes(samples.as_ptr() as *const c_void, block, 0, len) != 0 {
        CFRelease(block);
        return None;
    }
    let pts = CMTime { value: at, timescale: RATE as i32, flags: 1, epoch: 0 };
    let mut out: Ref = std::ptr::null();
    let err = CMAudioSampleBufferCreateReadyWithPacketDescriptions(std::ptr::null(), block, fmt, (samples.len() / CHANNELS) as isize, pts, std::ptr::null(), &mut out);
    CFRelease(block);
    (err == 0 && !out.is_null()).then_some(out)
}

/// Asks macOS for the microphone, if it has not been asked yet (its own question; nothing when
/// it was answered before).
pub fn ask_microphone() {
    use objc2::{class, msg_send};
    unsafe {
        let media = objc2_foundation::NSString::from_str("soun");
        // (0: not asked yet)
        let status: isize = msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*media];
        if status == 0 {
            let done = block2::RcBlock::new(|_granted: objc2::runtime::Bool| {});
            let _: () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: &*media, completionHandler: &*done];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, v: f32) -> Vec<f32> {
        vec![v; n * CHANNELS]
    }

    #[test]
    fn a_refused_sound_buffer_can_be_written_again_at_the_same_time() {
        let mut mix = Mix::default();
        let block = vec![0.25; 960];
        mix.place(0, &block);
        assert!(mix.try_take(480, |_, _| None::<()>).is_none());
        assert_eq!(mix.written(), 0);
        assert_eq!(mix.take(480), Some((0, block)));
        assert!(mix.take(480).is_none());
    }

    #[test]
    fn a_gap_keeps_only_the_sound_until_it_is_written() {
        let mut m = Mix::default();
        let second = RATE as i64;
        let last = 4 * second;
        m.place(last - 2, &tone(5, 0.5));
        assert!(m.buf.len() <= RATE as usize * CHANNELS, "queued the entire silent gap");
        m.place(second, &tone(1, 0.25));
        let mut heard = Vec::new();
        let mut next = 0;
        while let Some((at, out)) = m.take(last + 5) {
            assert_eq!(at, next);
            assert!(out.len() <= RATE as usize * CHANNELS, "allocated the entire silent gap");
            next += (out.len() / CHANNELS) as i64;
            for (i, pair) in out.chunks_exact(CHANNELS).enumerate() {
                if pair[0] != 0.0 {
                    assert_eq!(pair[0], pair[1]);
                    heard.push((at + i as i64, pair[0]));
                }
            }
        }
        assert_eq!(next, last + 5);
        assert_eq!(heard, [(second, 0.25), (last - 2, 0.5), (last - 1, 0.5), (last, 0.5), (last + 1, 0.5), (last + 2, 0.5)]);
    }

    #[test]
    fn silence_is_written_in_pieces_even_if_no_source_has_started() {
        let mut m = Mix::default();
        let (_, out) = m.take(4 * RATE as i64).unwrap();
        assert!(out.len() <= RATE as usize * CHANNELS, "allocated the entire silent gap");
    }

    #[test]
    fn silence_where_nothing_was_heard() {
        let mut m = Mix::default();
        m.place(10, &tone(5, 0.5));
        let (at, out) = m.take(20).unwrap();
        assert_eq!(at, 0);
        assert_eq!(out.len(), 20 * CHANNELS);
        assert!(out[..10 * CHANNELS].iter().all(|v| *v == 0.0));
        assert!(out[10 * CHANNELS..15 * CHANNELS].iter().all(|v| *v == 0.5));
        assert!(out[15 * CHANNELS..].iter().all(|v| *v == 0.0));
        assert_eq!((m.written(), m.latest), (20, 15));
    }

    #[test]
    fn what_came_too_late_is_dropped_and_two_sources_add_up() {
        let mut m = Mix::default();
        m.take(10);
        // (half of it before the written part: only the rest counts)
        m.place(5, &tone(10, 0.25));
        m.place(12, &tone(4, 0.25));
        m.place(30, &tone(1, 0.9)); // (from a later moment: waits)
        let (at, out) = m.take(20).unwrap();
        assert_eq!(at, 10);
        assert_eq!(out[0], 0.25); // (10: only the first)
        assert_eq!(out[2 * CHANNELS], 0.5); // (12: both)
        assert_eq!(out[6 * CHANNELS], 0.0); // (16: neither)
        let (_, rest) = m.take(31).unwrap();
        assert_eq!(rest[10 * CHANNELS], 0.9);
        // (loud sources together are clipped, not wrapped)
        m.place(31, &tone(2, 0.8));
        m.place(31, &tone(2, 0.8));
        assert_eq!(m.take(33).unwrap().1[0], 1.0);
        assert!(m.take(33).is_none());
    }

    #[test]
    fn packets_whose_moments_jitter_join_without_gaps_or_overlaps() {
        let mut next = None;
        let mut m = Mix::default();
        let jitter = [0i64, 37, -41, 12, -48, 29, 0, -5, 44, -30];
        for (k, j) in jitter.iter().enumerate() {
            let at = join(&mut next, k as i64 * 480 + j, 480);
            assert_eq!(at, k as i64 * 480, "packet {k}");
            m.place(at, &tone(480, 0.25));
        }
        assert!(m.take(4800).unwrap().1.iter().all(|v| (*v - 0.25).abs() < 1e-6), "a gap or an overlap");
        // (far from where the last ended, after a silence: its own moment)
        assert_eq!(join(&mut next, 4800 + 9600, 480), 4800 + 9600);
        assert_eq!(join(&mut next, 4800 + 9600 + 480 + 10, 480), 4800 + 9600 + 480);
    }

    #[test]
    fn packets_handed_over_at_once_are_not_heard_twice() {
        let mut next = None;
        let mut m = Mix::default();
        let mut want = 0i64;
        // (five bursts of six 10 ms packets, each burst stamped about when it was read)
        for burst in 0..5i64 {
            let read = burst * 6 * 480;
            for _ in 0..6 {
                let at = join(&mut next, read + (burst % 2) * 7, 480);
                assert_eq!(at, want, "a packet out of its place");
                want += 480;
                m.place(at, &tone(480, 0.25));
            }
        }
        let (_, out) = m.take(want).unwrap();
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 1e-6), "a gap, or a part heard twice");
        // (a clock that started again, far back: that packet goes by its own moment)
        assert_eq!(join(&mut next, want - 2 * RATE as i64, 480), want - 2 * RATE as i64);
    }

    #[test]
    fn impossible_moments_are_moved_to_when_the_packets_came_and_keep_their_spacing() {
        // (as it should be: 20 ms packets, each come 30 ms after it began: kept as they say)
        let mut shift = 0.0;
        for k in 0..5 {
            let at = 10.0 + k as f64 * 0.02;
            assert_eq!(sane_moment(&mut shift, at, at + 0.03, 0.02), at);
        }
        assert_eq!(shift, 0.0);
        // (stamped 4.171 s in the future, as Windows saw: moved to end as each came, spaced)
        let mut shift = 0.0;
        let first = sane_moment(&mut shift, 14.271, 10.12, 0.02);
        assert!((first - 10.10).abs() < 1e-9);
        for k in 1..5 {
            let h = sane_moment(&mut shift, 14.271 + k as f64 * 0.02, 10.12 + k as f64 * 0.02 + 0.004 * (k % 2) as f64, 0.02);
            assert!((h - (10.10 + k as f64 * 0.02)).abs() < 1e-9, "packet {k} at {h}");
        }
        // (stamped long ago: moved too)
        let mut shift = 0.0;
        assert!((sane_moment(&mut shift, 3.0, 10.0, 0.02) - 9.98).abs() < 1e-9);
    }

    #[test]
    fn one_channel_and_another_rate_become_the_films() {
        assert_eq!(to_film(&[0.1, 0.2], 1, 48_000.0), vec![0.1, 0.1, 0.2, 0.2]);
        assert_eq!(to_film(&[0.1, 0.2, 0.3, 0.9, 0.9, 0.9], 3, 48_000.0), vec![0.1, 0.2, 0.9, 0.9]);
        // (24 kHz: twice as many samples, the new ones half way between)
        let up = to_film(&[0.0, 0.0, 1.0, 1.0], 2, 24_000.0);
        assert_eq!(up.len(), 4 * CHANNELS);
        assert_eq!(up[CHANNELS], 0.5);
        let down = to_film(&vec![0.3; 441 * 2], 2, 44_100.0);
        assert_eq!(down.len(), 480 * CHANNELS);
    }
}
