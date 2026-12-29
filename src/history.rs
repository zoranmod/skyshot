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

/// Whether the history is kept at all (`Config::history_on`), held for the whole program as
/// the choices above are.
static ON: OnceLock<std::sync::atomic::AtomicBool> = OnceLock::new();

/// Whether the history takes anything in: off, nothing new enters it and its pictures are not
/// read; what it holds stays until it is cleared.
pub fn on() -> bool {
    ON.get_or_init(|| std::sync::atomic::AtomicBool::new(crate::config::get().history_on)).load(std::sync::atomic::Ordering::SeqCst)
}

/// Whether text copied on this computer is wanted by anything: the history, or Devices
/// sharing copied text with the group. When neither is, the clipboard's contents are not read
/// at all (only its change count is followed).
pub fn copies_wanted() -> bool {
    copies_wanted_by(on(), crate::config::get().share_clip, crate::sync::active())
}

fn copies_wanted_by(history: bool, share_clip: bool, group: bool) -> bool {
    history || (share_clip && group)
}

// A picture decoded outside the list lock must not cross an off/on change.
static PAUSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn set_on(v: bool) {
    on();
    if ON.get().unwrap().swap(v, std::sync::atomic::Ordering::SeqCst) && !v {
        PAUSES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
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
    kept() || e.pinned || e.recovered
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
    /// The words on a picture, as the system's text recognition read them on this computer
    /// (see `read_pictures`): the history's window searches the pictures by them. None until
    /// the picture was read; empty when it holds no words. Kept with the entry, so a picture
    /// is read once; never told to another computer, which reads its own copy itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    // The index lost the pin state. Keep this picture locally until a deliberate Clear or pin.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recovered: bool,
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
/// rest, newest first; and keeps no more of the rest than there is room for.
///
/// A pinned entry is never unpinned here: only the user unpins (here or on another computer).
/// The limit of `MAX_PINNED` is kept where a pin comes in (`pin`, `apply_pin`, the merges):
/// cut here instead, pins from another computer pushed this one's own out of the list.
fn order(l: &mut Vec<Entry>) {
    l.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(if a.pinned { b.pin_at.cmp(&a.pin_at) } else { b.at.cmp(&a.at) }));
    let mut room = max_items();
    l.retain(|e| {
        if e.pinned || e.recovered { return true; }
        if room == 0 {
            return false;
        }
        room -= 1;
        true
    });
    // The pictures held in memory together, and those about to be taken there from the disk
    // (keeping was switched off), counted by the size of their files before any is read: the
    // oldest go while they take too much. Read first and cut after, a thousand pictures on the
    // disk were gigabytes in memory for a moment.
    let sizes: std::collections::HashMap<String, usize> = mem().as_ref().map(|m| m.iter().map(|(k, (a, b))| (k.clone(), a.len() + b.len())).collect()).unwrap_or_default();
    let cost: Vec<usize> = l.iter().map(|e| sizes.get(&e.image).copied().unwrap_or_else(|| if e.is_image() && !on_disk(e) { file_sizes(e) } else { 0 })).collect();
    let mut total: usize = cost.iter().sum();
    let mut i = l.len();
    while total > mem_budget() && i > 0 {
        i -= 1;
        if !l[i].pinned && cost[i] > 0 {
            total -= cost[i];
            l.remove(i);
        }
    }
}

/// What a picture entry's two files take on the disk, which is what they take in memory once
/// read; 0 when either is missing (such a picture is not taken into memory: see `settle`).
fn file_sizes(e: &Entry) -> usize {
    let size = |p: std::path::PathBuf| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len() as usize);
    match (image_path(e).and_then(size), size(thumb_path(e))) {
        (Some(a), Some(b)) if a > 0 && b > 0 => a + b,
        _ => 0,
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
        let mut l = read_list(&file());
        // (the file may have been restored or edited: a picture's name has to be one of this
        // folder's own, never a path to somewhere else; and no more entries than are kept)
        l.retain(|e| e.image.is_empty() || own_name(&e.image));
        if !kept() {
            // Not kept from one run to the next: whatever an earlier run left is given up
            // now, but for the pinned entries. As after "Clear all", it is not taken back
            // from another computer's history either: the moment is remembered whether or
            // not anything was written (an unpinned entry never is, while this is off).
            let at = now().max(cleared_at());
            cleared().store(at, std::sync::atomic::Ordering::SeqCst);
            write_note(&cleared_file(), at.to_string().as_bytes());
            l.retain(|e| e.pinned || e.recovered);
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

const LIST_BYTES: u64 = 128 * 1024 * 1024;

// Bound the number of allocations as well as the input bytes. A previous
// recovery can leave a set of pictures alongside a full list of new copies.
const RECOVERY_LIMIT: usize = MOST_ITEMS + MAX_PINNED;

// Unix seconds through the end of year 9999. A damaged timestamp at the
// integer limit would defeat every subsequent choice, even on this computer.
const LAST_PIN_TIME: u64 = 253_402_300_799;

fn parse_list(text: &str) -> Option<Vec<Entry>> {
    use serde::de::{Error, SeqAccess, Visitor};
    struct List;
    impl<'de> Visitor<'de> for List {
        type Value = Vec<Entry>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a history list")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut list = Vec::new();
            let (mut pins, mut recovered, mut recent) = (0, 0, 0);
            while let Some(mut e) = seq.next_element::<Entry>()? {
                if e.pin_at > LAST_PIN_TIME { e.pin_at = 0; }
                if e.at > LAST_PIN_TIME { e.at = 0; }
                if e.pinned { pins += 1; }
                else if e.recovered { recovered += 1; }
                else { recent += 1; }
                if pins > MAX_PINNED || recovered > RECOVERY_LIMIT || recent > MOST_ITEMS
                    || e.text.len() > MAX_BYTES || e.words.as_ref().is_some_and(|w| w.len() > MAX_WORDS)
                    || (e.recovered && !e.is_image()) || (e.is_image() && !own_name(&e.image)) {
                    return Err(A::Error::custom("invalid history entry"));
                }
                list.push(e);
            }
            Ok(list)
        }
    }
    let mut reader = serde_json::Deserializer::from_str(text);
    let list = serde::Deserializer::deserialize_seq(&mut reader, List).ok()?;
    reader.end().ok()?;
    Some(list)
}

fn readable_prefix(path: &std::path::Path) -> String {
    let Ok(mut bytes) = crate::config::read_limited(path, LIST_BYTES) else { return String::new() };
    if let Err(e) = std::str::from_utf8(&bytes) {
        bytes.truncate(e.valid_up_to());
    }
    String::from_utf8(bytes).unwrap_or_default()
}

/// A partial list can identify pins, but cannot authorise deletion. If any
/// picture could not be checked, hold the index until the next start.
fn read_list(p: &std::path::Path) -> Vec<Entry> {
    use crate::config::Found;
    let broken = match crate::config::read_until(p, LIST_BYTES) {
        Found::Text(s) => match parse_list(&s) {
            Some(l) => return l,
            None => {
                crate::config::set_aside(p);
                s
            }
        },
        Found::NotText => {
            let start = readable_prefix(p);
            crate::config::set_aside(p);
            start
        }
        Found::Unreadable => {
            crate::config::hold(p);
            return Vec::new()
        }
        Found::Missing => {
            // A restart between setting aside the list and writing its replacement.
            let bad = p.with_extension("json.bad");
            readable_prefix(&bad)
        }
    };
    let mut list = Vec::new();
    if !rebuild(&p.with_file_name("history"), &broken, &mut list) {
        // All sweeps follow a successful write. A partial scan must never authorise one.
        crate::config::hold(p);
    }
    // A backup can outlive the user's decision to unpin and clear an entry.
    if list.iter().any(|e| e.pinned) {
        let removed = read_unpinned(&p.with_file_name("history-unpinned.json"));
        list.retain_mut(|e| {
            if !e.pinned || removed.is_empty() { return true; }
            let (pic, id) = e.id();
            if removed.iter().any(|(image, name, at)| *image == pic && *name == id && *at >= e.pin_at) {
                e.pinned = false;
                e.recovered = true;
                return pic;
            }
            true
        });
    }
    list
}

// A truncated array may still have whole entries at its start, including the pins.
fn rebuild(dir: &std::path::Path, broken: &str, list: &mut Vec<Entry>) -> bool {
    let mut rest = broken.trim_start().strip_prefix('[').unwrap_or("");
    let mut pins = std::collections::HashMap::new();
    for _ in 0..2 * RECOVERY_LIMIT {
        let mut one = serde_json::Deserializer::from_str(rest).into_iter::<Entry>();
        let Some(Ok(mut e)) = one.next() else { break };
        if e.pin_at > LAST_PIN_TIME { e.pin_at = 0; }
        if e.pinned && pins.len() + list.len() < MAX_PINNED {
            if own_name(&e.image) {
                pins.insert(e.image, e.pin_at.min(now()));
            } else if !e.is_image() && !e.recovered && e.text.len() <= MAX_BYTES && !e.text.trim().is_empty() && !e.text.contains('\0') {
                // A text pin has no separate file from which it could be recovered.
                list.push(e);
            }
        }
        let Some(next) = rest[one.byte_offset()..].trim_start().strip_prefix(',') else { break };
        rest = next;
    }
    match dir.symlink_metadata() {
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
        Ok(m) if !m.is_dir() || m.is_symlink() => return false,
        _ => {}
    }
    let Ok(files) = std::fs::read_dir(dir) else { return false };
    let mut complete = true;
    for item in files {
        let Ok(file) = item else { complete = false; continue };
        let name = file.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".png")).filter(|n| own_name(n)) else { continue };
        if list.len() >= RECOVERY_LIMIT { return false; }
        if !file.file_type().is_ok_and(|t| t.is_file()) { complete = false; continue; }
        let size = crate::config::read_limited(&file.path(), MAX_IMAGE_BYTES as u64).ok()
            .and_then(|b| crate::output::png_size(&b).filter(|_| id_of(&b) == id));
        let Some(size) = size else { complete = false; continue };
        let at = file.metadata().and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let pin = pins.get(id);
        list.push(Entry { image: id.to_owned(), size, at, pinned: pin.is_some(),
            pin_at: pin.copied().unwrap_or_default(), recovered: pin.is_none(), ..Default::default() });
    }
    complete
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

/// The history can be cleared before the delayed list writer first runs.
fn write_note(path: &std::path::Path, data: &[u8]) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::config::write_safely(path, data)
}

#[test]
fn clear_can_record_its_time_before_the_first_list_write() {
    let dir = crate::config::dir().join("first history change");
    let file = dir.join("history-cleared");
    assert!(!dir.exists());
    assert!(write_note(&file, b"72"), "first Clear had no folder for its mark");
    assert_eq!(std::fs::read(&file).unwrap(), b"72");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

fn cleared() -> &'static std::sync::atomic::AtomicU64 {
    CLEARED.get_or_init(|| {
        let at = std::fs::read_to_string(cleared_file()).ok().and_then(|s| s.trim().parse::<u64>().ok()).filter(|t| *t <= LAST_PIN_TIME).unwrap_or(0);
        std::sync::atomic::AtomicU64::new(at)
    })
}

/// See `CLEARED`.
pub fn cleared_at() -> u64 {
    cleared().load(std::sync::atomic::Ordering::SeqCst)
}

/// Where a picture entry's PNG is.
pub fn image_path(e: &Entry) -> Option<std::path::PathBuf> {
    let dir = folder();
    (own_name(&e.image) && picture_folder(&dir)).then(|| dir.join(format!("{}.png", e.image)))
}

