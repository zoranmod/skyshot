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

/// How many entries are kept (pinned ones apart: they stay until they are unpinned).
pub const MAX_ITEMS: usize = 50;
/// The most the user can set it to (Settings).
pub const MOST_ITEMS: usize = 100;

/// How many entries are kept now: the user's choice, 1 to `MOST_ITEMS` (`MAX_ITEMS` unless
/// changed).
pub fn max_items() -> usize {
    crate::config::get().history_max.clamp(1, MOST_ITEMS)
}

/// Whether the history is still there after Skyshot was closed and opened again (the user's
/// choice; pinned entries always are).
fn kept() -> bool {
    crate::config::get().history_keep
}
/// How many entries can be pinned.
pub const MAX_PINNED: usize = 30;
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
    /// Pinned: it stands above the rest, does not fall off the list and stays through "Clear
    /// all", on every computer of the group.
    #[serde(default)]
    pub pinned: bool,
    /// When it was last pinned or unpinned (seconds since 1970; 0: never): between two
    /// computers the later choice counts.
    #[serde(default)]
    pub pin_at: u64,
}

impl Entry {
    pub fn is_image(&self) -> bool {
        !self.image.is_empty()
    }

    /// Whether it is a picture, and its name (the same on every computer: see `id_of`).
    pub fn id(&self) -> (bool, String) {
        if self.is_image() {
            (true, self.image.clone())
        } else {
            (false, text_id(&self.text))
        }
    }
}

/// Puts the list in its order: the pinned entries first (the last pinned on top), then the
/// rest, newest first; and keeps no more of either than there is room for.
fn order(l: &mut Vec<Entry>) {
    l.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(if a.pinned { b.pin_at.cmp(&a.pin_at) } else { b.at.cmp(&a.at) }));
    let mut pinned = 0;
    for e in l.iter_mut() {
        if e.pinned {
            pinned += 1;
            // (more than can be pinned: the ones pinned longest ago go back among the rest)
            if pinned > MAX_PINNED {
                e.pinned = false;
            }
        }
    }
    if pinned > MAX_PINNED {
        l.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(if a.pinned { b.pin_at.cmp(&a.pin_at) } else { b.at.cmp(&a.at) }));
    }
    let keep = l.iter().filter(|e| e.pinned).count() + max_items();
    l.truncate(keep);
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
        if !kept() {
            // Not kept from one run to the next: whatever an earlier run left is given up
            // now, but for the pinned entries. As after "Clear all", it is not taken back
            // from another computer's history either.
            if l.iter().any(|e| !e.pinned) {
                let at = now();
                cleared().store(at, std::sync::atomic::Ordering::SeqCst);
                crate::config::write_safely(&cleared_file(), at.to_string().as_bytes());
            }
            l.retain(|e| e.pinned);
            order(&mut l);
            if save(&l) {
                tidy(&l);
            }
            return Mutex::new(l);
        }
        order(&mut l);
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

/// One entry as another computer is told of it: whether it is a picture, its name, when it was
/// copied, whether it is pinned and since when that is so.
pub type Held = (bool, String, u64, bool, u64);

/// What the history holds, for another computer to see what it lacks.
pub fn summary() -> Vec<Held> {
    list()
        .iter()
        .map(|e| {
            let (pic, id) = e.id();
            (pic, id, e.at, e.pinned, e.pin_at)
        })
        .collect()
}

// ---- pinned entries ----

/// The entries that were unpinned here and are no longer in the list, with when: a computer
/// that still has one pinned from before learns that it was unpinned since. Kept in
/// `history-unpinned.json` beside the list; (picture, name) -> when.
static UNPINNED: OnceLock<Mutex<Vec<(bool, String, u64)>>> = OnceLock::new();

fn unpinned_file() -> std::path::PathBuf {
    crate::config::dir().join("history-unpinned.json")
}

