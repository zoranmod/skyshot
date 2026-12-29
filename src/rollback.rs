//! The two copies on either side of a Mac update. A swap leaves both in place even
//! when the folder will allow no more changes.
use std::path::{Path, PathBuf};

/// The volume and file number travel with a bundle when its name changes.
pub type Id = (u64, u64);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Pair {
    pub app: PathBuf,
    pub backup: PathBuf,
    pub old: Id,
    pub new: Id,
}

/// Why the copies were not exchanged.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum No {
    /// The files would not have it: the note stays, and the next start tries again.
    Files,
    /// The one set aside is not signed as Skyshot's own, or is damaged while the one in its
    /// place is good: that will not change.
    Never,
}

/// The copy an update makes beside the app, written down before there is anything of it.
/// Nothing else is ever looked for or removed.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Copied {
    pub path: PathBuf,
    /// Its number, once the empty directory exists. (The name is the replaced copy's after the swap: that one
    /// has another number.)
    pub id: Option<Id>,
}

/// Only the exact temporary name generated beside the application is eligible.
pub const OLD: &str = ".Skyshot.app.old";

pub fn named_backup(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { return false };
    name.strip_prefix(OLD).and_then(|n| n.strip_prefix('-')).and_then(|n| n.strip_suffix(".app"))
        .is_some_and(|n| n.len() == 16 && n.bytes().all(|c| c.is_ascii_hexdigit()))
}

const NOTE_MAX: u64 = 1024 * 1024;

/// A note that can be read and says nothing, or is longer than any of Skyshot's. (One that cannot
/// be read now may be whole.)
fn damaged(note: &Path) -> bool {
    match crate::config::read_limited(note, NOTE_MAX) {
        Ok(data) => serde_json::from_slice::<Vec<Copied>>(&data).is_err(),
        Err(e) => e.kind() == std::io::ErrorKind::InvalidData && note.symlink_metadata().is_ok_and(|m| m.is_file()),
    }
}

impl Copied {
    /// A failed copy may still contain the running program. Keep it on the list until a
    /// different copy starts. A path that changed hands is never removed.
    pub fn sweep(note: &Path, me: &Path, running: Option<&Path>, remembered: &Path, number: impl Fn(&Path) -> Option<Id>) {
        Self::retain(note, |left| {
            if left.path.parent() != me.parent() {
                return true;
            }
            let named = named_backup(&left.path);
            let there = number(&left.path);
            let ours = there.is_some() && left.id.is_none_or(|id| there == Some(id));
            if named && there.is_none() && left.path.symlink_metadata().is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) {
                return true;
            }
            if !named || !ours || left.path == me || left.path == remembered {
                return false;
            }
            // (by number: the same folder has two names under /var and /private/var)
            if running.and_then(&number).is_none_or(|id| Some(id) == there) {
                return true;
            }
            // Before the staged directory's identity was recorded only an empty folder can be ours.
            let removed = if left.id.is_some() { std::fs::remove_dir_all(&left.path) } else { std::fs::remove_dir(&left.path) };
            removed.is_err()
        });
    }

    fn records(note: &Path) -> Option<Vec<Self>> {
        match crate::config::read_limited(note, NOTE_MAX) {
            Ok(d) => serde_json::from_slice(&d).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
            Err(_) => None,
        }
    }

    #[cfg(test)]
    pub fn read(note: &Path) -> Vec<Self> {
        Self::records(note).unwrap_or_default()
    }

    /// Writes this one down beside the others, or its number once it has one. A damaged list is
    /// kept under another name and a new one begun: left in its place it refused every update.
    pub fn write(&self, note: &Path) -> bool {
        let mut all = match Self::records(note) {
            Some(all) => all,
            None if damaged(note) && std::fs::rename(note, note.with_extension("damaged")).is_ok() => Vec::new(),
            None => return false,
        };
        all.retain(|c| c.path != self.path);
        all.push(self.clone());
        serde_json::to_vec(&all).is_ok_and(|data| data.len() as u64 <= NOTE_MAX && crate::config::write_safely(note, &data))
    }

    /// Strikes out those that `keep` says no to.
    pub fn retain(note: &Path, keep: impl FnMut(&Self) -> bool) {
        let Some(mut all) = Self::records(note) else { return };
        let before = all.len();
        all.retain(keep);
        if all.is_empty() {
            let _ = std::fs::remove_file(note);
        } else if all.len() != before {
            let _ = serde_json::to_vec(&all).is_ok_and(|data| crate::config::write_safely(note, &data));
        }
    }
}

impl Pair {
    pub fn read(note: &Path) -> Option<Self> {
        let pair = match crate::config::read_limited(note, NOTE_MAX) {
            Ok(data) => serde_json::from_slice(&data).ok(),
            // (longer than any of Skyshot's: as damaged as one that says nothing)
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => None,
            Err(_) => return None,
        };
        if pair.is_none() {
            // A damaged note names no trustworthy paths. Leave both bundles alone.
            let _ = std::fs::remove_file(note);
        }
        pair
    }