// A restored folder can be a link. Do not follow it to a different set of pictures.
fn picture_folder(dir: &std::path::Path) -> bool {
    dir.symlink_metadata().is_ok_and(|m| m.is_dir() && !m.is_symlink())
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
    // A restored history folder may hold a different file at this name.
    // Copy and sharing must receive only the bytes this entry identifies.
    let png = crate::config::read_limited(&image_path(e)?, MAX_IMAGE_BYTES as u64).ok()?;
    crate::output::png_size(&png)?;
    (id_of(&png) == e.image).then_some(png)
}

fn read_thumb(path: &std::path::Path) -> Option<Vec<u8>> {
    if !picture_folder(path.parent()?) { return None; }
    // The uncompressed thumbnail plus room for PNG headers and filters.
    const THUMB_BYTES: u64 = THUMB_W as u64 * THUMB_H as u64 * 4 + 16 * 1024;
    let bytes = crate::config::read_limited(path, THUMB_BYTES).ok()?;
    let (w, h) = crate::output::png_size(&bytes)?;
    (w <= THUMB_W && h <= THUMB_H).then_some(bytes)
}

/// A picture entry's thumbnail, as BGRA pixels: (width, height, pixels).
pub fn thumb(e: &Entry) -> Option<(u32, u32, Vec<u8>)> {
    if !own_name(&e.image) {
        return None;
    }
    let held = mem().as_ref().and_then(|m| m.get(&e.image)).map(|(_, t)| t.clone());
    let png = match held {
        Some(t) => t,
        None => read_thumb(&thumb_path(e)).or_else(|| {
            // The full picture may have reached disk before its thumbnail.
            thumbnail(&crate::output::decode_png_flat(&image_png(e)?)?)
        })?,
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
/// picture entry's kind of name; whatever else someone put in the folder stays. (`l` is the
/// list, held, as it was just written.) How many pictures would not go.
fn tidy(l: &[Entry]) -> Option<usize> {
    forget(l);
    Some(tidy_files(l, &Default::default(), own_files_in(&folder())?))
}

/// After the list was written by the writer (`named`: the pictures the written list names):
/// the folder is read while the list is free, and what is to go is chosen with it held. A
/// picture copied meanwhile has its files written before its entry is in the list, both while
/// the list is held, so it is never taken for one that left.
fn tidy_written(named: &std::collections::HashSet<String>) -> Option<usize> {
    let files = own_files_in(&folder())?;
    if files.is_empty() {
        return Some(0);
    }
    let l = list();
    Some(tidy_files(&l, named, files))
}

/// An incomplete scan cannot confirm that all pictures were removed.
pub(crate) fn own_files_in(path: &std::path::Path) -> Option<Vec<(String, std::path::PathBuf)>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Ok(m) if m.is_dir() => {}
        _ => return None,
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(path).ok()? {
        let f = entry.ok()?;
        let name = f.file_name();
        let Some(stem) = name.to_str().and_then(own_file) else { continue };
        if f.file_type().ok()?.is_file() {
            files.push((stem.to_owned(), f.path()));
        }
    }
    Some(files)
}

/// Deletes those of `files` that neither the list in memory (`l`) nor the one on the disk
/// (`named`) needs. How many pictures would not go: another program has their files open.
fn tidy_files(l: &[Entry], named: &std::collections::HashSet<String>, files: Vec<(String, std::path::PathBuf)>) -> usize {
    // (a picture that is not to be on the disk loses its files only once it is held in
    // memory: one that could not be taken there, a thumbnail that would not read, stays)
    let held = held_names();
    let keep: std::collections::HashSet<&str> = l.iter().filter(|e| e.is_image() && (on_disk(e) || !held.contains(&e.image))).map(|e| e.image.as_str()).chain(named.iter().map(|n| n.as_str())).collect();
    let stay = files.into_iter().filter(|(stem, path)| !keep.contains(stem.as_str()) && std::fs::remove_file(path).is_err() && path.try_exists().unwrap_or(true));
    stay.map(|(stem, _)| stem).collect::<std::collections::HashSet<_>>().len()
}

/// The names of the pictures held in memory.
fn held_names() -> std::collections::HashSet<String> {
    mem().as_ref().map(|m| m.keys().cloned().collect()).unwrap_or_default()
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

pub fn is_empty() -> bool {
    list().is_empty()
}

/// What the history holds, for another computer to see what it lacks.
pub fn summary() -> Vec<Held> {
    list()
        .iter()
        .filter(|e| !e.recovered)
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

const UNPIN_COUNT: usize = 100;
const UNPIN_BYTES: u64 = 64 * 1024;

fn read_unpinned(path: &std::path::Path) -> Vec<(bool, String, u64)> {
    let mut entries: Vec<(bool, String, u64)> = crate::config::read_limited(path, UNPIN_BYTES)
        .ok().and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default();
    entries.retain(|(_, id, at)| own_name(id) && *at <= LAST_PIN_TIME);
    entries.truncate(UNPIN_COUNT);
    entries
}

fn unpinned_list() -> std::sync::MutexGuard<'static, Vec<(bool, String, u64)>> {
    UNPINNED
        .get_or_init(|| Mutex::new(read_unpinned(&unpinned_file())))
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
    u.truncate(UNPIN_COUNT);
    if let Ok(json) = serde_json::to_string(&*u) {
        write_note(&unpinned_file(), json.as_bytes());
    }
}

/// When this was unpinned here, if it was (0: never).
fn unpinned_at(pic: bool, id: &str) -> u64 {
    unpinned_list().iter().find(|(p, i, _)| *p == pic && i == id).map(|(_, _, at)| *at).unwrap_or(0)
}

/// Whether this is the entry with that name (see `Entry::id`). A picture's name is at hand;
/// only a text's is worked out, and only a text's is asked for.
fn is(e: &Entry, pic: bool, id: &str) -> bool {
    if pic {
        e.image == id
    } else {
        !e.is_image() && text_id(&e.text) == id
    }
}

/// Why an entry was not pinned (see `pin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// There is no such entry (any more).
    Gone,
    /// `MAX_PINNED` entries are pinned already.
    Full,
    /// The picture could not be written to the disk, where a pinned picture has to be.
    NotWritten,
}

impl Refused {
    /// What to tell the user (the history windows' pin buttons).
    pub fn message(self) -> String {
        match self {
            Refused::Gone => "That entry is no longer in the history.".into(),
            Refused::Full => format!("No more than {MAX_PINNED} entries can be pinned. Unpin one first."),
            Refused::NotWritten => "Not pinned: the picture could not be saved to disk.".into(),
        }
    }
}

/// As `pin`, without the reason it was refused (for the tests; the windows show the reason).
#[cfg(test)]
pub fn set_pin(pic: bool, id: &str, on: bool) -> Option<Entry> {
    pin(pic, id, on).ok()
}

/// Pins or unpins the entry with this name, by hand on this computer. Returns the entry as it
/// is now (to tell the other computers), or why it was not pinned.
pub fn pin(pic: bool, id: &str, on: bool) -> Result<Entry, Refused> {
    let mut l = list();
    if on && full(&l) {
        return Err(Refused::Full);
    }
    let i = l.iter().position(|e| is(e, pic, id)).ok_or(Refused::Gone)?;
    // A pinned picture is kept on the disk, also when the history is not: it is written there
    // before the pin counts. Pinned with its picture only in memory, the entry would be in
    // the list on the disk and its picture gone after a restart. Not written, it stays as it
    // was: unpinned, in memory.
    if on && !l[i].pinned && !put_on_disk(&l[i]) {
        return Err(Refused::NotWritten);
    }
    l[i].recovered = false;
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
    Ok(e)
}

/// Whether `MAX_PINNED` entries are pinned already: no more are pinned, by hand or from
/// another computer.
fn full(l: &[Entry]) -> bool {
    l.iter().filter(|e| e.pinned).count() >= MAX_PINNED
}

/// Another computer says this entry was pinned or unpinned at `at`: the later choice counts.
/// (An entry this history does not hold: an unpinning is remembered all the same, so that it
/// is not taken as pinned from a third computer that has not heard yet.)
pub fn apply_pin(pic: bool, id: &str, on: bool, at: u64) {
    // A peer can still have an earlier list of pins when history is switched off.
    if !self::on() || !own_name(id) || at > LAST_PIN_TIME {
        return;
    }
    // (`at` is taken as it was said, also when the other computer's clock runs ahead of this
    // one: cut down to this clock, a choice made here straight after it was given the same
    // moment as the one it followed, and lost to it on the other computer)
    let mut l = list();
    // A fresh copy can have the same name as an entry cleared since the
    // last unpin. Its new list position must not erase that decision.
    let undone = unpinned_at(pic, id);
    if at < undone || (on && at == undone) {
        return;
    }
    match l.iter().position(|e| is(e, pic, id)) {
        Some(i) if l[i].recovered => return,
        // (the later choice; made in the same second, the unpin counts, on every computer)
        Some(i) if l[i].pinned != on && (l[i].pin_at < at || (l[i].pin_at == at && !on)) => {
            // (pinned here too only with its picture on the disk, as by hand; if it cannot be
            // written it stays as it is, and the pin is heard again at the next connection.
            // Nor past the limit: as by hand, the user's own pins are not pushed out)
            if on && (full(&l) || !put_on_disk(&l[i])) {
                return;
            }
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
            if !on {
                note_unpinned(pic, id, at);
            }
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
    list().iter().filter(|e| e.pinned && !e.recovered).filter(|e| { let (pic, id) = e.id(); !has.contains(&(pic, id.as_str())) }).cloned().collect()
}

/// A pinned text from another computer (pinned there at `pin_at`): into this history, pinned,
/// whatever its age and whenever this history was cleared. Not when it was unpinned here later.
pub fn merge_pinned_text(text: &str, at: u64, pin_at: u64, from: &str) -> bool {
    if pin_at > LAST_PIN_TIME { return false; }
    if !on() || text.trim().is_empty() || text.len() > MAX_BYTES {
        return false;
    }
    let id = text_id(text);
    if unpinned_at(false, &id) >= pin_at {
        return false;
    }
    let mut l = list();
    match l.iter().position(|e| !e.is_image() && same(&e.text, text)) {
        Some(i) if l[i].pin_at >= pin_at => return false,
        // (no more than can be pinned: refused as by hand, and heard again at the next
        // connection, once one was unpinned here)
        Some(i) if !l[i].pinned && full(&l) => return false,
        None if full(&l) => return false,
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

/// A pinned picture from another computer (its PNG): as `merge_pinned_text`. `unpack` gives
/// the picture itself, and is asked only when this history does not hold it already (its name
/// is its checksum): unpacking takes a while and the memory of the whole picture, and a
/// catch-up brings many a picture that is here already.
pub fn merge_pinned_image(png: &[u8], at: u64, pin_at: u64, from: &str, unpack: impl FnOnce() -> Option<crate::output::Image>) -> bool {
    if pin_at > LAST_PIN_TIME { return false; }
    let epoch = PAUSES.load(std::sync::atomic::Ordering::SeqCst);
    if !on() || png.len() > MAX_IMAGE_BYTES {
        return false;
    }
    let name = id_of(png);
    if unpinned_at(true, &name) >= pin_at {
        return false;
    }
    if let Some(done) = pin_held(&mut list(), &name, pin_at) {
        return done;
    }
    // (not unpacked when it would be refused: no more than can be pinned)
    if full(&list()) {
        return false;
    }
    // (unpacked, and its thumbnail made, while the list is free: the window and the clipboard
    // do not wait for it)
    let Some(img) = unpack().filter(|i| i.w > 0 && i.h > 0) else { return false };
    let Some(small) = thumbnail(&img) else { return false };
    let mut l = list();
    if !on() || epoch != PAUSES.load(std::sync::atomic::Ordering::SeqCst) { return false; }
    // (the same picture may have come from another computer meanwhile)
    if let Some(done) = pin_held(&mut l, &name, pin_at) {
        return done;
    }
    // (no more than can be pinned: see `merge_pinned_text`)
    if full(&l) {
        return false;
    }
    let e = Entry { at: at.min(now()), from: from.chars().take(64).collect(), image: name, size: (img.w, img.h), pinned: true, pin_at, ..Default::default() };
    if !keep_image(&e, png, small) {
        return false;
    }
    l.push(e);
    order(&mut l);
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // (read here, in the background: its words are not sent along)
    wake_reader();
    true
}

/// A pinned picture from another computer that this history holds already (`l`, held): it is
/// pinned here too when that is the later choice. None when it is not held.
fn pin_held(l: &mut Vec<Entry>, name: &str, pin_at: u64) -> Option<bool> {
    let i = l.iter().position(|e| e.image == name)?;
    // (pinned only with its picture on the disk, and not past the limit: see `pin`)
    if l[i].recovered || l[i].pin_at >= pin_at || (!l[i].pinned && (full(l) || !put_on_disk(&l[i]))) {
        return Some(false);
    }
    l[i].pinned = true;
    l[i].pin_at = pin_at;
    order(l);
    commit(l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Some(true)
}

/// The entries of this history that the other computer's (`theirs`, its `summary`) lacks,
/// newest first. When its history is full, nothing older than its oldest entry: it would have
/// no room for it.
///
/// `since` is when the other computer last cleared its history (0: never): nothing copied up
/// to then, which it would not take. `keeps` is how many entries it keeps (its own choice,
/// which it says; 0 from a Skyshot that does not: this computer's is taken).
///
/// Pinned entries are not among them: they go their own way (`pinned_lacking`).
pub fn lacking(theirs: &[Held], since: u64, keeps: usize) -> Vec<Entry> {
    let has: std::collections::HashSet<(bool, &str)> = theirs.iter().map(|(p, id, ..)| (*p, id.as_str())).collect();
    let plain: Vec<u64> = theirs.iter().filter(|h| !h.3).map(|h| h.2).collect();
    // (whether it is full is judged by its limit: one that keeps a thousand, holding a hundred,
    // still has room for what this one has, whatever this one keeps)
    let room = if keeps == 0 { max_items() } else { keeps };
    let floor = if plain.len() >= room { plain.iter().copied().min().unwrap_or(0) } else { 0 };
    let floor = floor.max(since);
    list()
        .iter()
        .filter(|e| !e.pinned && !e.recovered)
        .filter(|e| e.at > floor || floor == 0)
        .filter(|e| { let (pic, id) = e.id(); !has.contains(&(pic, id.as_str())) })
        .cloned()
        .collect()
}

/// Whether an entry copied at `at` has a place among the unpinned ones (the list is not full
/// of newer ones).
fn has_place(l: &[Entry], at: u64) -> bool {
    l.iter().filter(|e| !e.pinned && !e.recovered && e.at >= at).count() < max_items()
}

/// Text from another computer's history (copied there at `at`, by `from`): it goes in at its
/// own time, not on top, and the clipboard is not touched. False when it was there already
/// or is older than everything kept.
pub fn merge_text(text: &str, at: u64, from: &str) -> bool {
    // (copied before this computer's history was last cleared: it stays cleared)
    if !on() || text.trim().is_empty() || text.len() > MAX_BYTES || at <= cleared_at() {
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

/// A picture from another computer's history (its PNG): as `merge_text`. `unpack` gives the
/// picture itself, and is asked only when it would be taken: not when this history holds it
/// already (its name is its checksum), was cleared since it was copied, or is full of newer
/// entries. Unpacking takes a while and the memory of the whole picture.
pub fn merge_image(png: &[u8], at: u64, from: &str, unpack: impl FnOnce() -> Option<crate::output::Image>) -> bool {
    let epoch = PAUSES.load(std::sync::atomic::Ordering::SeqCst);
    if !on() || png.len() > MAX_IMAGE_BYTES {
        return false;
    }
    let name = id_of(png);
    if !takes_image(&list(), &name, at) {
        return false;
    }
    // (unpacked, and its thumbnail made, while the list is free: the window and the clipboard
    // do not wait for it)
    let Some(img) = unpack().filter(|i| i.w > 0 && i.h > 0) else { return false };
    let Some(small) = thumbnail(&img) else { return false };
    let mut l = list();
    if !on() || epoch != PAUSES.load(std::sync::atomic::Ordering::SeqCst) { return false; }
    // (looked at again now that the list is held: "Clear all" may have come in between, or
    // the same picture from another computer)
    if !takes_image(&l, &name, at) {
        return false;
    }
    let e = Entry { at: at.min(now()), from: from.chars().take(64).collect(), image: name, size: (img.w, img.h), ..Default::default() };
    if !keep_image(&e, png, small) {
        return false;
    }
    l.push(e);
    order(&mut l);
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // (read here, in the background: its words are not sent along)
    wake_reader();
    true
}

/// Whether a picture from another computer's history (its name), copied there at `at`, has a
/// place in this one (`l`): not held already, not copied before this history was last
/// cleared (it stays cleared), and not older than everything kept.
fn takes_image(l: &[Entry], name: &str, at: u64) -> bool {
    at > cleared_at() && !l.iter().any(|e| e.image == name) && has_place(l, at.min(now()))
}

/// Keeps a picture entry's PNG and its thumbnail: in the history's folder, or in memory when
/// the entry is not to be on the disk.
fn store_image(e: &Entry, img: &crate::output::Image, png: &[u8]) -> bool {
    match thumbnail(img) {
        Some(small) => keep_image(e, png, small),
        None => false,
    }
}

/// A picture's thumbnail, as a PNG.
fn thumbnail(img: &crate::output::Image) -> Option<Vec<u8>> {
    crate::output::encode_png(&crate::output::shrink(img, THUMB_W, THUMB_H))
}

/// As `store_image`, with the thumbnail made already.
fn keep_image(e: &Entry, png: &[u8], small: Vec<u8>) -> bool {
    if !on_disk(e) {
        if let Some(m) = mem().as_mut() {
            m.insert(e.image.clone(), (png.to_vec(), small));
        }
        return true;
    }
    write_image(e, png, &small)
}

/// Writes a picture entry's PNG and its thumbnail into the history's folder, each whole or
/// not at all (a full disk halfway left a pinned picture cut short, in place of a whole one
/// written before).
fn write_image(e: &Entry, png: &[u8], small: &[u8]) -> bool {
    if std::fs::create_dir_all(folder()).is_err() { return false; }
    let Some(path) = image_path(e) else { return false };
    let ok = crate::config::write_safely(&path, png) && crate::config::write_safely(&thumb_path(e), small);
    if !ok {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in [path, thumb_path(e)] {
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
            let png = image_png(e);
            let small = read_thumb(&thumb_path(e));
            // Let go of the files only after both copies have been checked.
            if let (Some(png), Some(small)) = (png, small) {
                #[cfg(test)]
                tests::TAKEN_IN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if let Some(m) = mem().as_mut() {
                    m.insert(e.image.clone(), (png, small));
                }
            }
        }
    }
}

/// Writes a picture entry's files from memory into the history's folder, where a pinned
/// entry's picture has to be, and lets go of the memory. True when they are there: written
/// now, or a file still on disk. Text needs no separate file.
fn put_on_disk(e: &Entry) -> bool {
    if !e.is_image() {
        return true;
    }
    let pair = mem().as_ref().and_then(|m| m.get(&e.image).cloned());
    let Some((png, small)) = pair else {
        // The list can outlive the original file.
        return image_png(e).is_some();
    };
    if !write_image(e, &png, &small) {
        return false;
    }
    if let Some(m) = mem().as_mut() {
        m.remove(&e.image);
    }
    true
}

/// Lets go of the pictures held in memory whose entries have left the list.
fn forget(l: &[Entry]) {
    if let Some(m) = mem().as_mut() {
        let names: std::collections::HashSet<&str> = l.iter().filter(|e| e.is_image()).map(|e| e.image.as_str()).collect();
        m.retain(|name, _| names.contains(name.as_str()));
    }
}

/// How much the pictures held in memory may take together. Past it the oldest of them leave
/// the list (see `order`): a hundred large screenshots would otherwise take gigabytes.
const MEM_BUDGET: usize = 256 * 1024 * 1024;

#[cfg(not(test))]
fn mem_budget() -> usize {
    MEM_BUDGET
}

/// (the tests set a smaller one: pictures of 256 MB are not made for them)
#[cfg(test)]
fn mem_budget() -> usize {
    tests::BUDGET.load(std::sync::atomic::Ordering::SeqCst)
}

/// Makes a change to the list last: the pictures go where they belong now, and the list is
/// written a moment later (`later`); only once it is written does anything that left it lose
/// its files. A list that cannot be written deletes nothing: the old one still names its
/// pictures.
fn commit(l: &[Entry]) {
    settle(l);
    // (what left the list is of no use in memory, written or not)
    forget(l);
    later();
}

// ---- writing the list ----

/// Counts the changes of the list that are to be written (raised while the list is held).
static EDITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The change last written to the disk. Held while the list is written: the writes go one at
/// a time and in order, so an older list never lands after a newer one.
static WRITTEN: Mutex<u64> = Mutex::new(0);
/// How long a change waits before the list is written: whatever changes meanwhile goes in the
/// same write. With a thousand entries of up to a megabyte each, a write on every copy held
/// up the window, and a first sync, bringing hundreds of entries one by one, wrote the whole
/// list hundreds of times.
const WRITE_AFTER: std::time::Duration = std::time::Duration::from_millis(300);
/// Wakes the thread that writes the list.
static WRITER: OnceLock<std::sync::mpsc::Sender<()>> = OnceLock::new();

/// The list changed (it is held): it is written soon, on a thread of its own, with whatever
/// else changes in the meantime.
fn later() {
    EDITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let tx = WRITER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                std::thread::sleep(WRITE_AFTER);
                while rx.try_recv().is_ok() {}
                flush();
            }
        });
        // (and once more as Skyshot ends, however it ends: Quit, the last window of a single
        // capture, the system asking. What changed in its last moments is not lost.)
        // SAFETY: `atexit` takes a function with no arguments that returns nothing, which
        // this is; it is called once, on the thread that ends the program.
        unsafe {
            atexit(write_at_exit);
        }
        tx
    });
    let _ = tx.send(());
}

extern "C" {
    fn atexit(f: extern "C" fn()) -> std::os::raw::c_int;
}

extern "C" fn write_at_exit() {
    stop_reading();
    flush();
}

/// Writes the list now if it changed since it was last written (the writer does it a moment
/// after each change, and Skyshot as it ends). False when it could not be written: then the
/// disk is as it was, and the next change tries again.
pub fn flush() -> bool {
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if EDITS.load(std::sync::atomic::Ordering::SeqCst) == *written {
        return true;
    }
    // (made while the list is held, written after: the window and the clipboard wait for the
    // making only)
    let (edit, json, named, dropped) = {
        let l = list();
        let edit = EDITS.load(std::sync::atomic::Ordering::SeqCst);
        let Some((json, named, dropped)) = to_json(&l) else {
            too_large(false);
            return false;
        };
        (edit, json, named, dropped)
    };
    if !write_list(&json) {
        return false;
    }
    *written = edit;
    if dropped != 0 {
        let mut l = list();
        if EDITS.load(std::sync::atomic::Ordering::SeqCst) == edit {
            let held = held_names();
            let mut left = dropped;
            for i in (0..l.len()).rev() {
                if left == 0 { break; }
                if !l[i].pinned && !l[i].recovered && !held.contains(&l[i].image) {
                    l.remove(i);
                    left -= 1;
                }
            }
            CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        too_large(true);
    }
    tidy_written(&named);
    true
}

/// Captured before publishing the copy, carried through encoding and the outbound queue.
#[derive(Clone, Copy, PartialEq)]
pub struct PictureCopy {
    epoch: u64,
    pub(crate) group: u64,
    sharing: u64,
    saving: bool,
}

impl PictureCopy {
    pub fn now() -> Self {
        let epoch = PAUSES.load(std::sync::atomic::Ordering::SeqCst);
        let (group, sharing) = crate::sync::picture_session();
        Self { epoch, group, sharing, saving: on() }
    }

    fn current(self, now: Self) -> bool {
        self == now
    }

    pub(crate) fn valid(self) -> bool {
        self.current(Self::now())
    }

    pub fn finish(self, img: &crate::output::Image, png: Vec<u8>, share: bool) {
        add_picture(img, &png, None, self);
        if share && self.valid() {
            crate::sync::send_picture_in(png, self);
        }
    }
}

#[test]
fn a_delayed_picture_cannot_cross_clear_pause_or_a_new_group() {
    let copied = PictureCopy { epoch: 2, group: 3, sharing: 9, saving: true };
    assert!(copied.current(copied));
    assert!(!copied.current(PictureCopy { epoch: 3, ..copied }));
    assert!(!copied.current(PictureCopy { group: 4, ..copied }));
    assert!(!copied.current(PictureCopy { sharing: 10, ..copied }));
    assert!(!copied.current(PictureCopy { saving: false, ..copied }));
}

pub fn add_image(img: &crate::output::Image, png: &[u8], from: Option<&str>) {
    add_picture(img, png, from, PictureCopy::now());
}

pub(crate) fn add_picture(img: &crate::output::Image, png: &[u8], from: Option<&str>, copy: PictureCopy) {
    if !copy.saving || !copy.valid() || png.len() > MAX_IMAGE_BYTES || img.w == 0 || img.h == 0 {
        return;
    }
    let name = id_of(png);
    let mut l = list();
    // Clear and changes to history take this lock too. Recheck after waiting for it.
    if !copy.valid() { return; }
    if let Some(i) = l.iter().position(|e| e.image == name) {
        // A new copy can restore a missing file without losing its pin or
        // adding another entry for the same picture.
        if on_disk(&l[i]) && file_sizes(&l[i]) == 0 && !store_image(&l[i], img, png) {
            return;
        }
        let mut e = l.remove(i);
        e.at = now();
        // (it says where it came from last: this computer, or the one that sent it now)
        e.from = from.unwrap_or_default().to_string();
        put_newest(&mut l, e);
    } else {
        let e = Entry { at: now(), from: from.unwrap_or_default().to_string(), image: name, size: (img.w, img.h), ..Default::default() };
        if !store_image(&e, img, png) {
            return;
        }
        put_newest(&mut l, e);
    }
    commit(&l);
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // (its words are read in the background, for the search of the history's window)
    wake_reader();
}

// The clock can move back. Tie a new copy with the newest ordinary copy:
// the stable sort then keeps it first, even at the history limit.
fn put_newest(l: &mut Vec<Entry>, mut e: Entry) {
    if let Some(latest) = l.iter().find(|p| !p.pinned && !p.recovered) {
        e.at = e.at.max(latest.at);
    }
    l.insert(0, e);
    order(l);
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn too_large(trimmed: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !cfg!(test) && !WARNED.swap(true, Ordering::Relaxed) {
        crate::history_full(trimmed);
    }
}

pub fn size_note(trimmed: bool) {
    crate::notify("History is full", if trimmed {
        "The oldest unpinned items were removed to keep saving new copies."
    } else {
        "History is too large to save. Remove some large items and try again."
    });
}

fn save(l: &[Entry]) -> bool {
    match to_json(l) {
        Some((json, _, 0)) => write_list(&json),
        _ => { too_large(false); false }
    }
}

/// The list as it is written, and the pictures it names.
fn to_json(l: &[Entry]) -> Option<(String, std::collections::HashSet<String>, usize)> {
    // (not kept from one run to the next: only the pinned entries are ever written. Nor a
    // picture held only in memory, whose file could not be written: named in the list, it
    // would be an entry without its picture after a restart.)
    let held = held_names();
    let out: Vec<&Entry> = l.iter().filter(|e| on_disk(e)).filter(|e| !e.is_image() || !held.contains(&e.image)).collect();
    let (json, n) = fitting(&out, LIST_BYTES as usize)?;
    let named = write_order(&out).take(n).filter(|e| e.is_image()).map(|e| e.image.clone()).collect();
    Some((json, named, out.len() - n))
}

// An unclassified picture may have been pinned before the file was torn.
// Write it before the expendable entries, without changing the order on screen.
fn write_order<'a>(out: &'a [&'a Entry]) -> impl Iterator<Item = &'a Entry> {
    out.iter().copied().filter(|e| e.pinned || e.recovered)
        .chain(out.iter().copied().filter(|e| !e.pinned && !e.recovered))
}

// The list is ordered, pins first. End the array at the last complete item,
// allowing for escaped text and the closing bracket without a second encoding.
fn fitting(entries: &[&Entry], limit: usize) -> Option<(String, usize)> {
    struct Output { data: Vec<u8>, limit: usize }
    impl std::io::Write for Output {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if buf.len() > self.limit - self.data.len() {
                return Err(std::io::ErrorKind::FileTooLarge.into());
            }
            self.data.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    if limit < 2 { return None; }
    let mut out = Output { data: vec![b'['], limit: limit - 1 };
    let mut n = 0;
    for e in write_order(entries) {
        let before = out.data.len();
        if (n > 0 && std::io::Write::write_all(&mut out, b",").is_err()) || serde_json::to_writer(&mut out, e).is_err() {
            if e.pinned || e.recovered { return None; }
            out.data.truncate(before);
            break;
        }
        n += 1;
    }
    out.data.push(b']');
    Some((String::from_utf8(out.data).ok()?, n))
}

fn write_list(json: &str) -> bool {
    write_list_to(&file(), json)
}

fn write_list_to(p: &std::path::Path, json: &str) -> bool {
    // (a list that could not be read at the start is not written over in this run: false, as
    // for any write that failed, so that nothing it names loses its picture either)
    if json.len() as u64 > LIST_BYTES || crate::config::held(p) {
        return false;
    }
    // (written beside and put in place: a write that fails halfway leaves the list as it was)
    let ok = write_note(p, json.as_bytes());
    #[cfg(test)]
    if ok {
        tests::WRITES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    // (only this user may read it: what was copied can be private; and only when it was
    // written, or whatever stands in its place would be changed)
    #[cfg(unix)]
    if ok {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
    }
    ok
}

/// The same text, whatever its line ends. (Compared as it goes, with nothing copied: a text
/// that comes is compared with every entry, and there may be a thousand of up to a megabyte.)
fn same(a: &str, b: &str) -> bool {
    a == b || lf_bytes(a).eq(lf_bytes(b))
}

/// A text's bytes with LF line ends (as `replace("\r\n", "\n")`).
fn lf_bytes(s: &str) -> impl Iterator<Item = u8> + '_ {
    let b = s.as_bytes();
    b.iter().enumerate().filter(move |&(i, &c)| !(c == b'\r' && b.get(i + 1) == Some(&b'\n'))).map(|(_, &c)| c)
}

/// Text was copied on this computer (`from` None) or came from another one (its name). It goes
/// to the top; the same text further down is taken out, so that it is there once.
pub fn add(text: &str, from: Option<&str>) {
    if !on() || text.trim().is_empty() || text.len() > MAX_BYTES {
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
                later();
                CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            return;
        }
        l.remove(i);
    }
    // (in front: copied in the same second as the one before it, it is still the newer)
    put_newest(&mut l, Entry { text: text.to_string(), at: now(), from: from.unwrap_or_default().to_string(), ..Default::default() });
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

/// Why "Clear all" did not do all it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Uncleared {
    /// The emptied list could not be written: nothing was cleared.
    NotWritten,
    Unreadable,
    /// The list is empty, but the files of so many pictures would not go.
    Left(usize),
}

impl Uncleared {
    /// What the user is told.
    pub fn message(self) -> String {
        match self {
            Uncleared::NotWritten => "The history could not be cleared. Try again.".into(),
            Uncleared::Unreadable => "The list is cleared. Some pictures may still be on disk because the history folder could not be read.".into(),
            Uncleared::Left(n) => format!("The list is cleared, but {} still on the disk: another program has {} open. Skyshot tries again over the next minutes and whenever you copy something.", if n == 1 { "one of its pictures is".into() } else { format!("{n} of its pictures are") }, if n == 1 { "it" } else { "them" }),
        }
    }
}

/// How long after a clear the pictures that would not go are tried again, in seconds, each after
/// the one before.
const CLEAR_AGAIN: [u64; 5] = [1, 5, 30, 120, 600];

/// "Clear all": the list is emptied of everything but the pinned entries, which stay until
/// they are unpinned.
pub fn clear() -> Result<(), Uncleared> {
    // (written at once, in turn with the writer: see `flush`)
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    let mut l = list();
    let kept: Vec<Entry> = l.iter().filter(|e| e.pinned).cloned().collect();
    // The moment is remembered first, on the disk: what was in the list, and anything as old,
    // is not brought back from the other computers when they connect. If it cannot be
    // written, nothing is cleared (a list emptied without it came back at the next start).
    let before = cleared_at();
    let at = now().max(before);
    if !write_note(&cleared_file(), at.to_string().as_bytes()) {
        return Err(Uncleared::NotWritten);
    }
    if !save(&kept) {
        // (the list stays as it was, so the moment goes back to what it was too: the two
        // are changed together or not at all)
        write_note(&cleared_file(), before.to_string().as_bytes());
        return Err(Uncleared::NotWritten);
    }
    cleared().store(at, std::sync::atomic::Ordering::SeqCst);
    PAUSES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    *l = kept;
    // (what is on the disk is the list now, every change before it included)
    *written = EDITS.load(std::sync::atomic::Ordering::SeqCst);
    // (its own pictures go; the folder itself only when nothing else is in it)
    // (one that is just being read, by a virus scanner say, goes a moment later)
    let mut left = tidy(&l);
    for _ in 0..2 {
        if left != Some(0) {
            std::thread::sleep(std::time::Duration::from_millis(50));
            left = tidy(&l);
        }
    }
    let _ = std::fs::remove_dir(folder());
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if left == Some(0) {
        return Ok(());
    }
    std::thread::spawn(|| {
        for secs in CLEAR_AGAIN {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            // (what the list names is written first: only then does anything lose its files)
            if flush() && tidy_written(&Default::default()) == Some(0) {
                break;
            }
        }
    });
    Err(left.map_or(Uncleared::Unreadable, Uncleared::Left))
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
    set_on(c.history_on);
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
    drop(l);
    // (on again: the pictures not yet read are read now)
    if c.history_on {
        wake_reader();
        crate::sync::history_is_on();
    }
}

/// Called once when Skyshot starts: the history is read now, so that a history that is not
/// kept forgets the earlier run at the start of this one, and not at the first copy (what
/// another computer copied in between would be taken for the earlier run's).
pub fn start() {
    drop(list());
    // (and the pictures are read from now on, where this system's window searches them: those
    // an earlier version left unread first, a few seconds after the start, then each new one)
    #[cfg(all(any(windows, target_os = "macos"), not(test)))]
    if crate::ui::history::SEARCH {
        read_pictures(Box::new(crate::ocr::read_quietly), READ_FIRST, READ_PAUSE);
    }
}

// ---- the words on the pictures ----

/// No more of a picture's words are kept than this many bytes (a screen full of small print is
/// a few thousand): the list is written whole at every change.
pub const MAX_WORDS: usize = 16 * 1024;
/// A picture of more pixels is not read (a very long scrolling capture; a 5K screen is 15
/// million): unpacked it takes four bytes a pixel, a few times over while it is read. It is
/// found by no word, as a picture without any.
pub const MAX_READ_PIXELS: u64 = 20_000_000;
/// How long after the start the first picture is read, and how long the reader rests between
/// two pictures: the pass over a history that was never read is not to be felt.
#[cfg(all(any(windows, target_os = "macos"), not(test)))]
const READ_FIRST: std::time::Duration = std::time::Duration::from_secs(4);
#[cfg(all(any(windows, target_os = "macos"), not(test)))]
const READ_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);

/// What reads the words on a picture (its PNG): the system's text recognition, on this
/// computer. None when it could not be read (no recognition for the user's languages, or it
/// failed): the picture is then left for the next run of Skyshot.
pub type Reader = Box<dyn Fn(&[u8]) -> Option<String> + Send>;

/// The pass that reads the pictures, while it runs: what wakes it, and what tells it to stop.
static READING: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::Arc<std::sync::atomic::AtomicBool>)>> = Mutex::new(None);
/// The pictures that could not be read in this run: not asked again until the next.
static TRIED: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

fn tried() -> std::sync::MutexGuard<'static, Option<std::collections::HashSet<String>>> {
    let mut g = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Default::default);
    g
}

/// Starts the pass that reads the words on the pictures, on one thread of its own: the newest
/// picture without words first, one at a time, each once, with a rest of `pause` between two
/// (the first after `first`); then it sleeps until a picture enters the history
/// (`wake_reader`). It ends with `stop_reading`. None when it runs already.
pub fn read_pictures(reader: Reader, first: std::time::Duration, pause: std::time::Duration) -> Option<std::thread::JoinHandle<()>> {
    use std::sync::atomic::Ordering::SeqCst;
    let mut running = READING.lock().unwrap_or_else(|e| e.into_inner());
    if running.is_some() {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    *running = Some((tx, stop.clone()));
    // (a rest that ends at once when the pass is told to stop: asleep until then, not looking
    // every few milliseconds. A picture that comes meanwhile is read after it all the same.)
    fn rest(d: std::time::Duration, stop: &std::sync::atomic::AtomicBool, rx: &std::sync::mpsc::Receiver<()>) {
        let until = std::time::Instant::now() + d;
        while !stop.load(SeqCst) {
            let Some(left) = until.checked_duration_since(std::time::Instant::now()).filter(|l| !l.is_zero()) else { break };
            if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) = rx.recv_timeout(left) {
                break;
            }
        }
    }
    Some(std::thread::spawn(move || {
        rest(first, &stop, &rx);
        while !stop.load(SeqCst) {
            let Some(e) = next_unread() else {
                // (nothing to read: asleep until a picture comes, or the pass is stopped)
                if rx.recv().is_err() {
                    break;
                }
                continue;
            };
            let large = e.size.0 as u64 * e.size.1 as u64 > MAX_READ_PIXELS;
            let words = if large { Some(String::new()) } else { image_png(&e).and_then(|png| reader(&png)) };
            match words {
                Some(w) => set_words(&e.image, &w),
                None => {
                    if let Some(t) = tried().as_mut() {
                        t.insert(e.image.clone());
                    }
                    // (one picture fewer to read all the same: the window that says how many
                    // are still being read looks again, as after a picture that was read. Told
                    // once the lock is let go, so that its look finds the picture counted out.
                    // It is asked again at the next run)
                    CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
            rest(pause, &stop, &rx);
        }
    }))
}

/// Ends the pass that reads the pictures (Skyshot is closing): the picture being read is the
/// last one, and what was not read is read in the next run.
pub fn stop_reading() {
    if let Some((tx, stop)) = READING.lock().unwrap_or_else(|e| e.into_inner()).take() {
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = tx.send(());
    }
}

/// A picture entered the history: the pass, if it runs, reads it.
fn wake_reader() {
    if let Some((tx, _)) = READING.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(());
    }
}

/// The newest picture whose words were not read yet.
fn next_unread() -> Option<Entry> {
    // (off: nothing is read until it is on again)
    if !on() {
        return None;
    }
    let l = list();
    let t = tried();
    l.iter().find(|e| e.is_image() && e.words.is_none() && !t.as_ref().is_some_and(|t| t.contains(&e.image))).cloned()
}

/// How many pictures the pass still has to read (0 when none runs): the history's window says
/// so while it is searched.
pub fn unread() -> usize {
    if READING.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        return 0;
    }
    let l = list();
    let t = tried();
    l.iter().filter(|e| e.is_image() && e.words.is_none() && !t.as_ref().is_some_and(|t| t.contains(&e.image))).count()
}

/// The words read on a picture are kept with its entry (and written with the list, when the
/// entry is): runs of spaces and line ends made one space, and no more than `MAX_WORDS`.
fn set_words(name: &str, words: &str) {
    let mut out = String::with_capacity(words.len().min(MAX_WORDS));
    for w in words.split_whitespace() {
        if out.len() + w.len() + 1 > MAX_WORDS {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    let mut l = list();
    let Some(e) = l.iter_mut().find(|e| e.image == name) else { return };
    e.words = Some(out);
    later();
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
pub mod tests {
    use super::*;

    #[test]
    fn seeded_history_limits_never_drop_a_recovered_picture() {
        let pin = Entry { pinned: true, text: "pin".into(), ..Default::default() };
        let photo = Entry { recovered: true, image: "a".repeat(24), ..Default::default() };
        for v in crate::samples(0x48b3_77d2).take(3000) {
            let text = Entry { text: "Ž\n\t".repeat((v as usize % 140) + 1), ..Default::default() };
            let min = serde_json::to_string(&[&pin, &photo]).unwrap().len();
            let limit = min + (v >> 12) as usize % 800;
            let (json, n) = fitting(&[&pin, &text, &photo], limit).expect("protected entries fit");
            let back: Vec<Entry> = serde_json::from_str(&json).unwrap();
            assert!(json.len() <= limit);
            assert_eq!(n, back.len());
            assert!(back.iter().any(|e| e.pinned && e.text == pin.text));
            assert!(back.iter().any(|e| e.image == photo.image), "case {v}");
            let fits = serde_json::to_string(&[&pin, &text, &photo]).unwrap().len() <= limit;
            assert_eq!(n, if fits { 3 } else { 2 });
        }
    }

    #[test]
    fn a_full_history_keeps_pins_and_the_newest_entries_that_fit() {
        let pin = Entry { pinned: true, text: "anchor".into(), ..Default::default() };
        let latest = Entry { text: "\n".repeat(100), ..Default::default() };
        let first = Entry { text: "older".into(), ..Default::default() };
        let want = serde_json::to_string(&[&pin, &latest]).unwrap();
        let (json, kept) = fitting(&[&pin, &latest, &first], want.len()).expect("writing stopped");
        assert_eq!(json, want);
        assert_eq!(kept, 2);
        assert!(fitting(&[&pin], 2).is_none());
    }

    #[test]
    fn a_restored_list_stops_at_the_entry_limits() {
        let dir = std::env::temp_dir().join(format!("history-limits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        let small = Entry { text: "item".into(), ..Default::default() };
        for entries in [
            vec![small.clone(); MOST_ITEMS + MAX_PINNED + 1],
            vec![Entry { text: "x".repeat(MAX_BYTES + 1), ..Default::default() }],
            vec![Entry { text: "broken".into(), pinned: true, ..Default::default() }; MAX_PINNED + 1],
        ] {
            std::fs::write(&path, serde_json::to_vec(&entries).unwrap()).unwrap();
            let back = read_list(&path);
            assert!(back.len() < entries.len());
            assert!(crate::config::held(&path) || path.with_extension("json.bad").exists());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn seeded_torn_lists_keep_complete_text_pins_only() {
        let dir = std::env::temp_dir().join(format!("missing-history-{}", std::process::id()));
        let pin = Entry { pinned: true, pin_at: 20, text: "pinned ž\n🌕".into(), ..Default::default() };
        let ordinary = Entry { text: "private".into(), ..Default::default() };
        let json = serde_json::to_string(&[&pin, &ordinary, &ordinary]).unwrap();
        let end = 1 + serde_json::to_string(&pin).unwrap().len();
        for v in crate::samples(0xa596_57b2).take(2048) {
            let cut = v as usize % json.len();
            let bytes = &json.as_bytes()[..cut];
            let n = std::str::from_utf8(bytes).map_or_else(|e| e.valid_up_to(), str::len);
            let mut l = Vec::new();
            assert!(rebuild(&dir, &json[..n], &mut l));
            assert_eq!(l.len(), usize::from(n >= end), "cut at {cut}");
            assert!(l.iter().all(|e| e.pinned && e.text == pin.text));
        }
    }

    #[test]
    fn seeded_new_copies_survive_a_clock_correction_even_in_a_full_history() {
        let _one = one();
        let mut list = Vec::new();
        let mut expected = std::collections::VecDeque::new();
        let mut at = 1_760_000_000u64;
        for (i, n) in crate::samples(0x71c5_0731).take(4096).enumerate() {
            at = match n % 5 { 0 => at - 3600, 1 => at + 60, _ => at };
            if n % 97 == 0 {
                list.clear();
                expected.clear();
            }
            let mut e = Entry { at, ..Default::default() };
            if n & 4 == 0 {
                e.text = i.to_string();
            } else {
                e.image = format!("{i:024x}");
            }
            expected.push_front((e.text.clone(), e.image.clone()));
            expected.truncate(max_items());
            put_newest(&mut list, e);
            let seen = list.iter().map(|e| (&e.text, &e.image));
            assert!(seen.eq(expected.iter().map(|(text, image)| (text, image))), "step {i} at {at}");
        }
    }

    #[test]
    fn clearing_twice_after_a_clock_correction_keeps_the_first_boundary() {
        let _one = one();
        fresh();
        let before = now() + 3600;
        cleared().store(before, std::sync::atomic::Ordering::SeqCst);
        let cleared_again = clear();
        let returned = merge_text("copy before clear", before - 10, "peer");
        fresh();
        assert!(cleared_again.is_ok() && !returned);
    }

    #[test]
    fn a_damaged_timestamp_cannot_undo_a_new_pin() {
        let _one = one();
        fresh();
        let text = "pin after a clock reset";
        add(text, None);
        let id = text_id(text);
        apply_pin(false, &id, false, u64::MAX);
        let local = set_pin(false, &id, true).unwrap();
        apply_pin(false, &id, false, u64::MAX);
        let kept = pinned(text);
        set_pin(false, &id, false);
        fresh();
        assert!(kept && local.pin_at < u64::MAX);
        let broken = Entry { pin_at: u64::MAX, ..local };
        let l = parse_list(&serde_json::to_string(&[broken]).unwrap()).unwrap();
        assert!(l[0].pinned && l[0].pin_at == 0);
    }

    #[test]
    fn an_old_backup_does_not_share_text_unpinned_since_then() {
        let dir = crate::config::dir().join("old saved list");
        std::fs::create_dir_all(&dir).unwrap();
        let pin = Entry { pinned: true, text: "old pin".into(), pin_at: 21, ..Default::default() };
        let path = dir.join("history.json");
        std::fs::write(path.with_extension("json.bad"), format!("[{},", serde_json::to_string(&pin).unwrap())).unwrap();
        let changes = dir.join("history-unpinned.json");
        for (at, count) in [(20, 1), (21, 0), (22, 0)] {
            std::fs::write(&changes, serde_json::to_vec(&[(false, text_id(&pin.text), at)]).unwrap()).unwrap();
            assert_eq!(read_list(&path).len(), count);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_torn_history_recovers_pins_and_pictures_before_cleaning() {
        let dir = std::env::temp_dir().join(format!("skyshot-rebuild-{}", std::process::id()));
        let pictures = dir.join("history");
        std::fs::create_dir_all(&pictures).unwrap();
        let file = dir.join("history.json");
        let image = |value| {
            let img = crate::output::Image { w: 2, h: 3, px: [value, 0, 0, 255].repeat(6) };
            let png = crate::output::encode_png(&img).unwrap();
            let id = id_of(&png);
            std::fs::write(pictures.join(format!("{id}.png")), &png).unwrap();
            id
        };
        let pin = Entry { pinned: true, pin_at: 7, image: image(75), ..Default::default() };
        let other = image(90);
        std::fs::write(&file, format!("[{},{{", serde_json::to_string(&pin).unwrap())).unwrap();
        let list = read_list(&file);
        assert!(list.iter().any(|e| e.image == pin.image && e.pinned && e.pin_at == 7));
        assert!(list.iter().any(|e| e.image == other && e.size == (2, 3)));
        assert!(write_list_to(&file, &serde_json::to_string(&list).unwrap()));
        assert_eq!(read_list(&file).len(), 2);
        // A power loss in the middle of a non-ASCII letter still leaves the
        // entire first record readable.
        let mut torn = format!("[{},{{\"text\":\"Ž", serde_json::to_string(&pin).unwrap()).into_bytes();
        torn.pop();
        std::fs::write(&file, torn).unwrap();
        assert!(read_list(&file).iter().any(|e| e.image == pin.image && e.pinned && e.pin_at == 7));
        std::fs::write(&file, "[").unwrap();
        std::fs::write(pictures.join(format!("{other}.png")), b"busy").unwrap();
        let _ = read_list(&file);
        assert!(!write_list_to(&file, "[]"), "a partial recovery allowed a sweep");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Turns the history on or off, as Settings does, without the settings file.
    pub fn switch(on: bool) {
        set_on(on);
    }

    /// A history from before: a text, a picture, one of each pinned, and one that was unpinned.
    /// The entries, and every name another computer could know one of them by.
    pub fn an_old_history() -> (Vec<Entry>, Vec<String>) {
        let _ = clear();
        for text in ["an old text", "an old pinned text"] {
            add(text, None);
        }
        let pictures = [211, 212].map(|seed| {
            let (img, png) = picture(seed);
            add_image(&img, &png, None);
            id_of(&png)
        });
        assert!(set_pin(false, &text_id("an old pinned text"), true).is_some() && set_pin(true, &pictures[1], true).is_some());
        note_unpinned(false, &text_id("unpinned before"), now());
        let old: Vec<Entry> = entries().into_iter().filter(|e| e.text.contains("an old") || pictures.contains(&e.image)).collect();
        assert_eq!(old.len(), 4);
        let mut names: Vec<String> = old.iter().map(|e| e.id().1).collect();
        names.push(text_id("unpinned before"));
        (old, names)
    }

    /// Lets go of `an_old_history`.
    pub fn no_old_history(old: &[Entry]) {
        for e in old.iter().filter(|e| e.pinned) {
            let (pic, id) = e.id();
            set_pin(pic, &id, false);
        }
        let _ = clear();
    }

    /// A PNG that is in no history.
    pub fn a_picture(seed: u8) -> Vec<u8> {
        picture(seed).1
    }

    /// Copied text is read only when the history keeps it or Devices shares it with a group:
    /// with the history off and nothing shared, nothing of the clipboard is read.
    #[test]
    fn copied_text_is_read_only_when_something_wants_it() {
        assert!(!copies_wanted_by(false, false, false));
        assert!(!copies_wanted_by(false, true, false));
        assert!(!copies_wanted_by(false, false, true));
        assert!(copies_wanted_by(false, true, true));
        assert!(copies_wanted_by(true, false, false));
        assert!(copies_wanted_by(true, true, true));
    }

    /// (the tests here share one list and its settings: one at a time)
    static ONE: Mutex<()> = Mutex::new(());
    /// How much the pictures held in memory may take (see `mem_budget`).
    pub(super) static BUDGET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MEM_BUDGET);
    /// How many pictures were read from the disk into memory (see `settle`).
    pub(super) static TAKEN_IN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    /// How many times the list's file was written.
    pub(super) static WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    pub fn one() -> std::sync::MutexGuard<'static, ()> {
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

    /// Whether a picture's two files are on the disk, once what waited to be written was.
    fn files_of(name: &str) -> (bool, bool) {
        flush();
        (folder().join(format!("{name}.png")).exists(), folder().join(format!("{name}-t.png")).exists())
    }

    /// A list that is there but will not open (in use, a OneDrive file not downloaded) is
    /// taken as empty for this run and never written over: its pinned entries are there at the
    /// next start. A list that is not text is kept aside. Both used to be taken for no list,
    /// and the empty one was written over them.
    #[test]
    fn a_list_that_will_not_open_is_never_written_over() {
        let d = std::env::temp_dir().join(format!("skyshot-history-read-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("history.json");
        let pinned = r#"[{"text":"pinned long ago","at":1,"pinned":true,"pin_at":2}]"#;
        std::fs::write(&f, pinned).unwrap();
        assert_eq!(read_list(&f).len(), 1);
        let lock = crate::config::locked(&f);
        assert!(read_list(&f).is_empty());
        drop(lock);
        assert!(!write_list_to(&f, "[]"), "a list that would not open was written over");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), pinned);
        let g = d.join("not-text.json");
        std::fs::write(&g, b"[{\"text\":\"\xff\"}]").unwrap();
        assert!(read_list(&g).is_empty());
        assert!(!g.exists() && d.join("not-text.json.bad").exists(), "a list that is not text was not kept aside");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Pins from another computer never push this one's own out: once `MAX_PINNED` are pinned,
    /// a pin that comes from elsewhere (a text, a picture, an entry held here) is refused, as
    /// one by hand is, and the own pins all stay pinned and in the list.
    #[test]
    fn pins_from_another_computer_never_push_the_own_ones_out() {
        let _one = one();
        keep(true);
        // (what other tests left pinned is unpinned first: the limit counts every pin)
        for e in entries().into_iter().filter(|e| e.pinned) {
            let (pic, id) = e.id();
            set_pin(pic, &id, false).expect("unpinned");
        }
        let base = now() - 100_000;
        let mine: Vec<String> = (0..MAX_PINNED).map(|i| format!("full pins: mine {i}")).collect();
        for t in &mine {
            add(t, None);
            set_pin(false, &text_id(t), true).expect("pinned");
        }
        // (an unpinned entry held here, and a few entries' room only)
        add("full pins: held here", None);
        limit(5);
        // Pinned on the other computer later than any of these: all refused.
        for i in 0..MAX_PINNED {
            assert!(!merge_pinned_text(&format!("full pins: theirs {i}"), base, now() + 10 + i as u64, "Other"), "a pin from another computer past the limit was taken");
        }
        let (_, png) = picture(31);
        assert!(!merge_pinned_image(&png, base, now() + 100, "Other", || Some(picture(31).0)), "a pinned picture past the limit was taken");
        apply_pin(false, &text_id("full pins: held here"), true, now() + 200);
        let l = entries();
        assert_eq!(l.iter().filter(|e| e.text.starts_with("full pins: mine") && e.pinned).count(), MAX_PINNED, "own pins were unpinned by pins from another computer");
        assert!(l.iter().all(|e| !e.text.starts_with("full pins: theirs")));
        assert!(l.iter().all(|e| e.image != id_of(&png)));
        assert!(l.iter().any(|e| e.text == "full pins: held here" && !e.pinned), "an entry held here was pinned past the limit");
        // (with room again, the same pin is taken)
        set_pin(false, &text_id(&mine[0]), false).expect("unpinned");
        assert!(merge_pinned_text("full pins: theirs 0", base, now() + 300, "Other"));
        for e in entries().into_iter().filter(|e| e.pinned) {
            let (pic, id) = e.id();
            set_pin(pic, &id, false).expect("unpinned");
        }
        limit(MAX_ITEMS);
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
        assert!(merge_image(&png, now(), "Other", || Some(img)));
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
        assert!(clear() == Err(Uncleared::NotWritten), "a clear that could not be remembered said it worked");
        assert_eq!(entries().len(), before);
        std::fs::remove_dir_all(cleared_file()).unwrap();
        assert_eq!(clear(), Ok(()));
        assert_eq!(unpinned_count(), 0);
    }

    /// A picture whose file another program has open is not said to be gone: how many stayed is
    /// told, they go once they can, and a pinned one is never among them.
    #[test]
    fn a_clear_says_which_pictures_are_still_on_the_disk() {
        let _one = one();
        keep(true);
        let _ = clear();
        let names: Vec<String> = [201, 202, 203].map(|seed| {
            let (img, png) = picture(seed);
            add_image(&img, &png, None);
            id_of(&png)
        }).to_vec();
        assert!(set_pin(true, &names[2], true).is_some());
        assert_eq!(files_of(&names[0]), (true, true));
        let held = folder().join(format!("{}.png", names[0]));
        // (Windows deletes no file that is open and not shared; elsewhere the folder decides)
        #[cfg(windows)]
        let lock = crate::config::locked(&held);
        #[cfg(unix)]
        let rights = |mode| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(folder(), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        #[cfg(unix)]
        rights(0o555);
        let stay = if cfg!(windows) { 1 } else { 2 };
        assert_eq!(clear(), Err(Uncleared::Left(stay)));
        assert!(held.exists());
        assert_eq!(entries().into_iter().filter(|e| e.is_image()).map(|e| e.image).collect::<Vec<_>>(), [names[2].clone()]);
        #[cfg(windows)]
        drop(lock);
        #[cfg(unix)]
        rights(0o755);
        // (by itself, a second later)
        assert!((0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            !held.exists()
        }), "it was not tried again");
        assert_eq!((files_of(&names[1]), files_of(&names[2])), ((false, false), (true, true)));
        set_pin(true, &names[2], false);
        assert_eq!(clear(), Ok(()));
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
        flush();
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
        assert_eq!(clear(), Ok(()));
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
        flush();
        let list_file = file();
        let saved = std::fs::read(&list_file).unwrap();
        std::fs::remove_file(&list_file).unwrap();
        std::fs::create_dir_all(list_file.join("in the way")).unwrap();
        assert_eq!(clear(), Err(Uncleared::NotWritten));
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
        flush();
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

    /// A reader for the tests: it counts how many times each picture (by its name) was given
    /// to it, and says `words` of a picture, or that it could not read it (None).
    fn reader(asked: std::sync::Arc<Mutex<std::collections::HashMap<String, usize>>>, words: impl Fn(&str) -> Option<String> + Send + 'static) -> Reader {
        Box::new(move |png| {
            let name = id_of(png);
            *asked.lock().unwrap().entry(name.clone()).or_default() += 1;
            words(&name)
        })
    }

    /// Waits until the pass has nothing left to read (two seconds at most).
    fn read_out() {
        let t0 = crate::ui::anim::now();
        while unread() > 0 && crate::ui::anim::since(t0) < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(unread(), 0, "the pass did not read every picture");
    }

    fn words_of(name: &str) -> Option<String> {
        entries().into_iter().find(|e| e.image == name).and_then(|e| e.words)
    }

    #[test]
    fn every_picture_is_read_once_and_its_words_are_still_there_after_a_restart() {
        let _one = one();
        start();
        keep(true);
        limit(MAX_ITEMS);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        let names: Vec<String> = (40..44u8)
            .map(|seed| {
                let (img, png) = picture(seed);
                add_image(&img, &png, None);
                id_of(&png)
            })
            .collect();
        add("history test: a text beside the pictures", None);
        assert!(names.iter().all(|n| words_of(n).is_none()));
        let asked = std::sync::Arc::new(Mutex::new(std::collections::HashMap::new()));
        let none = std::time::Duration::ZERO;
        let pass = read_pictures(reader(asked.clone(), |name| Some(format!("  words   of\n{name}  "))), none, none).expect("the pass");
        // (one pass at a time: never two pictures read together)
        assert!(read_pictures(reader(asked.clone(), |_| None), none, none).is_none());
        read_out();
        for n in &names {
            assert_eq!(asked.lock().unwrap().get(n), Some(&1), "a picture was not read once");
            // (kept with single spaces)
            assert_eq!(words_of(n), Some(format!("words of {n}")));
        }
        // (a picture that comes while the pass sleeps is read too: copied here, and from
        // another computer, which sends no words)
        let (img, png) = picture(44);
        add_image(&img, &png, None);
        let (img2, png2) = picture(45);
        assert!(merge_image(&png2, now(), "Other", || Some(img2)));
        read_out();
        for n in [id_of(&png), id_of(&png2)] {
            assert_eq!(asked.lock().unwrap().get(&n), Some(&1));
            assert_eq!(words_of(&n), Some(format!("words of {n}")));
        }
        // (copied again, it goes to the top with its words: not read again)
        add_image(&img, &png, None);
        read_out();
        assert_eq!(asked.lock().unwrap().get(&id_of(&png)), Some(&1));
        stop_reading();
        pass.join().unwrap();
        // (written with the list: what a restart reads has the words, and a pass after it
        // finds nothing to read)
        let disk = on_disk();
        for n in &names {
            assert_eq!(disk.iter().find(|e| &e.image == n).and_then(|e| e.words.clone()), Some(format!("words of {n}")));
        }
        assert!(disk.iter().filter(|e| !e.is_image()).all(|e| e.words.is_none()));
        assert!(!std::fs::read_to_string(file()).unwrap().contains("\"words\":null"), "a text is written with words it never has");
        let again = std::sync::Arc::new(Mutex::new(std::collections::HashMap::new()));
        let pass = read_pictures(reader(again.clone(), |_| Some("read twice".into())), none, none).expect("the pass");
        read_out();
        stop_reading();
        pass.join().unwrap();
        assert!(names.iter().all(|n| !again.lock().unwrap().contains_key(n)), "a picture with words was read again");
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn a_picture_that_cannot_be_read_does_not_stop_the_pass() {
        let _one = one();
        start();
        keep(true);
        limit(MAX_ITEMS);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        let names: Vec<String> = (50..55u8)
            .map(|seed| {
                let (img, png) = picture(seed);
                add_image(&img, &png, None);
                id_of(&png)
            })
            .collect();
        // (the newest is read first, and is the one that fails; another has lost its file)
        let bad = names[4].clone();
        let lost = names[2].clone();
        std::fs::remove_file(folder().join(format!("{lost}.png"))).unwrap();
        let asked = std::sync::Arc::new(Mutex::new(std::collections::HashMap::new()));
        let fails = bad.clone();
        let none = std::time::Duration::ZERO;
        let pass = read_pictures(reader(asked.clone(), move |name| (name != fails).then(|| "read".to_string())), none, none).expect("the pass");
        read_out();
        for n in &names {
            let want = if *n == bad || *n == lost { None } else { Some("read".to_string()) };
            assert_eq!(words_of(n), want);
        }
        // (asked once, not again and again; and not at all without its file)
        assert_eq!(asked.lock().unwrap().get(&bad), Some(&1));
        assert_eq!(asked.lock().unwrap().get(&lost), None);
        // (a picture too large to read is not given to the reader: it has no words)
        {
            let mut l = list();
            let e = l.iter_mut().find(|e| e.image == names[0]).unwrap();
            (e.words, e.size) = (None, (8000, 4000));
        }
        wake_reader();
        read_out();
        assert_eq!(words_of(&names[0]), Some(String::new()));
        assert_eq!(asked.lock().unwrap().get(&names[0]), Some(&1));
        stop_reading();
        pass.join().unwrap();
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn a_picture_that_cannot_be_read_still_ends_what_the_window_says_is_being_read() {
        let _one = one();
        start();
        keep(true);
        limit(MAX_ITEMS);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        // (several pictures in a row that cannot be read, the last of them too: no reader for
        // the languages, a lost file)
        for seed in 70..73u8 {
            let (img, png) = picture(seed);
            add_image(&img, &png, None);
        }
        let (has, got) = std::sync::mpsc::channel::<()>();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let pass = read_pictures(
            Box::new(move |_| {
                let _ = has.send(());
                let _ = wait.lock().unwrap().recv();
                None
            }),
            std::time::Duration::ZERO,
            std::time::Duration::ZERO,
        )
        .expect("the pass");
        got.recv().unwrap();
        // (the window, as it looks: it counts again only when the list's revision moves)
        let mut seen = changes();
        let mut said = unread();
        assert_eq!(said, 3);
        for _ in 0..3 {
            go.send(()).unwrap();
        }
        let t0 = crate::ui::anim::now();
        while said > 0 && crate::ui::anim::since(t0) < std::time::Duration::from_secs(2) {
            if changes() != seen {
                seen = changes();
                said = unread();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(said, 0, "the window still says pictures are being read");
        stop_reading();
        pass.join().unwrap();
        // (not read, and not given words: asked again at the next run)
        assert_eq!(entries().iter().filter(|e| e.is_image() && e.words.is_none()).count(), 3);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn the_pass_stops_when_skyshot_closes() {
        let _one = one();
        start();
        keep(true);
        limit(MAX_ITEMS);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
        for seed in 60..66u8 {
            let (img, png) = picture(seed);
            add_image(&img, &png, None);
        }
        // (the reader says when it has a picture, and reads on only when it is let)
        let (has, got) = std::sync::mpsc::channel::<()>();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = count.clone();
        let pass = read_pictures(
            Box::new(move |_| {
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = has.send(());
                let _ = wait.lock().unwrap().recv();
                Some("read".into())
            }),
            std::time::Duration::ZERO,
            // (a long rest between two pictures: the stop does not wait for it to end)
            std::time::Duration::from_secs(30),
        )
        .expect("the pass");
        got.recv().unwrap();
        let t0 = crate::ui::anim::now();
        stop_reading();
        go.send(()).unwrap();
        pass.join().unwrap();
        assert!(crate::ui::anim::since(t0) < std::time::Duration::from_secs(5), "the pass rested on after it was stopped");
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1, "pictures were read after the stop");
        assert_eq!(entries().iter().filter(|e| e.is_image() && e.words.is_none()).count(), 5);
        // (nothing runs: nothing is said to be read still)
        assert_eq!(unread(), 0);
        // (a pass that sleeps, with nothing to read, ends at the stop as well)
        let pass = read_pictures(Box::new(|_| Some(String::new())), std::time::Duration::ZERO, std::time::Duration::ZERO).expect("the pass");
        std::thread::sleep(std::time::Duration::from_millis(50));
        stop_reading();
        pass.join().unwrap();
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    fn on_disk_list() -> Vec<Entry> {
        on_disk()
    }

    fn unpinned_count() -> usize {
        entries().iter().filter(|e| !e.pinned).count()
    }

    /// The list as it is on the disk, once what waited to be written was.
    fn on_disk() -> Vec<Entry> {
        flush();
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
    fn a_later_unpin_survives_clearing_and_copying_again() {
        let _one = one();
        fresh();
        let text = "history test: unpinned elsewhere while still here";
        let id = text_id(text);
        let at = now() + 100;
        add(text, None);
        apply_pin(false, &id, false, at);
        let remembered = unpinned_at(false, &id);
        assert!(flush());
        clear().unwrap();
        add(text, None);
        apply_pin(false, &id, true, at - 1);
        let stale = pinned(text);
        apply_pin(false, &id, true, at);
        let tie = pinned(text);
        apply_pin(false, &id, true, at + 1);
        let newer = pinned(text);
        set_pin(false, &id, false);
        fresh();
        assert!(!stale && !tie && newer, "an older pin overruled the unpin");
        assert_eq!(remembered, at);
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

    #[test]
    fn remote_pin_messages_leave_a_disabled_history_alone() {
        let _one = one();
        let before = on();
        switch(true);
        let text = "local pin while history is disabled";
        let id = text_id(text);
        add(text, None);
        let pinned = set_pin(false, &id, true).unwrap();
        switch(false);
        apply_pin(false, &id, false, pinned.pin_at + 1);
        switch(true);
        let stayed = entries().iter().any(|e| e.text == text && e.pinned && e.pin_at == pinned.pin_at);
        set_pin(false, &id, false);
        let _ = clear();
        switch(before);
        assert!(stayed, "a peer changed a pin while history was off");
    }

    #[test]
    fn a_copy_waiting_for_its_png_cannot_return_after_clear_or_restart() {
        let _one = one();
        fresh();
        switch(true);
        let (img, png) = picture(237);
        let id = id_of(&png);
        let found = || entries().iter().any(|e| e.image == id);
        let before_clear = PictureCopy::now();
        assert!(clear().is_ok());
        before_clear.finish(&img, png.clone(), false);
        assert!(!found());
        let before_pause = PictureCopy::now();
        switch(false);
        switch(true);
        before_pause.finish(&img, png.clone(), false);
        assert!(!found());
        PictureCopy::now().finish(&img, png, false);
        assert!(found());
        fresh();
    }

    #[test]
    fn disabling_history_during_unpack_cancels_old_and_pinned_images() {
        let _one = one();
        switch(true);
        let mut took = Vec::new();
        for (seed, pinned) in [(186, false), (187, true)] {
            let (img, png) = picture(seed);
            let at = now().max(cleared_at()).saturating_add(1);
            let unpack = || {
                switch(false);
                switch(true);
                Some(img)
            };
            let merged = if pinned {
                merge_pinned_image(&png, at, at, "peer", unpack)
            } else {
                merge_image(&png, at, "peer", unpack)
            };
            let id = id_of(&png);
            let present = entries().iter().any(|e| e.image == id);
            if pinned && present { set_pin(true, &id, false); }
            took.push((merged, present));
        }
        assert_eq!(took, [(false, false), (false, false)]);
    }

    /// Back to a history kept, of the usual length, cleared, with nothing cleared a moment ago
    /// (what comes from another computer is taken).
    fn fresh() {
        start();
        keep(true);
        limit(MAX_ITEMS);
        let _ = clear();
        cleared().store(0, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn whether_another_history_is_full_is_judged_by_its_own_limit() {
        let _one = one();
        fresh();
        limit(3);
        let old = "history test: older than everything over there";
        assert!(merge_text(old, now() - 1000, "Other"));
        // (the other computer holds three entries, all newer than this one)
        let theirs: Vec<Held> = (0..3u64).map(|i| (false, format!("{:024x}", i + 1), now() - 100 + i, false, 0)).collect();
        let offered = |keeps| lacking(&theirs, 0, keeps).iter().any(|e| e.text == old);
        // (it keeps three: full, with no room for an older one)
        assert!(!offered(3));
        // (it keeps a thousand: there is room, whatever this computer keeps)
        assert!(offered(1000));
        // (a Skyshot that does not say: this computer's limit, as before)
        assert!(!offered(0));
        fresh();
    }

    #[test]
    fn a_picture_from_another_computer_that_is_here_already_is_not_unpacked() {
        let _one = one();
        fresh();
        let (img, png) = picture(41);
        let name = id_of(&png);
        add_image(&img, &png, None);
        let unpacked = std::cell::Cell::new(0);
        let unpack = || {
            unpacked.set(unpacked.get() + 1);
            Some(img.clone())
        };
        assert!(!merge_image(&png, now(), "Other", unpack));
        // (pinned over there later: pinned here too, still without unpacking it)
        assert!(merge_pinned_image(&png, now(), now() + 5, "Other", unpack));
        assert!(entries().iter().any(|e| e.image == name && e.pinned));
        assert_eq!(unpacked.get(), 0, "a picture held already was unpacked");
        // (one that is not here is unpacked, once)
        let (img2, png2) = picture(42);
        assert!(merge_image(&png2, now(), "Other", || {
            unpacked.set(unpacked.get() + 1);
            Some(img2)
        }));
        assert_eq!(unpacked.get(), 1);
        set_pin(true, &name, false);
        fresh();
    }

    #[test]
    fn changes_that_come_together_are_written_together() {
        let _one = one();
        fresh();
        limit(MOST_ITEMS);
        assert!(flush());
        let before = WRITES.load(std::sync::atomic::Ordering::SeqCst);
        let t0 = std::time::Instant::now();
        for i in 0..300 {
            assert!(merge_text(&format!("history test: one of many, {i}"), now(), "Other"));
        }
        // (no change wrote the list itself: only the writer did, once a WRITE_AFTER at most)
        let most = (t0.elapsed().as_millis() / WRITE_AFTER.as_millis()) as usize + 1;
        let wrote = WRITES.load(std::sync::atomic::Ordering::SeqCst) - before;
        assert!(wrote <= most, "{wrote} writes for 300 changes in {:?}", t0.elapsed());
        // (and all of it is on the disk once it is written)
        assert_eq!(on_disk().iter().filter(|e| e.text.starts_with("history test: one of many")).count(), 300);
        fresh();
    }

    #[test]
    fn switching_keeping_off_reads_no_more_pictures_than_memory_takes() {
        let _one = one();
        fresh();
        let mut names = Vec::new();
        for seed in 30..36 {
            let (img, png) = picture(seed);
            names.push(id_of(&png));
            add_image(&img, &png, None);
        }
        flush();
        // (room in memory for the newest three: the last three copied)
        let size = |n: &String| file_sizes(&Entry { image: n.clone(), ..Default::default() });
        BUDGET.store(names[3..].iter().map(size).sum(), std::sync::atomic::Ordering::SeqCst);
        let before = TAKEN_IN.load(std::sync::atomic::Ordering::SeqCst);
        keep(false);
        assert_eq!(TAKEN_IN.load(std::sync::atomic::Ordering::SeqCst) - before, 3, "pictures were read into memory only to be let go");
        let l = entries();
        assert!(names[3..].iter().all(|n| l.iter().any(|e| &e.image == n)), "the newest left the list");
        assert!(names[..3].iter().all(|n| l.iter().all(|e| &e.image != n)), "more is held than memory takes");
        // (the files of all six go: of those held, once they are held whole)
        for n in &names {
            assert_eq!(files_of(n), (false, false));
        }
        BUDGET.store(MEM_BUDGET, std::sync::atomic::Ordering::SeqCst);
        fresh();
    }

    #[test]
    fn a_picture_whose_file_was_changed_is_neither_held_nor_deleted() {
        let _one = one();
        fresh();
        let (img, png) = picture(37);
        let name = id_of(&png);
        add_image(&img, &png, None);
        flush();
        // (its file is no longer what was written: another picture's bytes)
        std::fs::write(folder().join(format!("{name}.png")), picture(38).1).unwrap();
        keep(false);
        assert!(!held_names().contains(&name), "a changed file was taken for the picture");
        assert_eq!(files_of(&name), (true, true), "the files of a picture that is not held were deleted");
        fresh();
    }

    #[test]
    fn a_redirected_history_folder_cannot_supply_pictures_or_be_swept() {
        let root = crate::config::dir().join("redirected history");
        let (dir, other) = (root.join("history"), root.join("other"));
        std::fs::create_dir_all(&other).unwrap();
        let file = other.join("0123456789abcdef01234567-t.png");
        std::fs::write(&file, picture(17).1).unwrap();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&other, &dir).is_ok();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&other, &dir).is_ok();
        if linked {
            assert!(!picture_folder(&dir));
            assert!(read_thumb(&dir.join(file.file_name().unwrap())).is_none());
            assert!(own_files_in(&dir).is_none());
            #[cfg(windows)]
            std::fs::remove_dir(&dir).unwrap();
            #[cfg(unix)]
            std::fs::remove_file(&dir).unwrap();
        }
        assert!(picture_folder(&other));
        assert_eq!(own_files_in(&other).unwrap().len(), 1);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(other).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn a_blocked_history_folder_is_not_an_empty_folder() {
        let path = crate::config::dir().join("unavailable history");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(own_files_in(&path), Some(Vec::new()));
        std::fs::write(&path, b"unavailable").unwrap();
        assert_eq!(own_files_in(&path), None);
        assert!(!picture_folder(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"unavailable");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_recovered_picture_has_no_shared_pin_until_pinned_here() {
        let _one = one();
        fresh();
        let (img, png) = picture(117);
        let name = id_of(&png);
        add_image(&img, &png, None);
        flush();
        list().iter_mut().find(|e| e.image == name).unwrap().recovered = true;
        let shared = summary().iter().any(|h| h.1 == name);
        apply_pin(true, &name, true, now() + 10);
        let by_id = pinned_lacking(&[]).iter().any(|e| e.image == name);
        let by_file = merge_pinned_image(&png, now(), now() + 20, "peer", || Some(img));
        let local = pin(true, &name, true).is_ok();
        let pinned = pinned_lacking(&[]).iter().any(|e| e.image == name);
        set_pin(true, &name, false);
        fresh();
        assert!(!shared && !by_id && !by_file);
        assert!(local && pinned);
    }

    #[test]
    fn a_missing_picture_cannot_be_pinned_by_its_old_list_entry() {
        let _one = one();
        fresh();
        let (img, png) = picture(62);
        let id = id_of(&png);
        add_image(&img, &png, None);
        flush();
        let file = folder().join(format!("{id}.png"));
        std::fs::remove_file(&file).unwrap();
        let missing = pin(true, &id, true).err();
        std::fs::write(&file, []).unwrap();
        apply_pin(true, &id, true, now() + 10);
        let pinned = entries().iter().any(|e| e.image == id && e.pinned);
        std::fs::write(&file, &png).unwrap();
        if pinned {
            set_pin(true, &id, false);
        }
        fresh();
        assert_eq!(missing, Some(Refused::NotWritten), "an absent picture was pinned");
        assert!(!pinned, "an empty file was pinned");
    }

    #[test]
    fn a_restored_thumbnail_must_fit_and_have_a_picture_name() {
        let _one = one();
        let e = Entry { image: "../picture".into(), ..Default::default() };
        assert!(image_path(&e).is_none() && thumb(&e).is_none());
        let e = Entry { image: id_of(&picture(144).1), ..Default::default() };
        let path = thumb_path(&e);
        std::fs::create_dir_all(folder()).unwrap();
        let img = crate::output::Image { w: THUMB_W + 1, h: 1, px: vec![255; 4 * (THUMB_W + 1) as usize] };
        std::fs::write(&path, crate::output::encode_png(&img).unwrap()).unwrap();
        assert!(thumb(&e).is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_history_entry_cannot_supply_a_different_picture_from_its_file() {
        let _one = one();
        fresh();
        let (img, png) = picture(63);
        let name = id_of(&png);
        add_image(&img, &png, None);
        flush();
        let e = entries().into_iter().find(|e| e.image == name).unwrap();
        let path = image_path(&e).unwrap();
        std::fs::write(&path, picture(64).1).unwrap();
        let other = image_png(&e);
        std::fs::write(&path, &png).unwrap();
        let original = image_png(&e);
        fresh();
        assert!(other.is_none(), "another picture was supplied for copy or sharing");
        assert_eq!(original, Some(png));
    }

    #[test]
    fn copying_the_same_picture_restores_missing_history_files() {
        let _one = one();
        fresh();
        let (img, png) = picture(65);
        let name = id_of(&png);
        add_image(&img, &png, None);
        let pinned = pin(true, &name, true).unwrap();
        flush();
        std::fs::remove_file(image_path(&pinned).unwrap()).unwrap();
        add_image(&img, &png, None);
        let restored = image_png(&pinned);
        std::fs::remove_file(thumb_path(&pinned)).unwrap();
        add_image(&img, &png, None);
        let small = thumb(&pinned);
        let pins: Vec<_> = entries().into_iter().filter(|e| e.image == name && e.pinned).map(|e| e.pin_at).collect();
        set_pin(true, &name, false);
        fresh();
        assert_eq!(restored, Some(png), "copying again left the picture missing");
        assert!(small.is_some(), "the thumbnail was not restored");
        assert_eq!(pins, [pinned.pin_at]);
    }

    #[test]
    fn a_picture_whose_file_cannot_be_written_is_not_pinned() {
        let _one = one();
        fresh();
        keep(false);
        let (img, png) = picture(39);
        let name = id_of(&png);
        add_image(&img, &png, None);
        flush();
        // (the history's folder cannot be written: a file stands where it goes)
        let aside = crate::config::dir().join("history-aside-for-test");
        let _ = std::fs::remove_dir_all(&aside);
        let had = folder().exists();
        if had {
            std::fs::rename(folder(), &aside).unwrap();
        }
        std::fs::write(folder(), b"in the way").unwrap();
        assert_eq!(pin(true, &name, true).err(), Some(Refused::NotWritten));
        let e = entries().into_iter().find(|e| e.image == name).expect("the entry");
        assert!(!e.pinned, "pinned though its picture is only in memory");
        assert_eq!(image_png(&e).as_deref(), Some(&png[..]), "the picture was lost");
        assert!(on_disk().iter().all(|x| x.image != name));
        // (pinned on another computer: likewise, not here while it cannot be written)
        apply_pin(true, &name, true, now() + 10);
        assert!(!entries().iter().any(|e| e.image == name && e.pinned));
        std::fs::remove_file(folder()).unwrap();
        if had {
            std::fs::rename(&aside, folder()).unwrap();
        }
        // (with the folder back it is pinned, with its files there)
        assert!(pin(true, &name, true).expect("pinned").pinned);
        assert_eq!(files_of(&name), (true, true));
        assert!(on_disk().iter().any(|x| x.image == name && x.pinned));
        set_pin(true, &name, false);
        fresh();
    }

    #[test]
    fn texts_are_the_same_whatever_their_line_ends() {
        for (a, b) in [("a\r\nb", "a\nb"), ("a\r\r\nb", "a\r\nb"), ("a\r\r\nb", "a\r\r\nb"), ("a\r\r\nb", "a\r\n\nb"),("a\rb", "a\nb"), ("ab", "abc"), ("", ""), ("a\r\n", "a\n"), ("a\r", "a"), ("\r\n\r\n", "\n\n"), ("x", "x")] {
            assert_eq!(same(a, b), a.replace("\r\n", "\n") == b.replace("\r\n", "\n"), "{a:?} and {b:?}");
        }
    }
}

/// The write can be overtaken while the target application recovers focus.
pub fn still_selected(written: u64, now: u64) -> bool {
    written != 0 && written == now
}

#[test]
fn a_later_copy_cannot_be_pasted_on_behalf_of_history() {
    assert!(still_selected(77, 77));
    assert!(!still_selected(77, 78));
    assert!(!still_selected(0, 0));
}

pub fn paste_changed() {
    crate::notify("Nothing pasted", "The clipboard changed. Choose the item again.");
}
