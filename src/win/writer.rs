//! A film's writer, and what outlives it a little: the graphics card's encoder.
//!
//! That one works on Media Foundation's own threads, and may be at the end of its last turn there
//! when its writer is let go, also of a film that was finished in order. NVIDIA's then used what
//! had gone with the writer and took Skyshot with it (0xc0000005 in ntdll, from
//! nvEncMFTH264x.dll on a thread of RTWorkQ.dll: about one film in a thousand on a busy computer,
//! one in a hundred of those given up). So it is held for a while longer, on a thread that only
//! waits, and Media Foundation with it.

use super::film::with_mf;
use std::mem::ManuallyDrop;
use std::time::Duration;
use windows::core::{Interface, Result};
use windows::Win32::Media::MediaFoundation::*;

/// How long an encoder is held once its writer has gone. Its turn is over in a few milliseconds;
/// a computer with every core at work may keep its thread waiting for many times that.
const HELD: Duration = Duration::from_secs(2);

/// A writer that has begun: made with the streams it needs, dropped when the film is whole or
/// given up.
pub struct Writer {
    to: IMFSinkWriter,
    /// The encoders in it that work on threads of their own (a graphics card's).
    cards: Vec<IMFTransform>,
    over: bool,
}

/// They are used on the thread that lets them go, once the one that had them is done with them.
/// (Never dropped by themselves: when there is no thread to hold them they stay.)
struct Cards(ManuallyDrop<Vec<IMFTransform>>);
unsafe impl Send for Cards {}

impl Writer {
    /// Begins `to`, whose pictures go to its `stream`.
    pub unsafe fn begin(to: IMFSinkWriter, stream: u32) -> Result<Writer> {
        let mut cards = Vec::new();
        if let Ok(all) = to.cast::<IMFSinkWriterEx>() {
            let mut one = None;
            while all.GetTransformForStream(stream, cards.len() as u32, None, &mut one).is_ok() {
                cards.extend(one.take());
            }
        }
        cards.retain(|t| t.GetAttributes().and_then(|a| a.GetUINT32(&MF_TRANSFORM_ASYNC)).unwrap_or(0) != 0);
        // (made before it begins: one that fails to is let go in the same way)
        let w = Writer { to, cards, over: false };
        w.to.BeginWriting()?;
        Ok(w)
    }

    /// The film is whole, if this says so.
    pub fn finish(&mut self) -> Result<()> {
        self.over = true;
        unsafe { self.to.Finalize() }
    }
}

impl std::ops::Deref for Writer {
    type Target = IMFSinkWriter;

    fn deref(&self) -> &IMFSinkWriter {
        &self.to
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // (a film given up is closed all the same: its encoder may have pictures still to do)
        if !self.over {
            let _ = self.finish();
        }
        if self.cards.is_empty() {
            return;
        }
        let cards = Cards(ManuallyDrop::new(std::mem::take(&mut self.cards)));
        let (tell, begun) = std::sync::mpsc::channel();
        let holds = std::thread::Builder::new().name("encoder".into()).spawn(move || {
            let mut cards = cards;
            // (`with_mf` keeps Media Foundation, and COM on this thread, for as long as it runs;
            // without them they are not touched any more)
            with_mf(|| {
                let _ = tell.send(());
                std::thread::sleep(HELD);
                unsafe { ManuallyDrop::drop(&mut cards.0) };
                Ok(())
            });
        });
        // (whoever has the writer shuts his Media Foundation down next: the thread has its own by
        // then)
        if holds.is_ok() {
            let _ = begun.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::rec::mf;
    use std::path::{Path, PathBuf};
    use windows::core::HSTRING;

    fn begin(part: &Path, w: i32, h: i32) -> Result<(Writer, u32)> {
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 2)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let to = MFCreateSinkWriterFromURL(&HSTRING::from(part.as_os_str()), None, &attrs)?;
            let stream = mf::video_stream(&to, w, h, crate::filmsize::HIGH)?;
            Ok((Writer::begin(to, stream)?, stream))
        }
    }

    fn pictures(w: &Writer, stream: u32, len: usize, count: i64) -> Result<()> {
        for n in 0..count {
            unsafe {
                let buf = MFCreateMemoryBuffer(len as u32)?;
                buf.SetCurrentLength(len as u32)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&buf)?;
                s.SetSampleTime(n * 333_333)?;
                s.SetSampleDuration(333_333)?;
                w.WriteSample(stream, &s)?;
            }
        }
        Ok(())
    }

    /// A folder for the films of one test, gone with it.
    struct Films(PathBuf);

    impl Films {
        fn new(name: &str) -> Films {
            let dir = std::env::temp_dir().join(format!("skyshot-writer-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Films(dir)
        }
    }

    impl Drop for Films {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// How many hold `t`, whoever asks among them.
    fn holders(t: &IMFTransform) -> u32 {
        unsafe {
            let calls = &t.vtable().base__;
            (calls.AddRef)(t.as_raw());
            (calls.Release)(t.as_raw())
        }
    }

    /// The writer lets its file go at once, and a card's encoder only once that has had time to
    /// end its last turn: finished or given up. (On a computer without such an encoder there is
    /// nothing to hold.)
    #[test]
    fn a_cards_encoder_outlives_its_writer() {
        let films = Films::new("outlives");
        for (n, whole) in [true, false].into_iter().enumerate() {
            let part = films.0.join(format!("{n}.part"));
            let mut card = None;
            let made = with_mf(|| {
                let (mut w, stream) = begin(&part, 640, 360)?;
                card = w.cards.first().cloned();
                pictures(&w, stream, 640 * 360 * 4, 6)?;
                if whole { w.finish() } else { Ok(()) }
            });
            made.unwrap();
            std::fs::remove_file(&part).expect("the file is let go with the writer");
            if let Some(card) = card {
                std::thread::sleep(HELD / 2);
                assert!(holders(&card) > 1, "it went with its writer");
                let t = std::time::Instant::now();
                while holders(&card) > 1 {
                    assert!(t.elapsed() < HELD * 10, "it is held for good");
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    /// Many films at once, every second one given up (run alone, `--ignored`): what ended Skyshot
    /// about once in a thousand films. Several at a time on a busy computer show it best.
    #[test]
    #[ignore = "a load, not a check"]
    fn encoders_under_load() {
        const AT_ONCE: usize = 8;
        const EACH: usize = 40;
        let films = Films::new("load");
        std::thread::scope(|s| {
            for n in 0..AT_ONCE {
                let films = &films;
                s.spawn(move || {
                    for k in 0..EACH {
                        let part = films.0.join(format!("{n}-{k}.part"));
                        // (more at once than the card takes: some are not begun)
                        with_mf(|| {
                            let (mut w, stream) = begin(&part, 1280, 720)?;
                            pictures(&w, stream, 1280 * 720 * 4, k as i64 % 5)?;
                            if k % 2 == 0 { w.finish() } else { Ok(()) }
                        });
                        let _ = std::fs::remove_file(&part);
                    }
                });
            }
        });
    }
}