    /// Write down both names first. Until checked in its place, the new copy
    /// is the one that must step aside. Err says where the working copy is.
    pub fn install(&self, note: &Path, id: impl Fn(&Path) -> Option<Id>, swap: impl Fn(&Path, &Path) -> bool,
                   valid: impl FnOnce() -> bool) -> Result<bool, PathBuf> {
        let Ok(data) = serde_json::to_vec(self) else { return Ok(false) };
        if data.len() as u64 > NOTE_MAX || !matches!(note.try_exists(), Ok(false)) || !crate::config::write_safely(note, &data) {
            return Ok(false);
        }
        if id(&self.app) != Some(self.old) || id(&self.backup) != Some(self.new) || !swap(&self.app, &self.backup) {
            let _ = std::fs::remove_file(note);
            return Ok(false);
        }
        if valid() && std::fs::remove_file(note).is_ok() {
            return Ok(true);
        }
        self.restore(note, id, |a, b| if swap(a, b) { Ok(()) } else { Err(No::Files) }).map(|_| false)
    }

    /// Never exchange a copy someone else has put there since.
    /// Err says where the copy is that did not go back; the note stays only if it may yet.
    pub fn restore(&self, note: &Path, id: impl Fn(&Path) -> Option<Id>, swap: impl Fn(&Path, &Path) -> Result<(), No>) -> Result<(), PathBuf> {
        let current = id(&self.app);
        let missing = current.is_none() && matches!(self.app.try_exists(), Ok(false));
        // (someone put another copy there, or took the backup away: nothing is left to restore,
        // and a note that stayed would hold up every update)
        let gone = matches!(self.backup.try_exists(), Ok(false));
        let backup = id(&self.backup);
        let changed = backup.is_some_and(|b| b != self.old) && current != Some(self.old);
        if gone || changed || current.is_some_and(|c| c != self.old && c != self.new) {
            let _ = std::fs::remove_file(note);
            return if gone { Ok(()) } else { Err(self.backup.clone()) };
        }
        let safe = (missing || current == Some(self.new)) && backup == Some(self.old);
        if current != Some(self.old) {
            match if safe { swap(&self.backup, &self.app) } else { Err(No::Files) } {
                Ok(()) => {}
                Err(No::Files) => return Err(self.backup.clone()),
                Err(No::Never) => {
                    let _ = std::fs::remove_file(note);
                    return Err(self.backup.clone());
                }
            }
        }
        let _ = std::fs::remove_file(note);
        Ok(())
    }
}

