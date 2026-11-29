//! The clipboard and sharing (src/sync) on Windows: copied text goes to the other computers of
//! the group, and theirs is put on this clipboard.
//!
//! Windows tells the tray window when the clipboard changes (WM_CLIPBOARDUPDATE). What a
//! password manager marks as private is never sent. Text that arrives is handed from the
//! connection's thread to the main one, and put on the clipboard there.

use crate::{config, sync};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// A clip came from another computer; wParam carries it (to the tray window).
pub const WM_SYNC_CLIP: u32 = WM_APP + 7;
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const CF_UNICODETEXT: u32 = 13;

static TRAY: AtomicIsize = AtomicIsize::new(0);

/// Starts listening to the clipboard on the tray window, and takes the clips that arrive.
pub fn start(tray: HWND) {
    TRAY.store(tray as isize, Ordering::SeqCst);
    unsafe {
        AddClipboardFormatListener(tray);
    }
    sync::on_clip(arrived);
}

/// (on a connection's thread) Hands the text to the main thread.
fn arrived(text: String) {
    let ptr = Box::into_raw(Box::new(text)) as usize;
    unsafe {
        if PostMessageW(TRAY.load(Ordering::SeqCst) as HWND, WM_SYNC_CLIP, ptr, 0) == 0 {
            drop(Box::from_raw(ptr as *mut String));
        }
    }
}

/// (main thread) A clip that arrived goes on the clipboard, with Windows' line ends.
pub fn deliver(ptr: usize) {
    let text = unsafe { *Box::from_raw(ptr as *mut String) };
    if config::get().share_clip {
        set_text(&text.replace('\n', "\r\n"));
    }
}

/// (main thread) The clipboard changed: text goes to the other computers.
pub fn changed() {
    if !config::get().share_clip {
        return;
    }
    if let Some(t) = read_text() {
        sync::send_text(&t);
    }
}

/// Another program may hold the clipboard for a moment: a few tries.
unsafe fn open(owner: HWND) -> bool {
    for _ in 0..8 {
        if OpenClipboard(owner) != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

fn format(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}

/// The clipboard's text, unless there is none or it is marked private (a password manager
/// marks what it copies so that clipboard history and cloud clipboards leave it alone).
fn read_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        let exclude = format("ExcludeClipboardContentFromMonitorProcessing");
        let history = format("CanIncludeInClipboardHistory");
        let cloud = format("CanUploadToCloudClipboard");
        if !open(null_mut()) {
            return None;
        }
        let mut private = IsClipboardFormatAvailable(exclude) != 0;
        // (each a DWORD: 0 means "keep out of the history" or "not to other devices")
        for f in [history, cloud] {
            if !private && IsClipboardFormatAvailable(f) != 0 {
                let h = GetClipboardData(f);
                if !h.is_null() {
                    let p = GlobalLock(h) as *const u32;
                    if !p.is_null() {
                        private = *p == 0;
                        GlobalUnlock(h);
                    }
                }
            }
        }
        let mut out = None;
        if !private {
            let h = GetClipboardData(CF_UNICODETEXT);
            if !h.is_null() {
                let p = GlobalLock(h) as *const u16;
                if !p.is_null() {
                    let cap = GlobalSize(h) / 2;
                    let mut n = 0;
                    while n < cap && *p.add(n) != 0 {
                        n += 1;
                    }
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                    GlobalUnlock(h);
                }
            }
        }
        CloseClipboard();
        out
    }
}

fn set_text(text: &str) -> bool {
    let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
        GlobalUnlock(h);
        if !open(TRAY.load(Ordering::SeqCst) as HWND) {
            GlobalFree(h);
            return false;
        }
        EmptyClipboard();
        let ok = !SetClipboardData(CF_UNICODETEXT, h).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(h);
        }
        ok
    }
}
