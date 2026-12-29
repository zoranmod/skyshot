//! Reading and cutting an MP4 with Media Foundation, for trimming a recording (trim.rs): how
//! long it is and where its key frames are, its picture at a moment, and a part of it written
//! into a new file with its frames as they are (nothing is decoded and encoded again). Every
//! function here is called on a thread of its own, never on the one that owns the windows.

use crate::output::Image;
use crate::trim::Clip;
use std::path::Path;
use windows::core::{Result, GUID, HSTRING, PROPVARIANT};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const END: u32 = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;
/// Media Foundation counts time in units of 100 nanoseconds.
const MS: i64 = 10_000;

/// COM started on this thread, for as long as this is held: what came of it goes first.
/// (A thread that already has COM in another mode keeps it; then it is not let go here.)
pub(super) struct Com(bool);

impl Com {
    pub fn start() -> Com {
        Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Runs `f` with Media Foundation started on this thread.
pub(super) fn with_mf<T>(f: impl FnOnce() -> Result<T>) -> Option<T> {
    let _com = Com::start();
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).ok()?;
        let r = f();
        let _ = MFShutdown();
        r.ok()
    }
}

/// A reader of the film's picture track: its samples as they are in the file, or (`decode`)
/// as pictures.
unsafe fn reader(path: &Path, decode: bool) -> Result<IMFSourceReader> {
    let url = HSTRING::from(path.as_os_str());
    let r = if decode {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::from_win32)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        MFCreateSourceReaderFromURL(&url, &attrs)?
    } else {
        MFCreateSourceReaderFromURL(&url, None::<&IMFAttributes>)?
    };
    r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
    r.SetStreamSelection(VIDEO, true)?;
    Ok(r)
}

const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// A reader of the film's sound track as it is in the file; None when it has no sound. (One that
/// has some which cannot be read is an error: what is made of it would be silent.)
unsafe fn sound_reader(path: &Path) -> Result<Option<IMFSourceReader>> {
    let r = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None::<&IMFAttributes>)?;
    r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
    match r.SetStreamSelection(AUDIO, true) {
        Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER => return Ok(None),
        done => done?,
    }
    #[cfg(test)]
    if NO_SOUND.get() {
        return Err(MF_E_INVALIDMEDIATYPE.into());
    }
    r.GetNativeMediaType(AUDIO, 0)?;
    Ok(Some(r))
}

/// The next sample of the picture track and its time; None at the end.
unsafe fn next(r: &IMFSourceReader) -> Result<Option<(i64, IMFSample)>> {
    loop {
        let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
        r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
        if let Some(s) = sample {
            return Ok(Some((ts, s)));
        }
        if flags & END != 0 {
            return Ok(None);
        }
        // (a sample that is none without the end: a gap in the stream; the next is asked for)
    }
}

unsafe fn seek(r: &IMFSourceReader, at: i64) -> Result<()> {
    r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at.max(0)))
}

/// The film's length and size, and where its key frames are. None when it cannot be read.
pub fn clip(path: &Path) -> Option<Clip> {
    clip_frames(path).map(|(c, _)| c)
}

/// The same, with where each of the film's pictures begins (in milliseconds): a film can be
/// cut to end after any of them.
pub fn clip_frames(path: &Path) -> Option<(Clip, Vec<u64>)> {
    with_mf(|| unsafe {
        let r = reader(path, false)?;
        let size = r.GetNativeMediaType(VIDEO, 0)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (mut base, mut end, mut keys, mut frames) = (None, 0i64, Vec::new(), Vec::new());
        while let Some((ts, s)) = next(&r)? {
            let base = *base.get_or_insert(ts);
            frames.push(((ts - base) / MS).max(0) as u64);
            if s.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0 {
                keys.push(((ts - base) / MS).max(0) as u64);
            }
            end = end.max(ts - base + s.GetSampleDuration().unwrap_or(0).max(0));
        }
        if keys.is_empty() || end <= 0 {
            return Err(windows::core::Error::from_win32());
        }
        keys.dedup();
        frames.sort_unstable();
        frames.dedup();
        Ok((Clip { len_ms: (end / MS) as u64, w: (size >> 32) as u32, h: size as u32, keys }, frames))
    })
}

