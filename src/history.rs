//! Clipboard history: the last things copied on this computer, and the text that came from the
//! other computers of the group, newest first. Kept in history.json beside the settings, which
//! only this user may read, until "Clear all". The same on every system; each system fills it
//! from its own clipboard watching (src/mac/clip.rs, src/win/clip.rs) and has its own window
//! (src/mac/history.rs, src/win/history.rs); what the window shows is ui/history.rs.
//!
//! What a password manager marks as private never comes here: the systems leave it out before
//! they call `add`, by the same rules as for sharing.
//!
//! Screenshots that Skyshot copies come here too (`add_image`): the picture and a small
//! thumbnail of it are PNG files in the folder history/ beside history.json, named by their
//! checksum, and go when their entry goes.

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

/// How many entries are kept.
pub const MAX_ITEMS: usize = 50;
/// Longer text is not kept (the same limit as for sharing).
pub const MAX_BYTES: usize = 1024 * 1024;
/// A larger picture (as a PNG) is not kept: a very long scrolling capture.
pub const MAX_IMAGE_BYTES: usize = 40 * 1024 * 1024;
/// The thumbnail fits in this many pixels (enough for a sharp one on a Retina screen).
const THUMB_W: u32 = 160;
const THUMB_H: u32 = 96;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Entry {
    pub text: String,
    /// Seconds since 1970.
    pub at: u64,
    /// The computer it came from; empty for this one.
    #[serde(default)]
    pub from: String,
    /// A copied picture: the name of its PNG in history/ (and "<name>" + "-t" its thumbnail);
    /// empty for text.
    #[serde(default)]
    pub image: String,
    /// The picture's size in pixels.
    #[serde(default)]
    pub size: (u32, u32),
}

impl Entry {
    pub fn is_image(&self) -> bool {
        !self.image.is_empty()
    }
}

static LIST: OnceLock<Mutex<Vec<Entry>>> = OnceLock::new();
/// Goes up with every change of the list: an open window that sees it move shows the new list
/// (text from another computer arrives while the window is open).
static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times the list has changed so far (only its moving matters).
pub fn changes() -> u64 {
    CHANGES.load(std::sync::atomic::Ordering::SeqCst)
}

fn file() -> std::path::PathBuf {
    crate::config::dir().join("history.json")
}