#[test]
fn two_refused_renames_keep_the_working_copy() {
    let dir = stage("restore");
    let app = dir.join("Skyshot.app");
    let backup = dir.join(".Skyshot.app.old-1234567890abcdef.app");
    let note = dir.join("restore.json");
    std::fs::create_dir(&app).unwrap();
    std::fs::create_dir(&backup).unwrap();
    std::fs::write(app.join("program"), b"working").unwrap();
    std::fs::write(backup.join("program"), b"new").unwrap();
    let id = |p: &Path| Some((1, std::fs::metadata(p.join("program")).ok()?.len()));
    let pair = Pair { app: app.clone(), backup: backup.clone(), old: (1, 7), new: (1, 3) };
    let swap = |a: &Path, b: &Path| {
        let tmp = dir.join("aside");
        std::fs::rename(a, &tmp).unwrap();
        std::fs::rename(b, a).unwrap();
        std::fs::rename(tmp, b).unwrap();
        true
    };
    assert_eq!(pair.install(&note, id, |_, _| false, || panic!()), Ok(false));
    assert_eq!(id(&app), Some(pair.old));
    let result = pair.install(&note, id, |a, b| a == app && swap(a, b), || false);
    assert_eq!(std::fs::read(backup.join("program")).unwrap(), b"working");
    assert_eq!(result, Err(backup.clone()));
    let again = Pair::read(&note).unwrap();
    assert_eq!(again.restore(&note, id, |_, _| Err(No::Files)), Err(backup.clone()));
    assert!(app.exists() && note.exists());
    // (one that is not Skyshot's own never goes back: said once, and updates go on)
    let said = std::fs::read(&note).unwrap();
    assert_eq!(again.restore(&note, id, |_, _| Err(No::Never)), Err(backup.clone()));
    assert!(!note.exists() && id(&app) == Some(pair.new) && id(&backup) == Some(pair.old), "both stay as they are");
    std::fs::write(&note, &said).unwrap();
    // (another copy put there by hand: said once, never swapped, and updates go on)
    assert!(again.restore(&note, |_| Some((9, 9)), |_, _| panic!()).is_err() && !note.exists());
    std::fs::write(&note, &said).unwrap();
    let away = Pair { app: app.clone(), backup: dir.join("taken away"), old: (1, 7), new: (1, 3) };
    assert!(away.restore(&note, id, |_, _| panic!()).is_ok() && !note.exists());
    std::fs::write(&note, &said).unwrap();
    Pair::read(&note).unwrap().restore(&note, id, |a, b| if swap(a, b) { Ok(()) } else { Err(No::Files) }).unwrap();
    assert_eq!(std::fs::read(app.join("program")).unwrap(), b"working");
    assert!(!note.exists());
    assert_eq!(pair.install(&note, id, swap, || true), Ok(true));
    assert_eq!((id(&app), id(&backup)), (Some(pair.new), Some(pair.old)));
    assert!(!note.exists());
    std::fs::rename(&app, dir.join("away")).unwrap();
    pair.restore(&note, id, |a, b| std::fs::rename(a, b).map_err(|_| No::Files)).unwrap();
    assert_eq!(id(&app), Some(pair.old));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
fn stage(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("skyshot-update-{name}-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn a_replaced_backup_or_invalid_note_cannot_block_updates() {
    let dir = stage("stale");
    let note = dir.join("restore.json");
    let pair = Pair { app: dir.join("Skyshot.app"), backup: dir.join(".Skyshot.app.old-0123456789abcdef.app"), old: (1, 1), new: (1, 2) };
    std::fs::create_dir(&pair.app).unwrap();
    std::fs::create_dir(&pair.backup).unwrap();
    std::fs::write(&note, serde_json::to_vec(&pair).unwrap()).unwrap();
    let id = |p: &Path| Some(if p == pair.app { pair.new } else { (1, 9) });
    assert!(pair.restore(&note, id, |_, _| panic!("unrelated backup")).is_err());
    assert!(!note.exists() && pair.backup.exists());
    std::fs::write(&note, b"{").unwrap();
    assert!(Pair::read(&note).is_none() && !note.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_oversized_update_record_cannot_start_a_swap() {
    let dir = stage("too-long");
    let note = dir.join("pending");
    let pair = Pair { app: PathBuf::from("x".repeat(NOTE_MAX as usize)), backup: dir.join("old"), old: (1, 7), new: (1, 3) };
    assert_eq!(pair.install(&note, |_| panic!("not saved"), |_, _| panic!("not saved"), || false), Ok(false));
    assert!(!note.exists());
    let mut data = b"[]".to_vec();
    data.resize(NOTE_MAX as usize + 1, b' ');
    std::fs::write(&note, &data).unwrap();
    assert!(Copied::records(&note).is_none());
    // (nor does one that is too long hold up every update after it)
    assert!(Pair::read(&note).is_none() && !note.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_cut_list_of_copies_does_not_lose_the_paths_still_to_be_checked() {
    let dir = stage("cut");
    let note = dir.join("copies");
    std::fs::write(&note, b"[{").unwrap();
    Copied::retain(&note, |_| panic!("no complete record"));
    // (updates go on: the cut list is kept beside the new one)
    let next = Copied { path: dir.join("new.app"), id: None };
    assert!(next.write(&note));
    assert_eq!(Copied::read(&note), [next]);
    assert_eq!(std::fs::read(note.with_extension("damaged")).unwrap(), b"[{");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_interruption_before_the_folder_number_leaves_at_most_an_empty_folder() {
    let dir = stage("before-number");
    let note = dir.join("copies");
    let me = dir.join("Skyshot.app");
    let left = Copied { path: dir.join(".Skyshot.app.old-1234567890abcdef.app"), id: None };
    assert!(left.write(&note));
    std::fs::create_dir(&left.path).unwrap();
    let id = |p: &Path| Some((1, if p == me { 1 } else { 2 }));
    Copied::sweep(&note, &me, Some(&me), Path::new(""), id);
    assert!(!left.path.exists() && !note.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_unused_update_copies_are_removed() {
    let dir = stage("copies");
    let note = dir.join("copies.json");
    let app = dir.join("Skyshot.app");
    let name = |n| dir.join(format!(".Skyshot.app.old-{n:016x}.app"));
    let id = |p: &Path| Some((1, std::fs::metadata(p.join("program")).ok()?.len()));
    for k in 1..=5 {
        let path = name(k);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("program"), vec![0; k]).unwrap();
        if k != 5 {
            let before = if k == 3 { Some((1, 30)) } else { id(&path) };
            assert!(Copied { path, id: before }.write(&note));
        }
    }
    // A crash between reserving the name and writing its identity cannot give an
    // update permission to remove a nonempty directory.
    let untracked = name(6);
    std::fs::create_dir(&untracked).unwrap();
    std::fs::write(untracked.join("program"), b"mine").unwrap();
    assert!(Copied { path: untracked.clone(), id: None }.write(&note));
    // The first is running, the second unused, the third replaced, the fourth remembered,
    // and no update ever owned the fifth.
    Copied::sweep(&note, &app, Some(&name(1)), &name(4), id);
    assert!(name(1).exists() && !name(2).exists() && name(3).exists() && name(4).exists() && name(5).exists());
    assert!(untracked.join("program").exists());
    std::fs::remove_dir_all(&untracked).unwrap();
    Copied::sweep(&note, &app, Some(&name(1)), &name(4), id);
    assert_eq!(Copied::read(&note), [Copied { path: name(1), id: Some((1, 1)) }]);
    Copied::sweep(&note, &app, None, &name(4), id);
    assert!(name(1).exists() && note.exists());
    Copied::sweep(&note, &app, Some(&name(5)), &name(4), id);
    assert!(!name(1).exists() && !note.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
