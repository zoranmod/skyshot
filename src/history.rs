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
/// The most the user can set it to (Settings). Not without end: a picture in the history is a
/// file of several megabytes (held in memory while the history is not kept after a restart), and
/// a history without a limit would fill the disk without a word.
pub const MOST_ITEMS: usize = 1000;

/// How many entries are kept now: the user's choice, 1 to `MOST_ITEMS` (`MAX_ITEMS` unless
/// changed).
pub fn max_items() -> usize {
    policy().1.load(std::sync::atomic::Ordering::SeqCst).clamp(1, MOST_ITEMS)
}

/// Whether the history is still there after Skyshot was closed and opened again (the user's
/// choice; pinned entries always are).
fn kept() -> bool {
    policy().0.load(std::sync::atomic::Ordering::SeqCst)
}

/// The two choices (kept or not, how many), held for the whole program: every thread reads
/// its own copy of the settings, and a connection's thread that was already running would go
/// on with the choices as they were when it started.
static POLICY: OnceLock<(std::sync::atomic::AtomicBool, std::sync::atomic::AtomicUsize)> = OnceLock::new();

fn policy() -> &'static (std::sync::atomic::AtomicBool, std::sync::atomic::AtomicUsize) {
    POLICY.get_or_init(|| {
        let c = crate::config::get();
        (std::sync::atomic::AtomicBool::new(c.history_keep), std::sync::atomic::AtomicUsize::new(c.history_max))
    })
}

/// Sets the two choices for the whole program (`settings_changed` does it from the settings).
fn set_policy(keep: bool, max: usize) {
    policy().0.store(keep, std::sync::atomic::Ordering::SeqCst);
    policy().1.store(max, std::sync::atomic::Ordering::SeqCst);
}

/// The pictures of entries that are not to be on the disk (the history is not kept, and the
/// entry is not pinned): name -> (the PNG, its thumbnail's PNG). Gone when Skyshot quits.
static MEM: Mutex<Option<std::collections::HashMap<String, (Vec<u8>, Vec<u8>)>>> = Mutex::new(None);

fn mem() -> std::sync::MutexGuard<'static, Option<std::collections::HashMap<String, (Vec<u8>, Vec<u8>)>>> {
    let mut g = MEM.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Default::default);
    g
}

