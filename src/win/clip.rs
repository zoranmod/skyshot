//! The clipboard on Windows: copied text goes into the clipboard history (src/history.rs) and,
//! with sharing (src/sync), to the other computers of the group; theirs is put on this
//! clipboard.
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

pub const WM_HISTORY_FULL: u32 = WM_APP + 0x2e5;

pub(super) fn history_full(trimmed: bool) {
    unsafe { PostMessageW(TRAY.load(Ordering::SeqCst) as HWND, WM_HISTORY_FULL, trimmed as usize, 0); }
}

pub const WM_SYNC_CLIP: u32 = WM_APP + 7;
/// A screenshot came from another computer (to the tray window; it waits in PICTURE).
pub const WM_SYNC_PICTURE: u32 = WM_APP + 8;
/// A picture came to be pinned on this screen.
pub const WM_SYNC_PIN: u32 = WM_APP + 9;

/// The pictures that came to be pinned and wait for the main thread, with where each is from.
static TO_PIN: std::sync::Mutex<Vec<(Vec<u8>, (String, sync::Delivery))>> = std::sync::Mutex::new(Vec::new());

/// (on a connection's thread) Hands the picture to be pinned to the main thread.
fn arrived_pin(png: Vec<u8>, from: String, when: sync::Delivery) {
    let mut q = TO_PIN.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::ui::pin::queue_remote(&mut q, png, (from, when), crate::ui::pin::PENDING_BYTES) { return; }
    drop(q);
    unsafe {
        PostMessageW(TRAY.load(Ordering::SeqCst) as HWND, WM_SYNC_PIN, 0, 0);
    }
}

/// (main thread) The pictures that came to be pinned are pinned.
pub fn deliver_pins() {
    let all = std::mem::take(&mut *TO_PIN.lock().unwrap_or_else(|e| e.into_inner()));
    for (png, (from, when)) in all {
        if when == sync::Delivery::pin() && config::get().share_pins && sync::active() {
            super::pin::arrived(&png, &from);
        }
    }
}
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const CF_UNICODETEXT: u32 = 13;

static TRAY: AtomicIsize = AtomicIsize::new(0);
/// Clips that came in, waiting for the main thread (a few at most: older ones go), each with
/// the name of the computer it came from.
static INBOX: std::sync::Mutex<std::collections::VecDeque<(String, String, sync::Delivery)>> = std::sync::Mutex::new(std::collections::VecDeque::new());
/// The newest screenshot that came in, waiting for the main thread, and where it came from.
static PICTURE: Pending = std::sync::Mutex::new(None);
/// The last clipboard change already handled here, whether read or written.
static HANDLED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Starts listening to the clipboard on the tray window, and takes the clips that arrive.
pub fn start(tray: HWND) {
    TRAY.store(tray as isize, Ordering::SeqCst);
    unsafe {
        AddClipboardFormatListener(tray);
    }
    sync::on_clip(arrived);
    sync::on_picture(arrived_picture);
    sync::on_pin(arrived_pin);
    sync::on_removed(super::devices::taken_out);
    sync::take_pictures(config::get().share_pictures);
    sync::take_pins(config::get().share_pins);
    crate::sync::take_text(config::get().share_clip);
}

/// (on a connection's thread) Hands the screenshot to the main thread.
fn arrived_picture(png: Vec<u8>, from: String, copy: crate::history::PictureCopy) {
    *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some((png, from, copy));
    unsafe {
        PostMessageW(TRAY.load(Ordering::SeqCst) as HWND, WM_SYNC_PICTURE, 0, 0);
    }
}

#[test]
fn a_received_picture_waiting_for_the_window_is_invalid_after_clear() {
    let _one = crate::history::tests::one();
    let queued = std::sync::Mutex::new(Some((vec![7u8], "sender".to_owned(), crate::history::PictureCopy::now())));
    assert!(crate::history::clear().is_ok());
    assert!(take_picture(&queued).is_none());
}

type Pending = std::sync::Mutex<Option<(Vec<u8>, String, crate::history::PictureCopy)>>;

fn take_picture(queue: &Pending) -> Option<(Vec<u8>, String, crate::history::PictureCopy)> {
    queue.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|p| p.2.valid())
}

