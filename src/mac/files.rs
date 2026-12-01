//! Output on a Mac: the clipboard, the usual folders, the folder picker.

use crate::output::{encode_png, Image};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::path::{Path, PathBuf};

/// Puts the picture on the clipboard, as a PNG (what the system's own screenshots are).
pub fn copy_to_clipboard(img: &Image) -> bool {
    encode_png(img).map(|png| copy_png(&png)).unwrap_or(false)
}

/// Puts an already encoded PNG on the clipboard.
pub fn copy_png(png: &[u8]) -> bool {
    unsafe {
        let data: Retained<AnyObject> = msg_send![class!(NSData), dataWithBytes: png.as_ptr() as *const std::ffi::c_void, length: png.len()];
        // (in a test, a pasteboard of its own: the owner's clipboard is not touched)
        let pb = super::clip::pasteboard();
        let _: isize = msg_send![&*pb, clearContents];
        let kind = NSString::from_str("public.png");
        msg_send![&*pb, setData: &*data, forType: &*kind]
    }
}

/// Skyshot's own folder in Pictures, or in Movies for recordings.
pub fn default_dir(videos: bool) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    // (a test run with a settings folder of its own saves into that folder, never into the
    // user's Pictures or Movies)
    let home = match super::test_env("SKYSHOT_CONFIG_DIR") {
        Some(d) => PathBuf::from(d),
        None => home,
    };
    let dir = home.join(if videos { "Movies" } else { "Pictures" }).join("Skyshot");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The system's folder picker, opened at `start`.
pub fn pick_folder(title: &str, start: &Path) -> Option<PathBuf> {
    unsafe {
        let panel: Retained<AnyObject> = msg_send![class!(NSOpenPanel), openPanel];
        let _: () = msg_send![&*panel, setCanChooseDirectories: true];
        let _: () = msg_send![&*panel, setCanChooseFiles: false];
        let _: () = msg_send![&*panel, setCanCreateDirectories: true];
        let _: () = msg_send![&*panel, setAllowsMultipleSelection: false];
        let _: () = msg_send![&*panel, setMessage: &*NSString::from_str(title)];
        let _: () = msg_send![&*panel, setPrompt: &*NSString::from_str("Choose")];
        let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*NSString::from_str(&start.to_string_lossy()), isDirectory: true];
        let _: () = msg_send![&*panel, setDirectoryURL: &*url];
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        let ok: isize = msg_send![&*panel, runModal];
        if ok != 1 {
            return None;
        }
        let url: Option<Retained<AnyObject>> = msg_send![&*panel, URL];
        let path: Option<Retained<NSString>> = msg_send![&*url?, path];
        Some(PathBuf::from(path?.to_string()))
    }
}

/// Shows a file in the Finder, selected in its folder.
pub fn reveal(file: &Path) {
    let _ = std::process::Command::new("open").arg("-R").arg(file).spawn();
}

/// Opens a folder in the Finder.
pub fn open_folder(dir: &Path) {
    let _ = std::process::Command::new("open").arg(dir).spawn();
}

#[link(name = "UniformTypeIdentifiers", kind = "framework")]
extern "C" {}

/// The system's save dialog, opened in `dir` with `name` filled in and the file's kind set by
/// `ext`; None when cancelled. `owner` is not 0 when the capture overlay is open: the dialog
/// then floats above it.
pub fn save_dialog(dir: &Path, name: &str, ext: &str, owner: isize) -> crate::output::Saved {
    use crate::output::Saved;
    match save_dialog_inner(dir, name, ext, owner) {
        Some(Some(p)) => Saved::To(p),
        Some(None) => Saved::Cancelled,
        None => Saved::Failed,
    }
}

/// Some(None) when the user chose Cancel; None when the dialog gave no place.
fn save_dialog_inner(dir: &Path, name: &str, ext: &str, owner: isize) -> Option<Option<PathBuf>> {
    unsafe {
        let panel: Retained<AnyObject> = msg_send![class!(NSSavePanel), savePanel];
        let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*NSString::from_str(&dir.to_string_lossy()), isDirectory: true];
        let _: () = msg_send![&*panel, setDirectoryURL: &*url];
        let _: () = msg_send![&*panel, setNameFieldStringValue: &*NSString::from_str(name)];
        let _: () = msg_send![&*panel, setCanCreateDirectories: true];
        // (the kind keeps the ending on the name, whatever is typed)
        let kind: Option<Retained<AnyObject>> = msg_send![class!(UTType), typeWithFilenameExtension: &*NSString::from_str(ext)];
        if let Some(kind) = kind {
            let kinds: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*kind];
            let _: () = msg_send![&*panel, setAllowedContentTypes: &*kinds];
        }
        if owner != 0 {
            let _: () = msg_send![&*panel, setLevel: super::surface::LEVEL_OVERLAY + 1];
        }
        // The dialog needs Skyshot in front; afterwards the keyboard goes back to the app that
        // had it (the overlay sees to that itself).
        let before: Option<Retained<AnyObject>> = if owner == 0 {
            let ws: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
            msg_send![&*ws, frontmostApplication]
        } else {
            None
        };
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        test_answer(&panel);
        let ok: isize = msg_send![&*panel, runModal];
        if let Some(b) = &before {
            let _: bool = msg_send![&**b, activateWithOptions: 0usize];
        }
        if ok != 1 {
            return Some(None);
        }
        let url: Option<Retained<AnyObject>> = msg_send![&*panel, URL];
        let path: Option<Retained<NSString>> = msg_send![&*url?, path];
        Some(Some(PathBuf::from(path?.to_string())))
    }
}

/// For the tests: `SKYSHOT_DIALOG_TEST=ok` (or `cancel`, or `rename`) answers the save dialog by itself
/// after a moment, and first saves a picture of the screen with the dialog on it into the
/// test's folder. Without it nothing happens here.
fn test_answer(panel: &AnyObject) {
    let Ok(answer) = super::test_env("SKYSHOT_DIALOG_TEST").ok_or(()) else { return };
    let _ = panel;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1800));
        if let Some(s) = super::capture::screens().first() {
            if let Some((w, h, px)) = super::capture::capture_points(s.x, s.y, s.w, s.h) {
                static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
                let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let img = Image { w: w as u32, h: h as u32, px };
                let _ = std::fs::write(crate::output::pictures_dir().join(format!("dialog-{n}.png")), encode_png(&img).unwrap_or_default());
            }
        }
        unsafe {
            // The answer is a key press, as a person gives it: Return for Save, Esc for Cancel.
            // ("rename" types another name first: X, then Return)
            let keys: &[u16] = match answer.as_str() {
                "ok" => &[36],
                "rename" => &[7, 36],
                _ => &[53],
            };
            for (key, down) in keys.iter().flat_map(|k| [(*k, true), (*k, false)]) {
                let e = super::ffi::CGEventCreateKeyboardEvent(std::ptr::null(), key, down);
                if !e.is_null() {
                    super::ffi::CGEventPost(1, e);
                    super::ffi::CFRelease(e);
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        }
    });
}