/// Whether this entry's picture belongs on the disk.
fn on_disk(e: &Entry) -> bool {
    kept() || e.pinned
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
    // (the pictures held in memory together: the oldest go while they take too much)
    let sizes: std::collections::HashMap<String, usize> = mem().as_ref().map(|m| m.iter().map(|(k, (a, b))| (k.clone(), a.len() + b.len())).collect()).unwrap_or_default();
    let mut total: usize = l.iter().filter_map(|e| sizes.get(&e.image)).sum();
    while total > MEM_BUDGET {
        let Some(i) = l.iter().rposition(|e| !e.pinned && sizes.contains_key(&e.image)) else { break };
        total -= sizes[&l[i].image];
        l.remove(i);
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
        let mut l: Vec<Entry> = match std::fs::read_to_string(file()) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(l) => l,
                // (not a list: kept aside, not written over with an empty one)
                Err(_) if !s.trim().is_empty() => {
                    crate::config::set_aside(&file());
                    Vec::new()
                }
                Err(_) => Vec::new(),
            },
            Err(_) => Vec::new(),
        };
        // (the file may have been restored or edited: a picture's name has to be one of this
        // folder's own, never a path to somewhere else; and no more entries than are kept)
        l.retain(|e| e.image.is_empty() || own_name(&e.image));
        if !kept() {
            // Not kept from one run to the next: whatever an earlier run left is given up
            // now, but for the pinned entries. As after "Clear all", it is not taken back
            // from another computer's history either: the moment is remembered whether or
            // not anything was written (an unpinned entry never is, while this is off).
            let at = now();
            cleared().store(at, std::sync::atomic::Ordering::SeqCst);
            crate::config::write_safely(&cleared_file(), at.to_string().as_bytes());
            l.retain(|e| e.pinned);
            order(&mut l);
            // (pictures an earlier run left on the disk go too)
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

/// A picture entry's PNG, wherever it is held (memory, when it is not to be on the disk).
pub fn image_png(e: &Entry) -> Option<Vec<u8>> {
    if !e.is_image() {
        return None;
    }
    if let Some((png, _)) = mem().as_ref().and_then(|m| m.get(&e.image)) {
        return Some(png.clone());
    }
    std::fs::read(image_path(e)?).ok()
}

/// A picture entry's thumbnail, as BGRA pixels: (width, height, pixels).
pub fn thumb(e: &Entry) -> Option<(u32, u32, Vec<u8>)> {
    if !e.is_image() {
        return None;
    }
    let held = mem().as_ref().and_then(|m| m.get(&e.image)).map(|(_, t)| t.clone());
    let png = match held {
        Some(t) => t,
        None => std::fs::read(thumb_path(e)).ok()?,
    };
    let img = crate::output::decode_png(&png)?;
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
    forget(l);
    // (a picture that is not to be on the disk loses its files only once it is held in
    // memory: one that could not be taken there, a thumbnail that would not read, stays)
    let held: std::collections::HashSet<String> = mem().as_ref().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let keep: std::collections::HashSet<&str> = l.iter().filter(|e| e.is_image() && (on_disk(e) || !held.contains(&e.image))).map(|e| e.image.as_str()).collect();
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
    // (later also than an unpinning heard from another computer whose clock runs ahead)
    l[i].pin_at = now().max(l[i].pin_at.saturating_add(1)).max(unpinned_at(pic, id).saturating_add(1));
    let e = l[i].clone();
    if !on {
        note_unpinned(pic, id, e.pin_at);
    }
    order(&mut l);
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Some(e)
}

/// Another computer says this entry was pinned or unpinned at `at`: the later choice counts.
/// (An entry this history does not hold: an unpinning is remembered all the same, so that it
/// is not taken as pinned from a third computer that has not heard yet.)
pub fn apply_pin(pic: bool, id: &str, on: bool, at: u64) {
    // (`at` is taken as it was said, also when the other computer's clock runs ahead of this
    // one: cut down to this clock, a choice made here straight after it was given the same
    // moment as the one it followed, and lost to it on the other computer)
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
            // (a list that could not be written deletes nothing: the old one names the pictures)
            commit(&l);
            CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        Some(i) if l[i].pin_at < at => {
            // (the same choice, made later: written too, or an older choice the other way
            // would count again after a restart)
            l[i].pin_at = at;
            commit(&l);
        }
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
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// A pinned picture from another computer: as `merge_pinned_text`.
pub fn merge_pinned_image(img: &crate::output::Image, png: &[u8], at: u64, pin_at: u64, from: &str) -> bool {
    if png.len() > MAX_IMAGE_BYTES || img.w == 0 || img.h == 0 {
        return false;
    }
    let name = id_of(png);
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
    commit(&l);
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
    // (looked at again now that the list is held: "Clear all" may have come in between)
    if at <= cleared_at() {
        return false;
    }
    if l.iter().any(|e| !e.is_image() && same(&e.text, text)) {
        return false;
    }
    let at = at.min(now());
    if !has_place(&l, at) {
        return false;
    }
    l.push(Entry { text: text.to_string(), at, from: from.chars().take(64).collect(), ..Default::default() });
    order(&mut l);
    commit(&l);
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
    // (looked at again now that the list is held: "Clear all" may have come in between)
    if at <= cleared_at() {
        return false;
    }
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
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// Keeps a picture entry's PNG and its thumbnail: in the history's folder, or in memory when
/// the entry is not to be on the disk.
fn store_image(e: &Entry, img: &crate::output::Image, png: &[u8]) -> bool {
    let small = crate::output::shrink(img, THUMB_W, THUMB_H);
    let Some(small) = crate::output::encode_png(&small) else { return false };
    if !on_disk(e) {
        if let Some(m) = mem().as_mut() {
            m.insert(e.image.clone(), (png.to_vec(), small));
        }
        return true;
    }
    write_image(e, png, &small)
}

/// Writes a picture entry's PNG and its thumbnail into the history's folder.
fn write_image(e: &Entry, png: &[u8], small: &[u8]) -> bool {
    let _ = std::fs::create_dir_all(folder());
    let ok = std::fs::write(image_path(e).unwrap(), png).is_ok() && std::fs::write(thumb_path(e), small).is_ok();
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

/// Puts every picture where it belongs now: one that is to be on the disk and is held in
/// memory is written (an entry was pinned, or the history is kept again); one that is not to
/// be on the disk and is there is taken into memory (its files go once the list is written).
fn settle(l: &[Entry]) {
    for e in l.iter().filter(|e| e.is_image()) {
        let held = mem().as_ref().map(|m| m.contains_key(&e.image)).unwrap_or(false);
        if on_disk(e) && held {
            let pair = mem().as_ref().and_then(|m| m.get(&e.image).cloned());
            if let Some((png, small)) = pair {
                if write_image(e, &png, &small) {
                    if let Some(m) = mem().as_mut() {
                        m.remove(&e.image);
                    }
                }
            }
        } else if !on_disk(e) && !held {
            let png = image_path(e).and_then(|p| std::fs::read(p).ok());
            let small = std::fs::read(thumb_path(e)).ok();
            if let (Some(png), Some(small)) = (png, small) {
                if let Some(m) = mem().as_mut() {
                    m.insert(e.image.clone(), (png, small));
                }
            }
        }
    }
}

/// Lets go of the pictures held in memory whose entries have left the list.
fn forget(l: &[Entry]) {
    if let Some(m) = mem().as_mut() {
        m.retain(|name, _| l.iter().any(|e| e.image == *name));
    }
}

/// How much the pictures held in memory may take together. Past it the oldest of them leave
/// the list (see `order`): a hundred large screenshots would otherwise take gigabytes.
const MEM_BUDGET: usize = 256 * 1024 * 1024;

/// Makes a change to the list last: the pictures go where they belong, the list is written,
/// and only then is anything that left it deleted. False when the list could not be written:
/// then the disk is as it was, the old list still names its pictures, and nothing is deleted.
fn commit(l: &[Entry]) -> bool {
    settle(l);
    if !save(l) {
        // (what left the list is of no use in memory, written or not)
        forget(l);
        return false;
    }
    tidy(l);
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
    commit(&l);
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
    // (only this user may read it: what was copied can be private; and only when it was
    // written, or whatever stands in its place would be changed)
    #[cfg(unix)]
    if ok {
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
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// How many entries hold text and how many a picture, counted where they are (nothing is
/// copied: the window's pills ask at every drawing).
pub fn counts() -> (usize, usize) {
    let l = list();
    let pictures = l.iter().filter(|e| e.is_image()).count();
    (l.len() - pictures, pictures)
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
    // The moment is remembered first, on the disk: what was in the list, and anything as old,
    // is not brought back from the other computers when they connect. If it cannot be
    // written, nothing is cleared (a list emptied without it came back at the next start).
    let before = cleared_at();
    let at = now();
    if !crate::config::write_safely(&cleared_file(), at.to_string().as_bytes()) {
        return false;
    }
    if !save(&kept) {
        // (the list stays as it was, so the moment goes back to what it was too: the two
        // are changed together or not at all)
        crate::config::write_safely(&cleared_file(), before.to_string().as_bytes());
        return false;
    }
    cleared().store(at, std::sync::atomic::Ordering::SeqCst);
    *l = kept;
    // (its own pictures go; the folder itself only when nothing else is in it)
    tidy(&l);
    let _ = std::fs::remove_dir(folder());
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// The settings of the history changed (how many entries, kept or not): the list is cut to
/// its new length and written as it is now to be written.
pub fn settings_changed() {
    let c = crate::config::get();
    let mut l = list();
    // (set while the list is held: every change of the list holds it from its first look at
    // the choices to its last, so none of them places a picture by one choice and tidies by
    // the other)
    set_policy(c.history_keep, c.history_max);
    order(&mut l);
    commit(&l);
    // (keeping was switched off: the pictures are in memory only now, and what is over its
    // limit goes at once, not at the next copy)
    let before = l.len();
    order(&mut l);
    if l.len() != before {
        commit(&l);
    }
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Called once when Skyshot starts: the history is read now, so that a history that is not
/// kept forgets the earlier run at the start of this one, and not at the first copy (what
/// another computer copied in between would be taken for the earlier run's).
pub fn start() {
    drop(list());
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

    /// Sets how many entries are kept, as Settings does, without the settings file.
    fn limit(n: usize) {
        let mut l = list();
        set_policy(kept(), n);
        order(&mut l);
        commit(&l);
    }

    /// Sets whether the history is kept, as Settings does, without the settings file.
    fn keep(on: bool) {
        let mut l = list();
        set_policy(on, max_items());
        order(&mut l);
        commit(&l);
    }

    /// A small made-up picture and its PNG.
    fn picture(seed: u8) -> (crate::output::Image, Vec<u8>) {
        let img = crate::output::Image { w: 8, h: 8, px: (0..8 * 8).flat_map(|i| [seed, (i * 3) as u8, 200, 255]).collect() };
        let png = crate::output::encode_png(&img).expect("a PNG");
        (img, png)
    }

    fn files_of(name: &str) -> (bool, bool) {
        (folder().join(format!("{name}.png")).exists(), folder().join(format!("{name}-t.png")).exists())
    }

    #[test]
    fn a_picture_of_a_history_that_is_not_kept_never_reaches_the_disk() {
        let _one = one();
        keep(false);
        let (img, png) = picture(11);
        let name = id_of(&png);
        add_image(&img, &png, None);
        let e = entries().into_iter().find(|e| e.image == name).expect("the entry");
        assert_eq!(files_of(&name), (false, false), "a picture file was written");
        // (it is there all the same while Skyshot runs: the picture and its thumbnail)
        assert_eq!(image_png(&e).as_deref(), Some(&png[..]));
        assert!(thumb(&e).is_some());
        assert!(on_disk_list().iter().all(|x| x.image != name));
        // (pinned, it is to be kept: now it is written)
        set_pin(true, &name, true).expect("pinned");
        assert_eq!(files_of(&name), (true, true));
        assert!(on_disk_list().iter().any(|x| x.image == name && x.pinned));
        // (unpinned again, its files go and it is still there to use)
        set_pin(true, &name, false).expect("unpinned");
        assert_eq!(files_of(&name), (false, false), "an unpinned picture stayed on the disk");
        let e = entries().into_iter().find(|e| e.image == name).expect("the entry");
        assert_eq!(image_png(&e).as_deref(), Some(&png[..]));
        keep(true);
    }

    #[test]
    fn switching_keeping_off_takes_the_pictures_off_the_disk_and_on_brings_them_back() {
        let _one = one();
        keep(true);
        let (img, png) = picture(12);
        let name = id_of(&png);
        add_image(&img, &png, None);
        assert_eq!(files_of(&name), (true, true));
        keep(false);
        assert_eq!(files_of(&name), (false, false));
        let e = entries().into_iter().find(|e| e.image == name).expect("the entry");
        assert_eq!(image_png(&e).as_deref(), Some(&png[..]));
        keep(true);
        assert_eq!(files_of(&name), (true, true));
        assert!(on_disk_list().iter().any(|x| x.image == name));
    }

    #[test]
    fn a_picture_from_another_computer_stays_off_the_disk_too() {
        let _one = one();
        start();
        // (nothing was cleared a moment ago: what comes from another computer is taken)
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        keep(false);
        let (img, png) = picture(13);
        let name = id_of(&png);
        assert!(merge_image(&img, &png, now(), "Other"));
        assert_eq!(files_of(&name), (false, false));
        assert!(on_disk_list().iter().all(|x| x.image != name));
        keep(true);
    }

    #[test]
    fn a_thread_that_was_already_running_follows_the_new_choices() {
        let _one = one();
        start();
        // (nothing was cleared a moment ago: what comes from another computer is taken)
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        keep(true);
        limit(MAX_ITEMS);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (ready, started) = std::sync::mpsc::channel::<()>();
        // (as a connection's thread: it reads the choices once before they change)
        let worker = std::thread::spawn(move || {
            assert_eq!(max_items(), MAX_ITEMS);
            assert!(kept());
            ready.send(()).unwrap();
            wait.recv().unwrap();
            assert!(merge_text("history test: from a thread already running", now(), "Other"));
            (max_items(), kept())
        });
        started.recv().unwrap();
        keep(false);
        limit(1);
        // (an empty list, and nothing cleared a moment ago: the one place is free)
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        go.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), (1, false));
        assert_eq!(unpinned_count(), 1);
        assert!(on_disk_list().iter().all(|e| e.pinned), "the thread wrote an unpinned entry");
        keep(true);
        limit(MAX_ITEMS);
    }

    #[test]
    fn a_history_that_is_not_kept_remembers_the_moment_it_started() {
        let _one = one();
        // (what the first reading of a run does when the history is not kept: see `list`)
        keep(false);
        let before = cleared_at();
        let at = now();
        cleared().store(at, std::sync::atomic::Ordering::SeqCst);
        assert!(cleared_at() >= before);
        // (an entry copied before that moment on another computer is not taken)
        assert!(!lacking_takes(at.saturating_sub(10)));
        keep(true);
    }

    /// Whether a text copied at `at` on another computer would be asked for now.
    fn lacking_takes(at: u64) -> bool {
        at > cleared_at()
    }

    #[test]
    fn a_clear_that_cannot_remember_its_moment_clears_nothing() {
        let _one = one();
        keep(true);
        add("history test: clear with the moment's file in the way", None);
        // (a folder where the moment's file goes: it cannot be put in place)
        let _ = std::fs::remove_file(cleared_file());
        std::fs::create_dir_all(cleared_file().join("in the way")).unwrap();
        let before = entries().len();
        assert!(!clear(), "a clear that could not be remembered said it worked");
        assert_eq!(entries().len(), before);
        std::fs::remove_dir_all(cleared_file()).unwrap();
        assert!(clear());
        assert_eq!(unpinned_count(), 0);
    }

    #[test]
    fn an_unpin_that_cannot_be_written_deletes_no_picture() {
        let _one = one();
        keep(true);
        let (img, png) = picture(14);
        let name = id_of(&png);
        add_image(&img, &png, None);
        set_pin(true, &name, true).expect("pinned");
        limit(1);
        // (a newer entry, so that the unpinned picture would fall off the list of one)
        add("history test: newer than the pinned picture", None);
        // (the list's file cannot be put in place: a folder is there)
        let list_file = file();
        let saved = std::fs::read(&list_file).unwrap();
        std::fs::remove_file(&list_file).unwrap();
        std::fs::create_dir_all(list_file.join("in the way")).unwrap();
        let at = entries().iter().find(|e| e.image == name).unwrap().pin_at;
        apply_pin(true, &name, false, at + 1);
        assert_eq!(files_of(&name), (true, true), "the picture was deleted though the list was not written");
        std::fs::remove_dir_all(&list_file).unwrap();
        std::fs::write(&list_file, saved).unwrap();
        limit(MAX_ITEMS);
        let _ = clear();
    }

    #[test]
    fn a_text_that_was_on_its_way_when_the_history_was_cleared_stays_gone() {
        let _one = one();
        start();
        keep(true);
        let text = "history test: on its way while the history was cleared";
        // (copied on another computer before the clear, and arriving after it)
        let at = now().saturating_sub(100);
        assert!(clear());
        assert!(!merge_text(text, at, "Other"));
        assert!(entries().iter().all(|e| e.text != text));
        assert!(on_disk_list().iter().all(|e| e.text != text));
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn a_clear_whose_list_cannot_be_written_leaves_its_moment_as_it_was() {
        let _one = one();
        start();
        keep(true);
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        crate::config::write_safely(&cleared_file(), b"0");
        add("history test: clear with the list's file in the way", None);
        let list_file = file();
        let saved = std::fs::read(&list_file).unwrap();
        std::fs::remove_file(&list_file).unwrap();
        std::fs::create_dir_all(list_file.join("in the way")).unwrap();
        assert!(!clear());
        // (neither the list nor the moment moved: an older text from another computer is
        // still taken, now and after a restart)
        assert_eq!(cleared_at(), 0);
        assert_eq!(std::fs::read_to_string(cleared_file()).unwrap().trim(), "0");
        assert!(entries().iter().any(|e| e.text == "history test: clear with the list's file in the way"));
        std::fs::remove_dir_all(&list_file).unwrap();
        std::fs::write(&list_file, saved).unwrap();
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn a_picture_whose_thumbnail_cannot_be_read_keeps_its_file_when_keeping_goes_off() {
        let _one = one();
        start();
        keep(true);
        let (img, png) = picture(15);
        let name = id_of(&png);
        add_image(&img, &png, None);
        // (the thumbnail is lost: the picture cannot be taken into memory whole)
        std::fs::remove_file(folder().join(format!("{name}-t.png"))).unwrap();
        keep(false);
        assert!(folder().join(format!("{name}.png")).exists(), "the only copy of the picture was deleted");
        keep(true);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn pictures_held_in_memory_leave_it_when_they_leave_the_list() {
        let _one = one();
        start();
        keep(false);
        limit(1);
        let mut names = Vec::new();
        for seed in 20..26 {
            let (img, png) = picture(seed);
            names.push(id_of(&png));
            add_image(&img, &png, None);
        }
        let held = mem().as_ref().map(|m| names.iter().filter(|n| m.contains_key(*n)).count()).unwrap_or(0);
        assert_eq!(held, 1, "pictures that left the list are still held");
        keep(true);
        limit(MAX_ITEMS);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    fn on_disk_list() -> Vec<Entry> {
        on_disk()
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
        assert_eq!(MOST_ITEMS, 1000);
        assert_eq!(crate::config::Config::default().history_max, 50);
        assert!(crate::config::Config::default().history_keep);
    }

    #[test]
    fn the_number_kept_stays_between_one_and_a_thousand() {
        let _one = one();
        for (set, want) in [(0, 1), (1, 1), (7, 7), (50, 50), (100, 100), (101, 101), (1000, 1000), (1001, 1000), (usize::MAX, 1000)] {
            set_policy(true, set);
            assert_eq!(max_items(), want);
        }
        set_policy(true, MAX_ITEMS);
    }

    #[test]
    fn a_smaller_number_cuts_the_list_and_keeps_the_newest() {
        let _one = one();
        for i in 0..8 {
            add(&format!("history test: number kept, entry {i}"), None);
        }
        limit(3);
        assert_eq!(unpinned_count(), 3);
        // (the newest is still on top, and a new one pushes the oldest out)
        add("history test: number kept, the newest", None);
        let l: Vec<Entry> = entries().into_iter().filter(|e| !e.pinned).collect();
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].text, "history test: number kept, the newest");
        limit(1);
        assert_eq!(unpinned_count(), 1);
        limit(MAX_ITEMS);
    }

    #[test]
    fn pinned_entries_are_apart_from_the_number_kept() {
        let _one = one();
        let text = "history test: pinned, apart from the number kept";
        add(text, None);
        set_pin(false, &text_id(text), true).expect("pinned");
        limit(1);
        add("history test: one more, a", None);
        add("history test: one more, b", None);
        assert!(pinned(text));
        assert_eq!(unpinned_count(), 1);
        limit(MAX_ITEMS);
        set_pin(false, &text_id(text), false);
    }

    #[test]
    fn a_history_that_is_not_kept_writes_only_its_pinned_entries() {
        let _one = one();
        let (plain, kept_text) = ("history test: not kept, plain", "history test: not kept, pinned");
        add(plain, None);
        add(kept_text, None);
        set_pin(false, &text_id(kept_text), true).expect("pinned");
        keep(false);
        // (still there while Skyshot runs)
        assert!(entries().iter().any(|e| e.text == plain));
        let disk = on_disk();
        assert!(disk.iter().all(|e| e.pinned), "an unpinned entry was written");
        assert!(disk.iter().any(|e| e.text == kept_text));
        // (a new copy does not get written either)
        add("history test: not kept, copied later", None);
        assert!(on_disk().iter().all(|e| e.pinned));
        // (kept again: everything is written)
        keep(true);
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
    fn a_pin_after_an_unpin_from_a_computer_whose_clock_is_ahead_is_the_later_choice() {
        let _one = one();
        let text = "history test: pinned again after an unpin from a faster clock";
        add(text, None);
        let id = text_id(text);
        set_pin(false, &id, true).expect("pinned");
        // (the other computer's clock is three seconds ahead; it unpins)
        let theirs = now() + 3;
        apply_pin(false, &id, false, theirs);
        assert!(!pinned(text));
        assert_eq!(entries().iter().find(|e| e.text == text).unwrap().pin_at, theirs, "the moment it said was cut down");
        // (pinned here again at once: later than what was heard, so that the other one takes it)
        let again = set_pin(false, &id, true).expect("pinned again");
        assert!(again.pin_at > theirs, "{} is not later than {theirs}", again.pin_at);
        // (and the other computer's old unpin, told once more, does not undo it)
        apply_pin(false, &id, false, theirs);
        assert!(pinned(text));
        // (the same when the entry had gone from this list before it was pinned again)
        let text = "history test: unpinned elsewhere while not here";
        let id = text_id(text);
        apply_pin(false, &id, false, theirs + 5);
        add(text, None);
        let e = set_pin(false, &id, true).expect("pinned");
        assert!(e.pin_at > theirs + 5);
        set_pin(false, &id, false);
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