/// (main thread) A screenshot that came in goes on the clipboard, as a picture and as a PNG;
/// with the notes on, its card slides in at the corner and says where it came from.
pub fn deliver_picture() {
    let Some((png, from, copy)) = take_picture(&PICTURE) else { return };
    if !config::get().share_pictures || !sync::active() {
        return;
    }
    if let Some((img, clear)) = crate::output::received(&png) {
        let tray = TRAY.load(Ordering::SeqCst) as HWND;
        // (what came from the group stays with the group, as with text: Windows' cloud
        // clipboard is told not to take it further, in the same opening of the clipboard
        // that puts the picture there)
        // (the number is this write's own, read while the clipboard was still held: a copy
        // made here right after it is not taken for it)
        // Only the legacy bitmap needs an opaque background.
        let flat = clear.then(|| crate::output::on_white(&img));
        if !copy.valid() { return; }
        if let Some(seq) = super::files::copy_marked(tray, flat.as_ref().unwrap_or(&img), Some(&png), true) {
            HANDLED.store(seq, Ordering::SeqCst);
            if config::get().toasts && super::signal::may_show() {
                crate::sound::play(crate::sound::Sound::TextCopied);
                super::thumb::show_from(img, &from, clear);
            }
        } else if super::signal::may_show() {
            // (the clipboard stayed held: its card keeps it, with Copy to try again)
            crate::sound::play(crate::sound::Sound::Error);
            if clear {
                super::thumb::show_clear(crate::ui::thumb::NOT_COPIED, img);
            } else {
                super::thumb::show(crate::ui::thumb::NOT_COPIED, img);
            }
        }
    }
}

/// (on a connection's thread) Hands the text to the main thread.
fn arrived(text: String, from: String, when: sync::Delivery) {
    {
        let mut q = INBOX.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back((text, from, when));
        while q.len() > 4 {
            q.pop_front();
        }
    }
    // (the message only wakes the main thread; it carries nothing)
    unsafe {
        PostMessageW(TRAY.load(Ordering::SeqCst) as HWND, WM_SYNC_CLIP, 0, 0);
    }
}

/// (main thread) A clip that arrived goes on the clipboard, with Windows' line ends; with the
/// notes on, a small chip near the corner says where it came from (nothing more: text comes
/// often, and must not be in the way).
pub fn deliver() {
    // (the newest one: the clipboard holds one thing)
    let Some((text, from, when)) = INBOX.lock().unwrap_or_else(|e| e.into_inner()).drain(..).last() else { return };
    // (no sound: text comes often, from the other computer's every copy, and a click for each
    // was heard as clicks out of nowhere; the quiet chip says it, owner's report, 15 Dec 2026)
    if when == sync::Delivery::text() && config::get().share_clip && sync::active() && set_text(&text.replace('\n', "\r\n"), false) && config::get().toasts {
        super::signal::chip_near_corner(&super::signal::text_from(&from));
    }
}

/// Read only the text belonging to this notification.
fn notified(sequence: u32, last: &std::sync::atomic::AtomicU32, read: impl FnOnce() -> Option<String>, current: impl FnOnce() -> u32) -> Option<String> {
    if sequence == last.load(Ordering::SeqCst) {
        return None;
    }
    let text = read()?;
    if current() != sequence {
        return None;
    }
    last.store(sequence, Ordering::SeqCst);
    Some(text)
}

#[test]
fn a_late_clipboard_notification_cannot_resend_a_newer_copy() {
    let last = std::sync::atomic::AtomicU32::new(13);
    let read = || Some("second".to_string());
    assert_eq!(notified(13, &last, || unreachable!(), || 13), None);
    assert_eq!(notified(14, &last, read, || 15), None, "read the new text under the old notification");
    assert_eq!(notified(15, &last, read, || 15).as_deref(), Some("second"));
    assert_eq!(notified(15, &last, || unreachable!(), || 15), None);
}

/// (main thread) The clipboard changed: text goes into the history and to the other computers.
pub fn changed() {
    // (with the history off and nothing shared, what was copied is not read at all)
    if !crate::history::copies_wanted() {
        return;
    }
    let number = || unsafe { GetClipboardSequenceNumber() };
    if let Some(t) = notified(number(), &HANDLED, read_text, number) {
        copied(&t);
    }
}

/// Text copied on this computer: to the top of the history, and out to the group.
fn copied(t: &str) {
    crate::history::add(t, None);
    if config::get().share_clip && sync::active() {
        sync::send_text(t);
    }
}

/// (main thread) Puts an entry of the clipboard history back on the clipboard, as if it was
/// copied here.
pub fn copy_again(text: &str) -> bool {
    copy_again_number(text).is_some()
}

pub fn copy_again_number(text: &str) -> Option<u32> {
    let ok = text_number(&text.replace("\r\n", "\n").replace('\n', "\r\n"), true);
    if ok.is_some() {
        copied(text);
    }
    ok
}

/// How often the clipboard is asked for, and how long after each time it was held: an eighth
/// of a second in all, which holds nothing up that can be seen.
const TRIES: u32 = 8;
const TRY_AGAIN: std::time::Duration = std::time::Duration::from_millis(15);