/// Size the picture only after checking its rows against the decoded sample.
fn raster_bytes(w: usize, h: usize, row: usize, bytes: usize) -> Option<usize> {
    (w > 0 && h > 0 && w <= row / 4 && h <= bytes / row).then(|| w * h * 4)
}

#[test]
fn a_short_sample_cannot_choose_the_allocation_from_its_header() {
    assert_eq!(raster_bytes(1 << 31, 1 << 31, 4, 4), None);
    assert_eq!(raster_bytes(640, 360, 0, 4), None);
    assert_eq!(raster_bytes(2, 2, 12, 23), None);
    assert_eq!(raster_bytes(2, 2, 12, 24), Some(16));
}

/// A sample of pictures turned into an Image (RGB32 rows, `stride` bytes apart, bottom row
/// first when it is below nothing).
unsafe fn image_of(sample: &IMFSample, w: usize, h: usize, stride: i32) -> Result<Image> {
    let buf = sample.ConvertToContiguousBuffer()?;
    let (mut p, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
    buf.Lock(&mut p, None, Some(&mut len))?;
    let row = stride.unsigned_abs() as usize;
    let Some(bytes) = raster_bytes(w, h, row, len as usize).filter(|_| !p.is_null()) else {
        let _ = buf.Unlock();
        return Err(windows::core::Error::from_win32());
    };
    let mut px = vec![0u8; bytes];
    {
        let src = std::slice::from_raw_parts(p, len as usize);
        for y in 0..h {
            let from = if stride < 0 { h - 1 - y } else { y } * row;
            px[y * w * 4..(y + 1) * w * 4].copy_from_slice(&src[from..from + w * 4]);
        }
        for a in px.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
    }
    let _ = buf.Unlock();
    Ok(Image { w: w as u32, h: h as u32, px })
}

#[cfg(test)]
thread_local! {
    pub(super) static SLOW_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Plays the film from `start_ms` to `end_ms`: each of its pictures in that part with the
/// moment it begins, at its own time. Stops when `stop` is set, or when `each` says false.
pub fn play(path: &Path, start_ms: u64, end_ms: u64, stop: &std::sync::atomic::AtomicBool, mut each: impl FnMut(u64, Image) -> bool) {
    use std::sync::atomic::Ordering;
    let _ = with_mf(|| unsafe {
        let base = match next(&reader(path, false)?)? {
            Some((ts, _)) => ts,
            None => return Ok(()),
        };
        let r = reader(path, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(VIDEO, None, &want)?;
        let got = r.GetCurrentMediaType(VIDEO)?;
        let size = got.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        let stride = got.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((w * 4) as i32);
        seek(&r, base + start_ms as i64 * MS)?;
        // Sound starts in parallel. Always show the first picture, then catch up on that clock.
        let t0 = std::time::Instant::now();
        let mut shown = false;
        #[cfg(test)]
        if SLOW_START.take() {
            // Longer than an entire short selection and the lateness allowed for a frame.
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        while let Some((ts, sample)) = next(&r)? {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let at = ((ts - base) / MS).max(0) as u64;
            if at < start_ms {
                continue;
            }
            if at >= end_ms {
                break;
            }
            let due = std::time::Duration::from_millis(at - start_ms);
            if !crate::trim::wait_till(t0, due, stop) {
                return Ok(());
            }
            // (a picture the window would show too late is skipped, so that it keeps time)
            if shown && t0.elapsed() > due + crate::trim::MAX_LATE {
                continue;
            }
            if !each(at, image_of(&sample, w, h, stride)?) {
                return Ok(());
            }
            shown = true;
        }
        if shown {
            crate::trim::wait_till(t0, std::time::Duration::from_millis(end_ms.saturating_sub(start_ms)), stop);
        }
        Ok(())
    });
}

/// Plays the film's sound from `start_ms` to `end_ms` on the speakers, beside `play`'s pictures
/// (started at the same moment, it keeps with them over a part of a film): nothing for a film
/// without sound. Stops when `stop` is set.
pub fn play_sound(path: &Path, start_ms: u64, end_ms: u64, stop: &std::sync::atomic::AtomicBool) {
    use std::sync::atomic::Ordering;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    let _ = with_mf(|| unsafe {
        let Some(r) = sound_reader(path)? else { return Ok(()) };
        // (the same clock as the pictures: their first moment is the film's start)
        let base = match next(&reader(path, false)?)? {
            Some((ts, _)) => ts,
            None => return Ok(()),
        };
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        r.SetCurrentMediaType(AUDIO, None, &want)?;
        let got = r.GetCurrentMediaType(AUDIO)?;
        let (rate, ch) = (got.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, got.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as u16);
        seek(&r, base + start_ms as i64 * MS)?;
        let (from, to) = (base + start_ms as i64 * MS, base + end_ms as i64 * MS);
        // The speakers: Windows converts the film's sound to what they take.
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = en.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let fmt = WAVEFORMATEX { wFormatTag: 3, nChannels: ch, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 4 * ch as u32, nBlockAlign: 4 * ch, wBitsPerSample: 32, cbSize: 0 };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &fmt, None)?;
        let out: IAudioRenderClient = client.GetService()?;
        let room = client.GetBufferSize()?;
        let mut started = false;
        'film: loop {
            let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
            r.ReadSample(AUDIO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
            let Some(s) = sample else {
                if flags & END != 0 {
                    break;
                }
                continue;
            };
            if ts >= to {
                break;
            }
            let buf = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut p, None, Some(&mut n))?;
            let all = std::slice::from_raw_parts(p as *const f32, n as usize / 4).to_vec();
            buf.Unlock()?;
            // (the part of the first sample before the start is left out, and of the last one
            // what lies past the end)
            let per = ch as i64;
            let skip = if ts < from { (((from - ts) * rate as i64 / 10_000_000) * per).min(all.len() as i64) as usize } else { 0 };
            let keep = (((to - ts) * rate as i64 / 10_000_000) * per).clamp(0, all.len() as i64) as usize;
            let mut left = &all[skip.min(keep)..keep];
            while !left.is_empty() {
                if stop.load(Ordering::SeqCst) {
                    break 'film;
                }
                let free = room - client.GetCurrentPadding()?;
                let frames = (free as usize).min(left.len() / ch as usize);
                if frames == 0 {
                    if !started {
                        client.Start()?;
                        started = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                }
                let dst = out.GetBuffer(frames as u32)?;
                std::ptr::copy_nonoverlapping(left.as_ptr(), dst as *mut f32, frames * ch as usize);
                out.ReleaseBuffer(frames as u32, 0)?;
                left = &left[frames * ch as usize..];
                if !started {
                    client.Start()?;
                    started = true;
                }
            }
        }
        // (what is still in the speakers' buffer plays out, unless it was stopped)
        while started && !stop.load(Ordering::SeqCst) && client.GetCurrentPadding()? > 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = client.Stop();
        Ok(())
    });
}

/// The film's picture at `ms` from its beginning.
pub fn frame(path: &Path, ms: u64) -> Option<Image> {
    with_mf(|| unsafe {
        // (where the film's first sample stands in its own time)
        let base = match next(&reader(path, false)?)? {
            Some((ts, _)) => ts,
            None => return Err(windows::core::Error::from_win32()),
        };
        let r = reader(path, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(VIDEO, None, &want)?;
        let got = r.GetCurrentMediaType(VIDEO)?;
        let size = got.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        // (the rows' order and length: a stride below nothing means the bottom row first)
        let stride = got.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((w * 4) as i32);
        let target = base + ms as i64 * MS;
        seek(&r, target)?;
        // The last picture that begins at or before the moment (the reader starts at the key
        // frame before it and the pictures up to it are read through).
        let mut shown: Option<IMFSample> = None;
        while let Some((ts, s)) = next(&r)? {
            if ts > target && shown.is_some() {
                break;
            }
            shown = Some(s);
            if ts >= target {
                break;
            }
        }
        let sample = shown.ok_or_else(windows::core::Error::from_win32)?;
        image_of(&sample, w, h, stride)
    })
}

/// The film's sound passed on untouched to a new one, as far as it is asked for.
struct Passing {
    from: IMFSourceReader,
    to: u32,
    base: i64,
    /// The one read last, when it belongs to a later moment than was reached.
    held: Option<(i64, IMFSample)>,
    ended: bool,
}

impl Passing {
    /// Writes the sound up to `until` of the new film (which begins at `base` of the other).
    unsafe fn on(&mut self, writer: &IMFSinkWriter, until: i64) -> Result<()> {
        while !self.ended {
            let (ts, s) = match self.held.take() {
                Some(h) => h,
                None => {
                    let (mut flags, mut ts, mut s) = (0u32, 0i64, None);
                    self.from.ReadSample(AUDIO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut s))?;
                    self.ended = flags & END != 0;
                    let Some(s) = s else { continue };
                    (ts - self.base, s)
                }
            };
            if ts >= until {
                self.held = Some((ts, s));
                return Ok(());
            }
            if ts >= 0 {
                s.SetSampleTime(ts)?;
                writer.WriteSample(self.to, &s)?;
                #[cfg(test)]
                GIVEN.with_borrow_mut(|g| g.push((true, ts)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    /// What the last `cut` gave its writer, in order: a picture or (true) a stretch of sound, and
    /// when it begins.
    pub(super) static GIVEN: std::cell::RefCell<Vec<(bool, i64)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// A film's sound cannot be read.
    pub(super) static NO_SOUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Writes the part of the film from `start_ms` to `end_ms` (both where `clip` said a cut may
/// fall) into a new file, its frames as they are. False when it could not be done; then no
/// file is left. A file that already has the name is somebody's and is left alone.
pub fn cut(from: &Path, to: &Path, start_ms: u64, end_ms: u64) -> bool {
    // (the name is taken first, by making the file: only then is it written over)
    if std::fs::OpenOptions::new().write(true).create_new(true).open(to).is_err() {
        return false;
    }
    let done = with_mf(|| unsafe {
        let r = reader(from, false)?;
        let native = r.GetNativeMediaType(VIDEO, 0)?;
        let base = match next(&r)? {
            Some((ts, _)) => ts,
            None => return Err(windows::core::Error::from_win32()),
        };
        #[cfg(test)]
        GIVEN.take();
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::from_win32)?;
        attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(to.as_os_str()), None, &attrs)?;
        let stream = writer.AddStream(&native)?;
        // (the same kind going in as coming out: the writer passes the frames on untouched)
        writer.SetInputMediaType(stream, &native, None)?;
        // The sound, when the film has it: passed on untouched as well, for the same part.
        let mut sound = None;
        if let Some(a) = sound_reader(from)? {
            let kind = a.GetNativeMediaType(AUDIO, 0)?;
            let s = writer.AddStream(&kind)?;
            writer.SetInputMediaType(s, &kind, None)?;
            sound = Some((a, s));
        }
        writer.BeginWriting()?;
        crate::trim::hide_part(to);
        seek(&r, base + start_ms as i64 * MS)?;
        // (the first picture's moment, and what passes the sound on from there)
        let mut begun: Option<(i64, Option<Passing>)> = None;
        while let Some((ts, s)) = next(&r)? {
            let at = ((ts - base) / MS).max(0) as u64;
            if at < start_ms {
                continue;
            }
            if at >= end_ms {
                break;
            }
            // (the film begins with a key frame, or it cannot be shown)
            if begun.is_none() {
                if s.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) == 0 {
                    continue;
                }
                if let Some((a, _)) = &sound {
                    seek(a, ts)?;
                }
                begun = Some((ts, sound.take().map(|(from, to)| Passing { from, to, base: ts, held: None, ended: false })));
            }
            let Some((first, sound)) = &mut begun else { continue };
            // (the sound up to this picture before it: the writer keeps in memory what waits for
            // the other, and that was every picture of the film)
            if let Some(a) = sound {
                a.on(&writer, ts - *first)?;
            }
            s.SetSampleTime(ts - *first)?;
            writer.WriteSample(stream, &s)?;
            #[cfg(test)]
            GIVEN.with_borrow_mut(|g| g.push((false, ts - *first)));
        }
        let Some((first, sound)) = begun else { return Err(windows::core::Error::from_win32()) };
        if let Some(mut a) = sound {
            a.on(&writer, base + end_ms as i64 * MS - first)?;
        }
        writer.Finalize()
    })
    .is_some();
    // (and it must read back as a film: a file that does not is not handed over)
    let good = done && clip(to).map(|c| c.len_ms > 0).unwrap_or(false);
    if !good {
        let _ = std::fs::remove_file(to);
    }
    good
}

/// Tests: the film's sound, its first channel, decoded (-1 to 1), and its rate.
#[cfg(test)]
pub fn sound_samples(path: &Path) -> Option<(Vec<f32>, u32)> {
    with_mf(|| unsafe {
        let url = HSTRING::from(path.as_os_str());
        let a = MFCreateSourceReaderFromURL(&url, None::<&IMFAttributes>)?;
        a.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        a.SetStreamSelection(AUDIO, true)?;
        let pcm = MFCreateMediaType()?;
        pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        a.SetCurrentMediaType(AUDIO, None, &pcm)?;
        let got = a.GetCurrentMediaType(AUDIO)?;
        let (rate, ch) = (got.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, got.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize);
        let mut out = Vec::new();
        loop {
            let (mut flags, mut sample) = (0u32, None);
            a.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            let Some(s) = sample else {
                if flags & END != 0 {
                    break;
                }
                continue;
            };
            let buf = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut p, None, Some(&mut n))?;
            out.extend(std::slice::from_raw_parts(p as *const i16, n as usize / 2).chunks(ch).map(|f| f[0] as f32 / 32767.0));
            buf.Unlock()?;
        }
        Ok((out, rate))
    })
}

/// Tests: when the picture turns white (ms from the film's start, the centre pixel's change)
/// and when the sound begins after a silence (ms, louder than 0.1 after 50 ms below it), for
/// checking that a recording's sound stays with its picture (see audio::fake_flash).
#[cfg(test)]
pub fn flashes_and_beeps(path: &Path) -> Option<(Vec<i64>, Vec<i64>)> {
    with_mf(|| unsafe {
        // The picture.
        let r = reader(path, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(VIDEO, None, &want)?;
        let got = r.GetCurrentMediaType(VIDEO)?;
        let size = got.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        let stride = got.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((w * 4) as i32);
        let (mut flashes, mut was) = (Vec::new(), false);
        while let Some((ts, sample)) = next(&r)? {
            let img = image_of(&sample, w, h, stride)?;
            let c = img.px[(h / 2 * w + w / 2) * 4] > 128;
            if c && !was {
                flashes.push(ts / MS);
            }
            was = c;
        }
        // The sound, decoded to 16-bit PCM.
        let url = HSTRING::from(path.as_os_str());
        let a = MFCreateSourceReaderFromURL(&url, None::<&IMFAttributes>)?;
        a.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        a.SetStreamSelection(AUDIO, true)?;
        let pcm = MFCreateMediaType()?;
        pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        a.SetCurrentMediaType(AUDIO, None, &pcm)?;
        let got = a.GetCurrentMediaType(AUDIO)?;
        let (rate, ch) = (got.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? as i64, got.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize);
        let (mut beeps, mut quiet) = (Vec::new(), i64::MAX);
        loop {
            let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
            a.ReadSample(AUDIO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
            let Some(s) = sample else {
                if flags & END != 0 {
                    break;
                }
                continue;
            };
            let buf = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut p, None, Some(&mut n))?;
            let v = std::slice::from_raw_parts(p as *const i16, n as usize / 2);
            for (i, f) in v.chunks(ch).enumerate() {
                let loud = (f[0] as f32 / 32767.0).abs() > 0.1;
                let at_ms = ts / MS + i as i64 * 1000 / rate;
                if loud {
                    if quiet != i64::MIN && quiet != i64::MAX && at_ms - quiet >= 50 {
                        beeps.push(at_ms);
                    } else if quiet == i64::MAX && beeps.is_empty() {
                        beeps.push(at_ms);
                    }
                    quiet = i64::MIN;
                } else if quiet == i64::MIN || quiet == i64::MAX {
                    quiet = at_ms;
                }
            }
            buf.Unlock()?;
        }
        Ok((flashes, beeps))
    })
}