fn unpinned_list() -> std::sync::MutexGuard<'static, Vec<(bool, String, u64)>> {
    UNPINNED
        .get_or_init(|| Mutex::new(std::fs::read_to_string(unpinned_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// What was unpinned here, for another computer (see `UNPINNED`).
pub fn unpinned() -> Vec<(bool, String, u64)> {
    unpinned_list().clone()
}

fn note_unpinned(pic: bool, id: &str, at: u64) {
    let mut u = unpinned_list();
    u.retain(|(p, i, _)| !(*p == pic && i == id));
    u.insert(0, (pic, id.to_string(), at));
    // (few enough that what is told of the history stays a small message)
    u.truncate(100);
    if let Ok(json) = serde_json::to_string(&*u) {
        crate::config::write_safely(&unpinned_file(), json.as_bytes());
    }
}

/// When this was unpinned here, if it was (0: never).
fn unpinned_at(pic: bool, id: &str) -> u64 {
    unpinned_list().iter().find(|(p, i, _)| *p == pic && i == id).map(|(_, _, at)| *at).unwrap_or(0)
}

/// Pins or unpins the entry with this name, by hand on this computer. Returns the entry as it
/// is now (to tell the other computers), or None when there is no such entry or no room.
pub fn set_pin(pic: bool, id: &str, on: bool) -> Option<Entry> {
    let mut l = list();
    if on && l.iter().filter(|e| e.pinned).count() >= MAX_PINNED {
        return None;
    }
    let i = l.iter().position(|e| e.id() == (pic, id.to_string()))?;
    l[i].pinned = on;
    // (always later than the choice before it: a pin and an unpin within one second are
    // still told apart by the other computers)
    l[i].pin_at = now().max(l[i].pin_at + 1);
    let e = l[i].clone();
    if !on {
        note_unpinned(pic, id, e.pin_at);
    }
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Some(e)
}

/// Another computer says this entry was pinned or unpinned at `at`: the later choice counts.
/// (An entry this history does not hold: an unpinning is remembered all the same, so that it
/// is not taken as pinned from a third computer that has not heard yet.)
pub fn apply_pin(pic: bool, id: &str, on: bool, at: u64) {
    // (a moment ahead is let through: a pin and an unpin within one second are a second apart)
    let at = at.min(now() + 2);
    let mut l = list();
    match l.iter().position(|e| e.id() == (pic, id.to_string())) {
        // (the later choice; made in the same second, the unpin counts, on every computer)
        Some(i) if l[i].pinned != on && (l[i].pin_at < at || (l[i].pin_at == at && !on)) => {
            l[i].pinned = on;
            l[i].pin_at = at;
            if !on {
                note_unpinned(pic, id, at);
            }
            order(&mut l);
            save(&l);
            tidy(&l);
            CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        Some(i) if l[i].pin_at < at => l[i].pin_at = at,
        Some(_) => {}
        None if !on && unpinned_at(pic, id) < at => note_unpinned(pic, id, at),
        None => {}
    }
}

/// This computer's pinned entries that the other one's history (`theirs`) does not hold.
pub fn pinned_lacking(theirs: &[Held]) -> Vec<Entry> {
    let has: std::collections::HashSet<(bool, &str)> = theirs.iter().map(|(p, id, ..)| (*p, id.as_str())).collect();
    list().iter().filter(|e| e.pinned).filter(|e| { let (pic, id) = e.id(); !has.contains(&(pic, id.as_str())) }).cloned().collect()
}

/// A pinned text from another computer (pinned there at `pin_at`): into this history, pinned,
/// whatever its age and whenever this history was cleared. Not when it was unpinned here later.
pub fn merge_pinned_text(text: &str, at: u64, pin_at: u64, from: &str) -> bool {
    if text.trim().is_empty() || text.len() > MAX_BYTES {
        return false;
    }
    let id = text_id(text);
    let pin_at = pin_at.min(now() + 2);
    if unpinned_at(false, &id) >= pin_at {
        return false;
    }
    let mut l = list();
    match l.iter().position(|e| !e.is_image() && same(&e.text, text)) {
        Some(i) if l[i].pin_at >= pin_at => return false,
        Some(i) => {
            l[i].pinned = true;
            l[i].pin_at = pin_at;
        }
        None => l.push(Entry { text: text.to_string(), at: at.min(now()), from: from.chars().take(64).collect(), pinned: true, pin_at, ..Default::default() }),
    }
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// A pinned picture from another computer: as `merge_pinned_text`.
pub fn merge_pinned_image(img: &crate::output::Image, png: &[u8], at: u64, pin_at: u64, from: &str) -> bool {
    if png.len() > MAX_IMAGE_BYTES || img.w == 0 || img.h == 0 {
        return false;
    }
    let name = id_of(png);
    let pin_at = pin_at.min(now() + 2);
    if unpinned_at(true, &name) >= pin_at {
        return false;
    }
    let mut l = list();
    match l.iter().position(|e| e.image == name) {
        Some(i) if l[i].pin_at >= pin_at => return false,
        Some(i) => {
            l[i].pinned = true;
            l[i].pin_at = pin_at;
        }
        None => {
            let e = Entry { at: at.min(now()), from: from.chars().take(64).collect(), image: name, size: (img.w, img.h), pinned: true, pin_at, ..Default::default() };
            if !store_image(&e, img, png) {
                return false;
            }
            l.push(e);
        }
    }
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// The entries of this history that the other computer's (`theirs`, its `summary`) lacks,
/// newest first. When its history is full, nothing older than its oldest entry: it would have
/// no room for it.
///
/// `since` is when the other computer last cleared its history (0: never): nothing copied up
/// to then, which it would not take.
///
/// Pinned entries are not among them: they go their own way (`pinned_lacking`).
pub fn lacking(theirs: &[Held], since: u64) -> Vec<Entry> {
    let has: std::collections::HashSet<(bool, &str)> = theirs.iter().map(|(p, id, ..)| (*p, id.as_str())).collect();
    let plain: Vec<u64> = theirs.iter().filter(|h| !h.3).map(|h| h.2).collect();
    let floor = if plain.len() >= max_items() { plain.iter().copied().min().unwrap_or(0) } else { 0 };
    let floor = floor.max(since);
    list()
        .iter()
        .filter(|e| !e.pinned)
        .filter(|e| e.at > floor || floor == 0)
        .filter(|e| { let (pic, id) = e.id(); !has.contains(&(pic, id.as_str())) })
        .cloned()
        .collect()
}

/// Whether an entry copied at `at` has a place among the unpinned ones (the list is not full
/// of newer ones).
fn has_place(l: &[Entry], at: u64) -> bool {
    l.iter().filter(|e| !e.pinned && e.at >= at).count() < max_items()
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
    if !has_place(&l, at) {
        return false;
    }
    l.push(Entry { text: text.to_string(), at, from: from.chars().take(64).collect(), ..Default::default() });
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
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
    if !has_place(&l, at) {
        return false;
    }
    let e = Entry { at, from: from.chars().take(64).collect(), image: name, size: (img.w, img.h), ..Default::default() };
    if !store_image(&e, img, png) {
        return false;
    }
    l.push(e);
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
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
        let e = Entry { at: now(), from: from.unwrap_or_default().to_string(), image: name, size: (img.w, img.h), ..Default::default() };
        if !store_image(&e, img, png) {
            return;
        }
        l.insert(0, e);
    }
    // (a pinned one stays among the pinned)
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Writes the list; false when it could not be written (the file is then as it was).
fn save(l: &[Entry]) -> bool {
    let _ = std::fs::create_dir_all(crate::config::dir());
    // (not kept from one run to the next: only the pinned entries are ever written)
    let json = if kept() { serde_json::to_string(l) } else { serde_json::to_string(&l.iter().filter(|e| e.pinned).collect::<Vec<_>>()) };
    let Ok(json) = json else { return false };
    // (written beside and put in place: a write that fails halfway leaves the list as it was)
    let ok = crate::config::write_safely(&file(), json.as_bytes());
    // (only this user may read it: what was copied can be private)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file(), std::fs::Permissions::from_mode(0o600));
    }
    ok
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
    if let Some(i) = l.iter().position(|e| !e.is_image() && same(&e.text, text)) {
        // A pinned text stays where it is, pinned. The newest unpinned one copied again (or
        // the clipboard change that a clip from another computer caused) stays too.
        let newest = l.iter().position(|e| !e.pinned) == Some(i);
        if l[i].pinned || newest {
            if let Some(f) = from {
                l[i].from = f.to_string();
                save(&l);
                CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            return;
        }
        l.remove(i);
    }
    // (in front: copied in the same second as the one before it, it is still the newer)
    l.insert(0, Entry { text: text.to_string(), at: now(), from: from.unwrap_or_default().to_string(), ..Default::default() });
    order(&mut l);
    // (pictures that left the list are deleted only once the new list is on the disk: if it
    // could not be written, the old list still names them)
    if save(&l) {
        tidy(&l);
    }
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// The entries, newest first.
pub fn entries() -> Vec<Entry> {
    list().clone()
}

/// "Clear all": the list is emptied of everything but the pinned entries, which stay until
/// they are unpinned.
/// False when the emptied list could not be written: then nothing was cleared (it used to
/// look empty, and was back at the next start).
pub fn clear() -> bool {
    let mut l = list();
    let kept: Vec<Entry> = l.iter().filter(|e| e.pinned).cloned().collect();
    if !save(&kept) {
        return false;
    }
    *l = kept;
    // (remembered: what was in it, and anything as old, is not brought back from the other
    // computers when they connect)
    let at = now();
    cleared().store(at, std::sync::atomic::Ordering::SeqCst);
    crate::config::write_safely(&cleared_file(), at.to_string().as_bytes());
    // (its own pictures go; the folder itself only when nothing else is in it)
    tidy(&l);
    let _ = std::fs::remove_dir(folder());
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// The settings of the history changed (how many entries, kept or not): the list is cut to
/// its new length and written as it is now to be written.
pub fn settings_changed() {
    let mut l = list();
    order(&mut l);
    if save(&l) && kept() {
        tidy(&l);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// (the tests here share one list and its settings: one at a time)
    static ONE: Mutex<()> = Mutex::new(());

    fn one() -> std::sync::MutexGuard<'static, ()> {
        ONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn unpinned_count() -> usize {
        entries().iter().filter(|e| !e.pinned).count()
    }

    fn on_disk() -> Vec<Entry> {
        std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    #[test]
    fn the_usual_number_kept_is_fifty() {
        let _one = one();
        assert_eq!(MAX_ITEMS, 50);
        assert_eq!(MOST_ITEMS, 100);
        assert_eq!(crate::config::Config::default().history_max, 50);
        assert!(crate::config::Config::default().history_keep);
    }

    #[test]
    fn the_number_kept_stays_between_one_and_a_hundred() {
        let _one = one();
        for (set, want) in [(0, 1), (1, 1), (7, 7), (50, 50), (100, 100), (101, 100), (usize::MAX, 100)] {
            crate::config::update(|c| c.history_max = set);
            assert_eq!(max_items(), want);
        }
        crate::config::update(|c| c.history_max = 50);
    }

    #[test]
    fn a_smaller_number_cuts_the_list_and_keeps_the_newest() {
        let _one = one();
        for i in 0..8 {
            add(&format!("history test: number kept, entry {i}"), None);
        }
        crate::config::update(|c| c.history_max = 3);
        settings_changed();
        assert_eq!(unpinned_count(), 3);
        // (the newest is still on top, and a new one pushes the oldest out)
        add("history test: number kept, the newest", None);
        let l: Vec<Entry> = entries().into_iter().filter(|e| !e.pinned).collect();
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].text, "history test: number kept, the newest");
        crate::config::update(|c| c.history_max = 1);
        settings_changed();
        assert_eq!(unpinned_count(), 1);
        crate::config::update(|c| c.history_max = 50);
        settings_changed();
    }

    #[test]
    fn pinned_entries_are_apart_from_the_number_kept() {
        let _one = one();
        let text = "history test: pinned, apart from the number kept";
        add(text, None);
        set_pin(false, &text_id(text), true).expect("pinned");
        crate::config::update(|c| c.history_max = 1);
        add("history test: one more, a", None);
        add("history test: one more, b", None);
        settings_changed();
        assert!(pinned(text));
        assert_eq!(unpinned_count(), 1);
        crate::config::update(|c| c.history_max = 50);
        set_pin(false, &text_id(text), false);
    }

    #[test]
    fn a_history_that_is_not_kept_writes_only_its_pinned_entries() {
        let _one = one();
        let (plain, kept_text) = ("history test: not kept, plain", "history test: not kept, pinned");
        add(plain, None);
        add(kept_text, None);
        set_pin(false, &text_id(kept_text), true).expect("pinned");
        crate::config::update(|c| c.history_keep = false);
        settings_changed();
        // (still there while Skyshot runs)
        assert!(entries().iter().any(|e| e.text == plain));
        let disk = on_disk();
        assert!(disk.iter().all(|e| e.pinned), "an unpinned entry was written");
        assert!(disk.iter().any(|e| e.text == kept_text));
        // (a new copy does not get written either)
        add("history test: not kept, copied later", None);
        assert!(on_disk().iter().all(|e| e.pinned));
        // (kept again: everything is written)
        crate::config::update(|c| c.history_keep = true);
        settings_changed();
        assert!(on_disk().iter().any(|e| e.text == plain));
        set_pin(false, &text_id(kept_text), false);
    }

    fn pinned(text: &str) -> bool {
        entries().iter().any(|e| !e.is_image() && e.text == text && e.pinned)
    }

    #[test]
    fn an_unpin_right_after_the_pin_is_the_later_choice() {
        let _one = one();
        add("history test: pinned and unpinned at once", None);
        let id = text_id("history test: pinned and unpinned at once");
        let a = set_pin(false, &id, true).expect("pinned");
        let b = set_pin(false, &id, false).expect("unpinned");
        assert!(a.pinned && !b.pinned);
        assert!(b.pin_at > a.pin_at, "{} then {}", a.pin_at, b.pin_at);
        // (what the other computers are told is later than the pin, too)
        assert!(unpinned_at(false, &id) > a.pin_at);
    }

    #[test]
    fn an_unpin_from_another_computer_in_the_same_second_counts() {
        let _one = one();
        let text = "history test: unpinned elsewhere in the same second";
        add(text, None);
        let id = text_id(text);
        let a = set_pin(false, &id, true).expect("pinned");
        apply_pin(false, &id, false, a.pin_at);
        assert!(!pinned(text));
        // (and a pin of that same second does not bring it back, here or there)
        apply_pin(false, &id, true, a.pin_at);
        assert!(!pinned(text));
        assert!(!merge_pinned_text(text, a.at, a.pin_at, "Other"));
        assert!(!pinned(text));
    }

    #[test]
    fn a_later_pin_from_another_computer_counts() {
        let _one = one();
        let text = "history test: pinned again elsewhere, later";
        add(text, None);
        let id = text_id(text);
        let a = set_pin(false, &id, true).expect("pinned");
        let b = set_pin(false, &id, false).expect("unpinned");
        assert!(merge_pinned_text(text, a.at, b.pin_at + 1, "Other"));
        assert!(pinned(text));
    }

    #[test]
    fn an_older_unpin_from_another_computer_does_nothing() {
        let _one = one();
        let text = "history test: an old unpin arrives late";
        add(text, None);
        let id = text_id(text);
        let a = set_pin(false, &id, true).expect("pinned");
        apply_pin(false, &id, false, a.pin_at - 1);
        assert!(pinned(text));
    }
}
