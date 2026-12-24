//! The microphones there are (for Settings' choice of microphone, ui/mics.rs), and the one
//! chosen there, by its uniqueID (`chosen_id`).
//!
//! The microphone in a recording where ScreenCaptureKit cannot give it (macOS 14: its
//! `captureMicrophone` came in 15): an AVCaptureSession of the chosen microphone, else the
//! default one. Its packets
//! go to the same sink as the stream's, on the same queue (one lock, one order), and are placed
//! by the same rules (rec.rs `Shared::sound_at`: `audio::sane_moment`, `audio::join`). Their
//! moments are told on the session's own clock and brought to the host clock first
//! (`audio::heard_on`), so the sound keeps with the picture as on 15 and later.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;

/// Whether the microphone comes from ScreenCaptureKit itself (macOS 15 and later). For the
/// tests, `SKYSHOT_OLD_MIC` takes the way of macOS 14 on a newer system.
pub fn from_stream() -> bool {
    !super::test_env("SKYSHOT_OLD_MIC").is_some() && unsafe { msg_send![class!(SCStreamConfiguration), instancesRespondToSelector: objc2::sel!(setCaptureMicrophone:)] }
}

/// The microphone `id` (a uniqueID; empty: the default one) for a stream's configuration, where
/// macOS can choose it.
pub unsafe fn of_stream(cfg: &AnyObject, id: &str) {
    let by_id: bool = msg_send![cfg, respondsToSelector: objc2::sel!(setMicrophoneCaptureDeviceID:)];
    if by_id {
        let id = (!id.is_empty()).then(|| NSString::from_str(id));
        let _: () = msg_send![cfg, setMicrophoneCaptureDeviceID: id.as_deref()];
    }
}

/// A running `stream` made with `cfg` hears the microphone `id` from now on (empty: the default
/// one), or none.
pub fn turn_in_stream(stream: &AnyObject, cfg: &AnyObject, id: Option<&str>) {
    let on = id.is_some();
    let done = block2::RcBlock::new(move |err: *mut AnyObject| {
        super::log(&format!("recording: microphone {}: {}", if on { "opened again" } else { "closed" }, if err.is_null() { "done" } else { "the stream refused" }));
    });
    unsafe {
        let _: () = msg_send![cfg, setCaptureMicrophone: on];
        let _: () = msg_send![stream, updateConfiguration: cfg, completionHandler: &*done];
    }
}

/// The audio inputs macOS has now (microphones, and virtual devices such as a loopback
/// cable's), the default first: each by its uniqueID and its name. Only listed: none is opened.
pub fn microphones() -> Vec<crate::ui::mics::Mic> {
    let of = |d: &AnyObject| -> (String, String) {
        unsafe {
            let id: Option<Retained<NSString>> = msg_send![d, uniqueID];
            let name: Option<Retained<NSString>> = msg_send![d, localizedName];
            (id.map(|s| s.to_string()).unwrap_or_default(), name.map(|s| s.to_string()).unwrap_or_else(|| "Microphone".into()))
        }
    };
    unsafe {
        let media = NSString::from_str("soun");
        let default: Option<Retained<AnyObject>> = msg_send![class!(AVCaptureDevice), defaultDeviceWithMediaType: &*media];
        let default_id = default.map(|d| of(&d).0);
        // (every kind of input: `devicesWithMediaType:` lists the virtual ones too)
        let all: Option<Retained<objc2_foundation::NSArray<AnyObject>>> = msg_send![class!(AVCaptureDevice), devicesWithMediaType: &*media];
        let mut out: Vec<crate::ui::mics::Mic> = Vec::new();
        if let Some(all) = all {
            for i in 0..all.count() {
                let (id, name) = of(&all.objectAtIndex(i));
                let default = default_id.as_deref() == Some(id.as_str());
                out.push(crate::ui::mics::Mic { id, name, default });
            }
        }
        if let Some(i) = out.iter().position(|m| m.default) {
            let m = out.remove(i);
            out.insert(0, m);
        }
        out
    }
}

/// The input with this uniqueID, if it is there now.
unsafe fn device(id: &str) -> Option<Retained<AnyObject>> {
    if id.is_empty() {
        return None;
    }
    msg_send![class!(AVCaptureDevice), deviceWithUniqueID: &*NSString::from_str(id)]
}