/// Another program may hold the clipboard for a moment: a few tries. For every write, of text
/// and of pictures.
pub(super) unsafe fn open(owner: HWND) -> bool {
    tried(|| OpenClipboard(owner) != 0)
}

/// Whether `once` said yes in one of a few tries.
pub(super) fn tried(mut once: impl FnMut() -> bool) -> bool {
    for _ in 0..TRIES {
        if once() {
            return true;
        }
        std::thread::sleep(TRY_AGAIN);
    }
    false
}

pub(super) fn format(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}

/// Leave a clipboard alone when the privacy formats cannot be identified.
fn privacy_formats(mut register: impl FnMut(&str) -> u32) -> Option<[u32; 3]> {
    let ids = [register("ExcludeClipboardContentFromMonitorProcessing"), register("CanIncludeInClipboardHistory"), register("CanUploadToCloudClipboard")];
    (!ids.contains(&0)).then_some(ids)
}

#[test]
fn an_unknown_privacy_format_prevents_a_text_read() {
    for missing in 1..=3 {
        let mut at = 0;
        let formats = privacy_formats(|_| {
            at += 1;
            if at == missing { 0 } else { at }
        });
        assert_eq!(formats, None, "privacy check accepted an unknown format");
    }
    assert_eq!(privacy_formats(|_| 6), Some([6; 3]));
}

/// The clipboard's text, unless there is none or it is marked private (a password manager
/// marks what it copies so that clipboard history and cloud clipboards leave it alone).
fn read_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        let [exclude, history, cloud] = privacy_formats(format)?;
        if !open(null_mut()) {
            return None;
        }
        let mut private = IsClipboardFormatAvailable(exclude) != 0;
        // (each a DWORD: 0 means "keep out of the history" or "not to other devices")
        for f in [history, cloud] {
            if !private && IsClipboardFormatAvailable(f) != 0 {
                let h = GetClipboardData(f);
                // (a mark that cannot be read counts as "keep it here")
                private = true;
                if !h.is_null() && GlobalSize(h) >= 4 {
                    let p = GlobalLock(h) as *const u32;
                    if !p.is_null() {
                        private = std::ptr::read_unaligned(p) == 0;
                        GlobalUnlock(h);
                    }
                }
            }
        }
        let mut out = None;
        if !private {
            let h = GetClipboardData(CF_UNICODETEXT);
            // (too long to be shared: not even read)
            if !h.is_null() && GlobalSize(h) <= sync::proto::CLIP_MAX * 2 + 2 {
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

/// Puts text on the clipboard. `ours` is text of this computer (from the history); text that
/// came from the group is marked so that Windows' cloud clipboard does not take it further.
fn set_text(text: &str, ours: bool) -> bool {
    text_number(text, ours).is_some()
}

fn text_number(text: &str, ours: bool) -> Option<u32> {
    if text.contains('\0') { return None; }
    if let Some(wrote) = super::files::test_write() {
        return wrote;
    }
    let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        // The terminator is part of the UTF-16 block.
        let bytes = std::slice::from_raw_parts(w.as_ptr().cast::<u8>(), std::mem::size_of_val(w.as_slice()));
        let mut text = Block(super::files::global(bytes));
        if text.0.is_null() {
            return None;
        }
        let seq = publish(TRAY.load(Ordering::SeqCst) as HWND, !ours, || text.give(CF_UNICODETEXT))?;
        HANDLED.store(seq, Ordering::SeqCst);
        Some(seq)
    }
}

/// Return the sequence number our own write is left with. Windows counts on as the clipboard
/// closes (it adds the forms it makes of ours), and a different application can replace it from
/// then on: the number after closing is ours only while the clipboard is.
pub(super) fn finish(wrote: bool, sequence: impl Fn() -> u32, close: impl FnOnce() -> bool, ours: impl FnOnce() -> bool) -> Option<u32> {
    let held = wrote.then(&sequence);
    if !close() {
        return None;
    }
    held.map(|held| {
        let closed = sequence();
        if ours() { closed } else { held }
    })
}

/// Closes the clipboard that `owner` opened and, when it `wrote`, says the number of that write.
pub(super) unsafe fn close(owner: HWND, wrote: bool) -> Option<u32> {
    finish(wrote, || GetClipboardSequenceNumber(), || CloseClipboard() != 0, || GetClipboardOwner() == owner)
}

#[test]
fn a_copy_is_identified_before_another_program_can_replace_it() {
    let number = std::cell::Cell::new(77);
    let to = |n| { number.set(n); true };
    // (Windows adds its own forms as it closes)
    assert_eq!(finish(true, || number.get(), || to(80), || true), Some(80));
    // (somebody else was quicker)
    assert_eq!(finish(true, || number.get(), || to(83), || false), Some(80), "the next copy was mistaken for our own");
    assert_eq!(finish(true, || 77, || false, || unreachable!()), None);
    assert_eq!(finish(false, || unreachable!(), || true, || unreachable!()), None);
}

/// With the real Windows, on a clipboard of its own: a clipboard belongs to a window station, so
/// the test runs itself again in a process with a station that nobody sees.
#[test]
fn the_number_of_a_copy_is_the_one_windows_goes_on_with() {
    const CHILD: &str = "CLIPBOARD_STATION_CHILD";
    const NAME: &str = "win::clip::the_number_of_a_copy_is_the_one_windows_goes_on_with";
    if std::env::var_os(CHILD).is_none() {
        let went = std::process::Command::new(std::env::current_exe().unwrap()).args([NAME, "--exact", "--nocapture"]).env(CHILD, "1").output().unwrap();
        assert!(went.status.success(), "{}", String::from_utf8_lossy(&went.stdout));
        return;
    }
    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: *const core::ffi::c_void) -> *mut core::ffi::c_void;
        fn SetProcessWindowStation(station: *mut core::ffi::c_void) -> i32;
        fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const core::ffi::c_void, flags: u32, access: u32, security: *const core::ffi::c_void) -> *mut core::ffi::c_void;
        fn SetThreadDesktop(desktop: *mut core::ffi::c_void) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        let station = CreateWindowStationW(std::ptr::null(), 0, 0x37f, std::ptr::null());
        assert!(!station.is_null() && SetProcessWindowStation(station) != 0, "no station of its own: {}", std::io::Error::last_os_error());
        let desktop = CreateDesktopW(wide("clip").as_ptr(), std::ptr::null(), std::ptr::null(), 0, 0x1ff, std::ptr::null());
        assert!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);
        let class = wide("STATIC");
        let owner = windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 1, 1, null_mut(), null_mut(), null_mut(), std::ptr::null());
        assert!(!owner.is_null());
        super::files::OWN.set(true);
        TRAY.store(owner as isize, Ordering::SeqCst);
        let img = crate::output::Image { w: 3, h: 2, px: vec![90; 24] };
        for keep in [false, true] {
            let text = text_number("a line", !keep).expect("the text went on the clipboard");
            assert_eq!(text, GetClipboardSequenceNumber(), "text, {keep}");
            let picture = super::files::copy_marked(owner, &img, None, keep).expect("the picture went on the clipboard");
            assert_eq!(picture, GetClipboardSequenceNumber(), "picture, {keep}");
        }
    }
}

