//! The microphone in a recording where ScreenCaptureKit cannot give it (macOS 14: its
//! `captureMicrophone` came in 15): an AVCaptureSession of the default microphone. Its packets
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

/// A session of the default microphone handing its packets to `sink` (it answers
/// `captureOutput:didOutputSampleBuffer:fromConnection:`) on `queue`; not running yet. None
/// when there is no microphone, or it cannot be opened (not allowed, in use, gone).
pub unsafe fn open(sink: &AnyObject, queue: *mut AnyObject) -> Option<Retained<AnyObject>> {
    let media = NSString::from_str("soun");
    let device: Option<Retained<AnyObject>> = msg_send![class!(AVCaptureDevice), defaultDeviceWithMediaType: &*media];
    let device = device?;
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