/// The uniqueID a recording opens: the microphone chosen in Settings (`id`, else found by its
/// `name` among the inputs there are), or empty for the default one, also when the chosen one
/// is not there.
pub fn chosen_id(id: &str, name: &str) -> String {
    if !crate::ui::mics::chosen(id, name) {
        return String::new();
    }
    // (there by its id: the inputs need not be listed)
    if unsafe { device(id) }.is_some() {
        return id.to_string();
    }
    crate::ui::mics::open_now(id, name)
}

/// A session of the microphone `id` (a uniqueID; empty or not there, the default one) handing
/// its packets to `sink` (it answers `captureOutput:didOutputSampleBuffer:fromConnection:`) on
/// `queue`; not running yet. None when there is no microphone, or it cannot be opened (not
/// allowed, in use, gone).
pub unsafe fn open(sink: &AnyObject, queue: *mut AnyObject, id: &str) -> Option<Retained<AnyObject>> {
    let media = NSString::from_str("soun");
    let device = match device(id) {
        Some(d) => d,
        None => {
            let d: Option<Retained<AnyObject>> = msg_send![class!(AVCaptureDevice), defaultDeviceWithMediaType: &*media];
            d?
        }
    };
    let input: Option<Retained<AnyObject>> = msg_send![class!(AVCaptureDeviceInput), deviceInputWithDevice: &*device, error: std::ptr::null_mut::<*mut AnyObject>()];
    let input = input?;
    let session: Retained<AnyObject> = msg_send![class!(AVCaptureSession), new];
    let _: () = msg_send![&*session, beginConfiguration];
    let ok: bool = msg_send![&*session, canAddInput: &*input];
    if !ok {
        let _: () = msg_send![&*session, commitConfiguration];
        return None;
    }
    let _: () = msg_send![&*session, addInput: &*input];
    let output: Retained<AnyObject> = msg_send![class!(AVCaptureAudioDataOutput), new];
    // (floats, interleaved, at the film's rate: placed as they come; the device's own number
    // of channels is kept, one going to both of the film's)
    let set: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
    let num = |v: i64| -> Retained<AnyObject> { msg_send![class!(NSNumber), numberWithLongLong: v] };
    let flag = |v: bool| -> Retained<AnyObject> { msg_send![class!(NSNumber), numberWithBool: v] };
    for (k, v) in [
        ("AVFormatIDKey", num(u32::from_be_bytes(*b"lpcm") as i64)),
        ("AVSampleRateKey", num(super::audio::RATE as i64)),
        ("AVLinearPCMBitDepthKey", num(32)),
        ("AVLinearPCMIsFloatKey", flag(true)),
        ("AVLinearPCMIsNonInterleaved", flag(false)),
        ("AVLinearPCMIsBigEndianKey", flag(false)),
    ] {
        let _: () = msg_send![&*set, setObject: &*v, forKey: &*NSString::from_str(k)];
    }
    let _: () = msg_send![&*output, setAudioSettings: &*set];
    let _: () = msg_send![&*output, setSampleBufferDelegate: sink, queue: queue];
    let ok: bool = msg_send![&*session, canAddOutput: &*output];
    if ok {
        let _: () = msg_send![&*session, addOutput: &*output];
    }
    let _: () = msg_send![&*session, commitConfiguration];
    ok.then_some(session)
}

/// The clock the session's packets are told on (null: the host clock).
pub unsafe fn clock(session: &AnyObject) -> super::ffi::Ref {
    let c: super::ffi::Ref = msg_send![session, synchronizationClock];
    c
}

/// Starts or stops a session, away from the main thread (both wait for the device).
pub fn run(session: Retained<AnyObject>, on: bool) {
    struct Send(Retained<AnyObject>);
    unsafe impl std::marker::Send for Send {}
    let s = Send(session);
    std::thread::spawn(move || {
        let s = s;
        unsafe {
            if on {
                let _: () = msg_send![&*s.0, startRunning];
            } else {
                let _: () = msg_send![&*s.0, stopRunning];
            }
        }
    });
}
