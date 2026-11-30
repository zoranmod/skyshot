//! Settings, kept in %APPDATA%\Skyshot\config.json (on a Mac:
//! ~/Library/Application Support/Skyshot/config.json).

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::PathBuf;

/// A global shortcut: on Windows its modifier flags (Alt 1, Ctrl 2, Shift 4, Win 8) and a
/// virtual key.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// Whether the mouse pointer shows in screenshots (off by default).
    pub capture_cursor: bool,
    /// A small note on screen after copying and saving.
    pub toasts: bool,
    /// Offer the same selection next time.
    pub keep_selection: bool,
    /// Ask where to save each file, instead of putting it straight into the chosen folder.
    pub ask_save: bool,
    /// Copied text goes to the other computers of the group (Devices), and theirs comes here.
    pub share_clip: bool,
    /// Screenshots Skyshot copies go to the other computers of the group, and theirs come here.
    pub share_pictures: bool,
    /// Dashed guide lines through the pointer while an area is chosen.
    pub guides: bool,
    /// Look on GitHub for a newer version when Skyshot starts and once a day (on by default).
    pub check_updates: bool,
    /// The version the user put off with "Later": it is not offered again by itself.
    pub skipped_version: String,
    /// Arrow colour, 0xRRGGBB.
    pub arrow_color: u32,
    /// Arrow thickness in pixels at 100 % scaling.
    pub arrow_width: f32,
    /// Folder for screenshots; empty means Pictures\Skyshot.
    pub shots_dir: String,
    /// Folder for recordings; empty means Videos\Skyshot.
    pub videos_dir: String,
    /// The last selection in screen coordinates [left, top, right, bottom].
    pub last_rect: Option<[i32; 4]>,
    /// When Skyshot last asked GitHub for a newer version (seconds since 1970; 0: never), and
    /// whether it got an answer.
    pub update_checked_at: u64,
    pub update_check_ok: bool,
    /// Shortcuts for: capture area, full screen to a file, record video.
    pub hotkeys: [Hotkey; 3],
    /// The shortcut that opens the clipboard history (apart from the three above, so that
    /// settings written before it existed still read).
    pub history_hotkey: Hotkey,
    /// The shortcut of "Copy text" (the text in an area of the screen, to the clipboard).
    pub text_hotkey: Hotkey,
    /// The look: 0 dark, 1 light, 2 OLED.
    pub theme: u8,
    /// The side of the selection the toolbar was last put on by hand: 0 its own choice, 1 below,
    /// 2 above, 3 left, 4 right.
    pub bar_side: u8,
    /// The variant each drawing tool draws (the one chosen last from its row), in the
    /// toolbar's order: arrow, shape, pen, text, step, hide, focus.
    pub vars: [u8; 7],
    /// How much Skyshot has been used on this computer (kept here only, never sent).
    pub stats: Stats,
    /// The clipboard history window is pinned: it stays open, above everything.
    pub history_pinned: bool,
    /// Where the pinned history window was last put (its top-left corner on the screen).
    pub history_pos: Option<[i32; 2]>,
}

/// Counters of what was done, shown in Settings > About.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq)]
#[serde(default)]
pub struct Stats {
    /// Screenshots copied, saved (PNG or PDF) or saved as the full screen.
    pub shots: u64,
    /// Whole pages captured by scrolling.
    pub pages: u64,
    /// Recordings finished (MP4 or GIF).
    pub recordings: u64,
    /// When counting began (seconds since 1970; 0: nothing counted yet).
    pub since: u64,
}

/// What `count` adds to.
#[derive(Clone, Copy)]
pub enum Counted {
    Shot,
    Page,
    Recording,
}

/// One more screenshot, whole page or recording: called by each system where the thing is done.
pub fn count(what: Counted) {
    update(|c| {
        if c.stats.since == 0 {
            c.stats.since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        }
        match what {
            Counted::Shot => c.stats.shots += 1,
            Counted::Page => c.stats.pages += 1,
            Counted::Recording => c.stats.recordings += 1,
        }
    });
}

/// Print Screen, Shift+Print Screen, Ctrl+Print Screen.
#[cfg(windows)]
pub const DEFAULT_HOTKEYS: [Hotkey; 3] =
    [Hotkey { mods: 0, vk: 0x2C }, Hotkey { mods: 4, vk: 0x2C }, Hotkey { mods: 2, vk: 0x2C }];

