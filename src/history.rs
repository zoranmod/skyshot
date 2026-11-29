//! Clipboard history: the last things copied on this computer, and the text that came from the
//! other computers of the group, newest first. Kept in history.json beside the settings, which
//! only this user may read, until "Clear all". The same on every system; each system fills it
//! from its own clipboard watching (src/mac/clip.rs, src/win/clip.rs) and has its own window
//! (src/mac/history.rs, src/win/history.rs); what the window shows is ui/history.rs.
//!
//! What a password manager marks as private never comes here: the systems leave it out before
//! they call `add`, by the same rules as for sharing.

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

/// How many entries are kept.
pub const MAX_ITEMS: usize = 25;
/// Longer text is not kept (the same limit as for sharing).
pub const MAX_BYTES: usize = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    pub text: String,
    /// Seconds since 1970.
    pub at: u64,
    /// The computer it came from; empty for this one.
    #[serde(default)]
    pub from: String,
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
        let l: Vec<Entry> = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Mutex::new(l)
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn save(l: &[Entry]) {
    let _ = std::fs::create_dir_all(crate::config::dir());
    let Ok(json) = serde_json::to_string(l) else { return };
    let _ = std::fs::write(file(), json);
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
    if l.first().map(|e| same(&e.text, text)).unwrap_or(false) {
        // (copied again, or the clipboard change that a clip from another computer caused)
        if let Some(f) = from {
            l[0].from = f.to_string();
            CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        return;
    }
    l.retain(|e| !same(&e.text, text));
    l.insert(0, Entry { text: text.to_string(), at: now(), from: from.unwrap_or_default().to_string() });
    l.truncate(MAX_ITEMS);
    save(&l);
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