fn list() -> std::sync::MutexGuard<'static, Vec<Entry>> {
    LIST.get_or_init(|| {
        let mut l: Vec<Entry> = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // (the file may have been restored or edited: a picture's name has to be one of this
        // folder's own, never a path to somewhere else; and no more entries than are kept)
        l.retain(|e| e.image.is_empty() || own_name(&e.image));
        l.truncate(MAX_ITEMS);
        Mutex::new(l)
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

fn folder() -> std::path::PathBuf {
    crate::config::dir().join("history")
}

/// When "Clear all" was last used on this computer (seconds since 1970; 0: never), kept in
/// `history-cleared` beside the list. What was copied up to that moment is not taken from
/// another computer's history again: cleared here, it stays cleared here.
static CLEARED: std::sync::OnceLock<std::sync::atomic::AtomicU64> = std::sync::OnceLock::new();

fn cleared_file() -> std::path::PathBuf {
    crate::config::dir().join("history-cleared")
}

fn cleared() -> &'static std::sync::atomic::AtomicU64 {
    CLEARED.get_or_init(|| {
        let at = std::fs::read_to_string(cleared_file()).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
        std::sync::atomic::AtomicU64::new(at)
    })
}

/// See `CLEARED`.
pub fn cleared_at() -> u64 {
    cleared().load(std::sync::atomic::Ordering::SeqCst)
}

/// Where a picture entry's PNG is.
pub fn image_path(e: &Entry) -> Option<std::path::PathBuf> {
    e.is_image().then(|| folder().join(format!("{}.png", e.image)))
}

fn thumb_path(e: &Entry) -> std::path::PathBuf {
    folder().join(format!("{}-t.png", e.image))
}

/// A picture entry's thumbnail, as BGRA pixels: (width, height, pixels).
pub fn thumb(e: &Entry) -> Option<(u32, u32, Vec<u8>)> {
    if !e.is_image() {
        return None;
    }
    let img = crate::output::decode_png(&std::fs::read(thumb_path(e)).ok()?)?;
    Some((img.w, img.h, img.px))
}

/// The name of a picture entry (see `add_image`) if `file` is one of this folder's own files:
/// 24 hex digits, then ".png" or "-t.png". Anything else in the folder is not Skyshot's.
fn own_file(file: &str) -> Option<&str> {
    let stem = file.strip_suffix("-t.png").or_else(|| file.strip_suffix(".png"))?;
    own_name(stem).then_some(stem)
}

/// Whether this is a picture entry's own kind of name: 24 lowercase hex digits.
fn own_name(name: &str) -> bool {
    name.len() == 24 && name.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Deletes the files of picture entries that are no longer in the list: only files with a
/// picture entry's kind of name; whatever else someone put in the folder stays.
fn tidy(l: &[Entry]) {
    let keep: std::collections::HashSet<&str> = l.iter().filter(|e| e.is_image()).map(|e| e.image.as_str()).collect();
    if let Ok(dir) = std::fs::read_dir(folder()) {
        for f in dir.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if let Some(stem) = own_file(&name) {
                if !keep.contains(stem) && f.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    }
}

/// The name of something in the history, the same on every computer: 24 hex digits made
/// from what it is (a picture's PNG; a text with LF line ends).
fn id_of(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// A text's name (see `id_of`).
pub fn text_id(text: &str) -> String {
    id_of(text.replace("\r\n", "\n").as_bytes())
}

/// What the history holds, for another computer to see what it lacks: for each entry whether
/// it is a picture, its name, and when it was copied.
pub fn summary() -> Vec<(bool, String, u64)> {
    list().iter().map(|e| if e.is_image() { (true, e.image.clone(), e.at) } else { (false, text_id(&e.text), e.at) }).collect()
}

/// The entries of this history that the other computer's (`theirs`, its `summary`) lacks,
/// newest first. When its history is full, nothing older than its oldest entry: it would have
/// no room for it.
///
/// `since` is when the other computer last cleared its history (0: never): nothing copied up
/// to then, which it would not take.
pub fn lacking(theirs: &[(bool, String, u64)], since: u64) -> Vec<Entry> {
    let has: std::collections::HashSet<(bool, &str)> = theirs.iter().map(|(p, id, _)| (*p, id.as_str())).collect();
    let floor = if theirs.len() >= MAX_ITEMS { theirs.iter().map(|(_, _, at)| *at).min().unwrap_or(0) } else { 0 };
    let floor = floor.max(since);
    list()
        .iter()
        .filter(|e| e.at > floor || floor == 0)
        .filter(|e| if e.is_image() { !has.contains(&(true, e.image.as_str())) } else { !has.contains(&(false, text_id(&e.text).as_str())) })
        .cloned()
        .collect()
}

/// Where an entry copied at `at` goes in the list (newest first), or None when the list is
/// full of newer ones.
fn place(l: &[Entry], at: u64) -> Option<usize> {
    let i = l.iter().position(|e| e.at < at).unwrap_or(l.len());
    (i < MAX_ITEMS).then_some(i)
}

/// Text from another computer's history (copied there at `at`, by `from`): it goes in at its
/// own time, not on top, and the clipboard is not touched. False when it was there already
/// or is older than everything kept.
pub fn merge_text(text: &str, at: u64, from: &str) -> bool {
    // (copied before this computer's history was last cleared: it stays cleared)
    if text.trim().is_empty() || text.len() > MAX_BYTES || at <= cleared_at() {
        return false;
    }
    let mut l = list();
    if l.iter().any(|e| !e.is_image() && same(&e.text, text)) {
        return false;
    }
    let at = at.min(now());
    let Some(i) = place(&l, at) else { return false };
    l.insert(i, Entry { text: text.to_string(), at, from: from.chars().take(64).collect(), image: String::new(), size: (0, 0) });
    l.truncate(MAX_ITEMS);
    save(&l);
    tidy(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// A picture from another computer's history: as `merge_text`.
pub fn merge_image(img: &crate::output::Image, png: &[u8], at: u64, from: &str) -> bool {
    // (copied before this computer's history was last cleared: it stays cleared)
    if png.len() > MAX_IMAGE_BYTES || img.w == 0 || img.h == 0 || at <= cleared_at() {
        return false;
    }
    let name = id_of(png);
    let mut l = list();
    if l.iter().any(|e| e.image == name) {
        return false;
    }
    let at = at.min(now());
    let Some(i) = place(&l, at) else { return false };
    let e = Entry { text: String::new(), at, from: from.chars().take(64).collect(), image: name, size: (img.w, img.h) };
    if !store_image(&e, img, png) {
        return false;
    }
    l.insert(i, e);
    l.truncate(MAX_ITEMS);
    save(&l);
    tidy(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// Writes a picture entry's PNG and its thumbnail into the history's folder.
fn store_image(e: &Entry, img: &crate::output::Image, png: &[u8]) -> bool {
    let _ = std::fs::create_dir_all(folder());
    let small = crate::output::shrink(img, THUMB_W, THUMB_H);
    let ok = std::fs::write(image_path(e).unwrap(), png).is_ok() && crate::output::encode_png(&small).map(|d| std::fs::write(thumb_path(e), d).is_ok()).unwrap_or(false);
    if !ok {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in [image_path(e).unwrap(), thumb_path(e)] {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
        }
    }
    true
}

/// A screenshot Skyshot copied: to the top of the list, with a thumbnail. `png` is the same
/// picture packed (it is what is kept). The same picture again goes to the top, once.
pub fn add_image(img: &crate::output::Image, png: &[u8], from: Option<&str>) {
    if png.len() > MAX_IMAGE_BYTES || img.w == 0 || img.h == 0 {
        return;
    }
    let name = id_of(png);
    let mut l = list();
    if let Some(i) = l.iter().position(|e| e.image == name) {
        let mut e = l.remove(i);
        e.at = now();
        // (it says where it came from last: this computer, or the one that sent it now)
        e.from = from.unwrap_or_default().to_string();
        l.insert(0, e);
    } else {
        let e = Entry { text: String::new(), at: now(), from: from.unwrap_or_default().to_string(), image: name, size: (img.w, img.h) };
        if !store_image(&e, img, png) {
            return;
        }
        l.insert(0, e);
        l.truncate(MAX_ITEMS);
    }
    save(&l);
    tidy(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn save(l: &[Entry]) {
    let _ = std::fs::create_dir_all(crate::config::dir());
    let Ok(json) = serde_json::to_string(l) else { return };
    // (written beside and put in place: a write that fails halfway leaves the list as it was)
    crate::config::write_safely(&file(), json.as_bytes());
    // (only this user may read it: what was copied can be private)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file(), std::fs::Permissions::from_mode(0o600));
    }
}

/// The same text, whatever its line ends.
fn same(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// Text was copied on this computer (`from` None) or came from another one (its name). It goes
/// to the top; the same text further down is taken out, so that it is there once.
pub fn add(text: &str, from: Option<&str>) {
    if text.trim().is_empty() || text.len() > MAX_BYTES {
        return;
    }
    let mut l = list();
    if l.first().map(|e| !e.is_image() && same(&e.text, text)).unwrap_or(false) {
        // (copied again, or the clipboard change that a clip from another computer caused)
        if let Some(f) = from {
            l[0].from = f.to_string();
            save(&l);
            CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        return;
    }
    l.retain(|e| e.is_image() || !same(&e.text, text));
    l.insert(0, Entry { text: text.to_string(), at: now(), from: from.unwrap_or_default().to_string(), image: String::new(), size: (0, 0) });
    l.truncate(MAX_ITEMS);
    save(&l);
    tidy(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// The entries, newest first.
pub fn entries() -> Vec<Entry> {
    list().clone()
}

/// "Clear all": the list and its file are emptied.
pub fn clear() {
    let mut l = list();
    l.clear();
    save(&l);
    // (remembered: what was in it, and anything as old, is not brought back from the other
    // computers when they connect)
    let at = now();
    cleared().store(at, std::sync::atomic::Ordering::SeqCst);
    crate::config::write_safely(&cleared_file(), at.to_string().as_bytes());
    // (its own pictures go; the folder itself only when nothing else is in it)
    tidy(&l);
    let _ = std::fs::remove_dir(folder());
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// How long ago, in a few letters: "now", "5 min", "3 h", "2 d".
pub fn age(at: u64) -> String {
    let s = now().saturating_sub(at);
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86_399 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    }
}