/// Option+Shift+4, Option+Shift+3, Option+Shift+5: beside the system's own Cmd+Shift+3/4/5.
/// (On a Mac `mods` holds Carbon's modifier flags and `vk` a virtual key code.)
#[cfg(target_os = "macos")]
pub const DEFAULT_HOTKEYS: [Hotkey; 3] =
    [Hotkey { mods: 0x0A00, vk: 21 }, Hotkey { mods: 0x0A00, vk: 20 }, Hotkey { mods: 0x0A00, vk: 23 }];

/// The clipboard history's shortcut: Option+Shift+V on a Mac. On Windows Win+Alt+V (Win+V is
/// Windows' own history, Ctrl+Shift+V pastes plain text in many programs, and Ctrl+Alt is AltGr).
#[cfg(windows)]
pub const DEFAULT_HISTORY_HOTKEY: Hotkey = Hotkey { mods: 1 | 8, vk: 0x56 };
#[cfg(target_os = "macos")]
pub const DEFAULT_HISTORY_HOTKEY: Hotkey = Hotkey { mods: 0x0A00, vk: 9 };

/// "Copy text": Ctrl+Shift+Print Screen on Windows (beside the three Print Screen shortcuts),
/// Option+Shift+T on a Mac.
#[cfg(windows)]
pub const DEFAULT_TEXT_HOTKEY: Hotkey = Hotkey { mods: 2 | 4, vk: 0x2C };
#[cfg(target_os = "macos")]
pub const DEFAULT_TEXT_HOTKEY: Hotkey = Hotkey { mods: 0x0A00, vk: 17 };

/// All five shortcuts, in the order of the panel's actions: capture area, full screen, record
/// video, clipboard history, copy text.
pub fn hotkeys() -> [Hotkey; 5] {
    let c = get();
    [c.hotkeys[0], c.hotkeys[1], c.hotkeys[2], c.history_hotkey, c.text_hotkey]
}

/// Sets the shortcut of the panel's action `i` (as `hotkeys` counts them).
pub fn set_hotkey(i: usize, h: Hotkey) {
    update(|c| match i {
        0..=2 => c.hotkeys[i] = h,
        3 => c.history_hotkey = h,
        _ => c.text_hotkey = h,
    });
}

impl Default for Config {
    fn default() -> Self {
        Config {
            capture_cursor: false,
            toasts: true,
            keep_selection: false,
            ask_save: false,
            share_clip: true,
            share_pictures: true,
            guides: true,
            check_updates: true,
            skipped_version: String::new(),
            arrow_color: 0xff3b30,
            arrow_width: 5.0,
            shots_dir: String::new(),
            videos_dir: String::new(),
            last_rect: None,
            update_checked_at: 0,
            update_check_ok: false,
            hotkeys: DEFAULT_HOTKEYS,
            history_hotkey: DEFAULT_HISTORY_HOTKEY,
            text_hotkey: DEFAULT_TEXT_HOTKEY,
            theme: 0,
            bar_side: 0,
            vars: [0; 7],
            stats: Stats::default(),
            history_pinned: false,
            history_pos: None,
        }
    }
}

thread_local! {
    static CFG: RefCell<Config> = RefCell::new(load());
}

/// The folder of Skyshot's settings. (`SKYSHOT_CONFIG_DIR` gives a test instance its own.)
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("SKYSHOT_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    base_dir()
}

#[cfg(windows)]
fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Skyshot")
}

#[cfg(target_os = "macos")]
fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/Skyshot")
}

fn path() -> PathBuf {
    dir().join("config.json")
}

/// Writes a file whole or not at all: into a temporary file beside it, then put in its place
/// (a crash or a full disk halfway leaves the old file as it was).
pub fn write_safely(p: &std::path::Path, data: &[u8]) -> bool {
    let tmp = p.with_extension("tmp");
    let ok = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        Ok(())
    })()
    .is_ok();
    if ok && std::fs::rename(&tmp, p).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

/// True when there was no settings file when Skyshot started: a fresh install.
static FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this start is the first after a fresh install (the welcome shows then).
pub fn fresh() -> bool {
    CFG.with(|_| {});
    FRESH.load(std::sync::atomic::Ordering::Relaxed)
}

fn load() -> Config {
    if !path().exists() {
        FRESH.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn get() -> Config {
    CFG.with(|c| c.borrow().clone())
}

pub fn update(f: impl FnOnce(&mut Config)) {
    CFG.with(|c| {
        let mut c = c.borrow_mut();
        f(&mut c);
        let p = path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(&*c) {
            write_safely(&p, s.as_bytes());
        }
    })
}
