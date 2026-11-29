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
        let pb: Retained<AnyObject> = msg_send![class!(NSPasteboard), generalPasteboard];
        let _: isize = msg_send![&*pb, clearContents];
        let kind = NSString::from_str("public.png");
        msg_send![&*pb, setData: &*data, forType: &*kind]
    }
}

/// Skyshot's own folder in Pictures, or in Movies for recordings.
pub fn default_dir(videos: bool) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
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

/// The system's save dialog, opened in `dir` with `name` filled in; None when cancelled.
/// TODO (Mac): not written yet. Until it is, "Ask where to save each file" changes nothing
/// here: see `save_dialog` in src/win/files.rs and how src/win uses `output::target`.
#[allow(dead_code)]
pub fn save_dialog(dir: &Path, name: &str, _ext: &str, _owner: isize) -> Option<PathBuf> {
    Some(dir.join(name))
}