/// Both the marker and the content belong to one clipboard opening.
fn place(keep: bool, mut empty: impl FnMut() -> bool, mark: impl FnOnce() -> bool, content: impl FnOnce() -> bool) -> bool {
    if !empty() || (keep && !mark()) {
        return false;
    }
    let ok = content();
    if !ok && keep {
        empty();
    }
    ok
}

#[test]
fn private_content_requires_a_successful_marker_first() {
    let sent = std::cell::Cell::new(false);
    let ok = place(true, || true, || false, || { sent.set(true); true });
    assert!(!sent.get() && !ok, "private data was offered without its marker");
    assert!(!place(false, || false, || unreachable!(), || unreachable!()));
    let mut empty = 0;
    assert!(!place(true, || { empty += 1; true }, || true, || false));
    assert_eq!(empty, 2, "a lone marker was left on the clipboard");
    let marked = std::cell::Cell::new(false);
    assert!(place(true, || true, || { marked.set(true); true }, || marked.get()));
    assert!(place(false, || true, || unreachable!(), || true));
}

/// Until Windows accepts a handle, the writer still owns it.
pub(super) struct Block(pub(super) windows_sys::Win32::Foundation::HGLOBAL);

impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { GlobalFree(self.0) };
        }
    }
}

impl Block {
    pub(super) unsafe fn give(&mut self, kind: u32) -> bool {
        if self.0.is_null() || kind == 0 || SetClipboardData(kind, self.0).is_null() {
            return false;
        }
        self.0 = null_mut();
        true
    }
}

/// Make the privacy marker before opening. Neither a text nor a picture
/// from another computer may be published without it.
pub(super) unsafe fn publish(owner: HWND, keep: bool, content: impl FnOnce() -> bool) -> Option<u32> {
    let mut marker = Block(null_mut());
    let mut kind = 0;
    if keep {
        kind = format("CanUploadToCloudClipboard");
        marker.0 = super::files::global(&0u32.to_le_bytes());
        if marker.0.is_null() || kind == 0 {
            return None;
        }
    }
    if !open(owner) {
        return None;
    }
    let ok = place(keep, || EmptyClipboard() != 0, || marker.give(kind), content);
    close(owner, ok)
}
