//! Settings, kept in %APPDATA%\Skyshot\config.json (on a Mac:
//! ~/Library/Application Support/Skyshot/config.json).
//!
//! Portable (Windows): with a folder named "Skyshot data" beside skyshot.exe, everything
//! Skyshot keeps is kept there instead (`portable`, `dir`): the settings, the clipboard
//! history and its pictures, the group's files, and the screenshots and recordings until
//! folders are chosen for them. Nothing is then written to this PC by itself.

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

impl Hotkey {
    /// A cleared shortcut: it takes no key (Backspace or Delete while one is being set).
    pub const NONE: Hotkey = Hotkey { mods: 0, vk: 0 };

    /// (no modifier and key 0: on a Mac key 0 is A, and a shortcut there always has a modifier)
    pub fn is_none(self) -> bool {
        self.mods == 0 && self.vk == 0
    }

    /// Whether these keys may be a global shortcut. One takes them from every program, so a
    /// key that types or moves something needs Ctrl, Alt or Win (Cmd, Control or Option on a
    /// Mac) with it; alone, or with Shift, only a key that does neither (`stands_alone`).
    pub fn may_be_global(self) -> bool {
        #[cfg(windows)]
        const HELD: u32 = 1 | 2 | 8;
        #[cfg(not(windows))]
        const HELD: u32 = 0x100 | 0x800 | 0x1000;
        self.mods & HELD != 0 || stands_alone(self.vk)
    }
}

/// A key that types nothing and moves nothing: Print Screen, Pause, Scroll Lock, F1 to F24,
/// and the keys for the browser, the sound and the programs that some keyboards have.
#[cfg(windows)]
fn stands_alone(vk: u32) -> bool {
    matches!(vk, 0x2C | 0x13 | 0x91 | 0x70..=0x87 | 0xA6..=0xB7)
}

/// The same on a Mac: F1 to F20 (by Apple's key codes, which have no order).
#[cfg(not(windows))]
fn stands_alone(vk: u32) -> bool {
    matches!(vk, 122 | 120 | 99 | 118 | 96..=98 | 100 | 101 | 109 | 103 | 111 | 105 | 107 | 113 | 106 | 64 | 79 | 80 | 90)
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
    /// A picture another computer of the group pins on this one is shown here.
    pub share_pins: bool,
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
    /// The area of the last capture that was completed (copied, saved, pinned): what "Repeat
    /// last area" takes again. Apart from `last_rect`, which is whatever was selected when
    /// the overlay closed, also when nothing was done with it.
    pub last_shot: Option<[i32; 4]>,
    /// The screen `last_shot` was taken on, as each system names it (a Mac's display id);
    /// None where the coordinates alone say it.
    pub last_shot_display: Option<u32>,
    /// When Skyshot last asked GitHub for a newer version (seconds since 1970; 0: never), and
    /// whether it got an answer.
    pub update_checked_at: u64,
    pub update_check_ok: bool,
    /// The newer version the last look found ("" when none): kept here so that it is still
    /// known after Skyshot was closed and opened again.
    pub update_available: String,
    /// The clipboard history is kept at all (on by default). Off: nothing new enters it, from
    /// this computer or the others, and its pictures are not read.
    pub history_on: bool,
    /// The share of the video bit rate selected in Capture.
    pub rec_quality: u8,
    /// Recordings (MP4) take what the computer plays (off by default).
    pub rec_sound: bool,
    /// Recordings (MP4) take the microphone (off by default).
    pub rec_mic: bool,
    /// Which microphone (Settings > Capture > Microphone, ui/mics.rs): its device id (Windows'
    /// endpoint id, the Mac's uniqueID), empty for the system's default one.
    pub rec_mic_id: String,
    /// Its name as the system gives it: the device is found again by it when its id changed (a
    /// driver installed again). Empty for the default one.
    pub rec_mic_name: String,
    /// The clipboard history is still there after Skyshot was closed and opened again
    /// (pinned entries always are).
    pub history_keep: bool,
    /// How many entries the clipboard history keeps, 1 to 100 (pinned ones apart).
    pub history_max: usize,
    /// Shortcuts for: capture area, full screen to a file, record video.
    pub hotkeys: [Hotkey; 3],
    /// The shortcut that opens the clipboard history (apart from the three above, so that
    /// settings written before it existed still read).
    pub history_hotkey: Hotkey,
    /// The shortcut of "Copy text" (the text in an area of the screen, to the clipboard).
    pub text_hotkey: Hotkey,
    /// The shortcut of "Copy all text" (every word in an area, copied at once, with no words
    /// to pick). None at first, and in files written before it.
    pub alltext_hotkey: Hotkey,
    /// The shortcut of "Freeform area" (an area drawn by hand around what is wanted).
    pub free_hotkey: Hotkey,
    /// "Repeat last area": the area chosen last time is taken again at once, and copied.
    pub repeat_hotkey: Hotkey,
    /// "Active window": the window in front is taken at once, and copied.
    pub window_hotkey: Hotkey,
    /// Single-key annotation shortcuts in fixed order:
    /// Arrow, Line, Rectangle, Ellipse, Pen, Highlighter, Text, Step, Blur, Spotlight,
    /// Eyedropper, Select, Deselect. Stored as ASCII uppercase `A..=Z`, `' '` (Space), or `0`
    /// when unassigned.
    #[serde(default = "default_tool_shortcuts")]
    pub tool_shortcuts: [u8; TOOL_SHORTCUTS],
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
    /// The clipboard history shows copied text (its "Text" pill is on).
    pub history_text: bool,
    /// The clipboard history shows screenshots (its "Pictures" pill is on). With both pills
    /// on it shows everything; one of them is always on.
    pub history_pictures: bool,
    /// The edge a freeform area is given when it is copied, saved or pinned
    /// (`output::EDGES`): 0 none, 1 a white line, 2 the line and a soft shadow.
    pub cut_edge: u8,
    /// What shows after an area is chosen (Settings > Menu): 0 the toolbar, 1 the round menu
    /// with one ring (the drawing tools in an inner band), 2 the round menu with two rings
    /// (Mark up opens the drawing tools).
    pub capture_menu: u8,
    /// From here to `countdown`: the values of the kind of menu in use (`Config::menu`). Each
    /// kind keeps its own in `menus`; these are a copy of the chosen kind's, kept so by `update`
    /// (and by `choose_menu`, which brings another kind's own back).
    ///
    /// The look of the round menu and the toolbar: 0 glass, 1 halo (hairline outlines that
    /// light up).
    pub menu_look: u8,
    /// How the far side of the round menu (and the toolbar) goes see-through: 0 not at all,
    /// 1 spotlight (it follows the pointer smoothly), 2 near only (the command pointed at and
    /// its neighbours stay solid), 3 lens (as spotlight, and far commands shrink a little).
    pub menu_focus: u8,
    /// How solid the far side stays, in per cent (30 to 95).
    pub menu_far: u8,
    /// How big the toolbar and the round menu are, in per cent of their own size (50 to 150):
    /// their buttons, rows, the colour panel and the rings, together.
    pub menu_size: u16,
    /// Names curved along the ring (under the toolbar's icons), and the shortcut in the middle.
    pub menu_labels: bool,
    pub menu_keys: bool,
    /// The most used command is under the pointer when the menu opens (places never change).
    pub menu_fav: bool,
    /// The most used commands sit nearest the pointer (the order changes, at most once a day).
    pub menu_order: bool,
    /// Graduated sizes (Settings > Menu): the commands are largest, and the tools and what
    /// opens from them are each a step smaller, in the rings and in the toolbar's row.
    pub menu_grad: bool,
    /// How a delayed capture or recording counts down (Settings > Menu): 0 big bang, 1 it
    /// follows the menu, 2 a line round the area's edge.
    pub countdown: u8,
    /// What each kind of menu has (in the order of `capture_menu`): toolbar, ring with tools,
    /// compact ring. A settings file from before has none: then every kind starts with the
    /// values that file had (`read`), so nobody's menu changes. (Missing from a file, it is
    /// read as `NO_MENUS`, which says so.)
    #[serde(default = "no_menus")]
    pub menus: [Menu; 3],
    /// How often each command of the menu was used (by name), and the order worked out from it
    /// with the day it was worked out (days since 1970).
    pub menu_uses: std::collections::BTreeMap<String, u32>,
    pub menu_ranked: Vec<String>,
    pub menu_ranked_day: u64,
    /// "Skyshot" (capture an area) in the right-click menu of the desktop and of folders (Windows;
    /// not the Store copy). The name is from when only the desktop had it.
    pub desktop_menu: bool,
    /// The custom colours used lately (picked from the screen or made on the hue ring), the
    /// newest first, each once: the palette's "Recent" row.
    pub recent_colors: Vec<u32>,
    /// The round menu was hidden by a click in its middle once, and the hint that a right-click
    /// brings it back was shown: it is shown that once and never again.
    pub ring_hint_seen: bool,
    /// The recording control was shown in a recording once (Windows could not keep it out of
    /// captures), and the note that says so was shown: that once and never again.
    pub rec_in_film_seen: bool,
    /// The backdrop used last (ui/backdrop.rs): its ground (`backdrop::NAMES`) and its margin
    /// (0 small, 1 medium, 2 large). A click on Backdrop puts this one on.
    pub backdrop: u8,
    pub backdrop_pad: u8,
    /// A window captured by a click on it while it is lit goes out with its rounded corners
    /// and a soft shadow, on nothing (Settings > Capture; off by default).
    pub window_shadow: bool,
    /// A soft shadow under arrows, lines, shapes, pens, steps and texts: 0 none (the default),
    /// 1 soft, 2 medium, 3 strong.
    #[serde(deserialize_with = "shadow_level")]
    pub mark_shadow: u8,
    /// How screenshots are saved to a file: 0 PNG, 1 JPEG, 2 Auto (JPEG for a photo-like
    /// picture, PNG for text and screens). Copied pictures are always PNG.
    pub save_format: u8,
    /// The JPEG quality, 50 to 100.
    pub jpeg_quality: u8,
    /// How saved files are named: 0 "Screenshot 7", 1 "Screenshot 2026-12-17 18.42.07", 2 the
    /// app that was in front and the date ("Chrome 2026-12-17 18.42.07").
    pub file_names: u8,
    /// Text is read with the Snipping Tool's sharper engine when it is on this PC, else with
    /// Windows' own (win/oneocr.rs; Settings > Capture; off by default; Windows only).
    pub sharper_ocr: bool,
    /// Soft sounds when a picture is taken, a countdown ticks and a recording starts or stops
    /// (`crate::sound`; off by default).
    pub sounds: bool,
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

/// The values of Settings > Appearance that each kind of menu keeps for itself (all but the
/// theme), by the names `Config` has for those in use. In the file a kind is a list of numbers
/// in this order (switches 0 or 1): one missing at its end is the usual value, one more than
/// these is passed over, so a file of a newer or older version still reads.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[cfg_attr(test, derive(PartialEq, Debug))]
#[serde(from = "Vec<u32>", into = "Vec<u32>")]
pub struct Menu {
    pub menu_look: u8,
    pub menu_focus: u8,
    pub menu_far: u8,
    pub menu_size: u16,
    pub menu_labels: bool,
    pub menu_keys: bool,
    pub menu_fav: bool,
    pub menu_order: bool,
    pub menu_grad: bool,
    pub countdown: u8,
}

impl From<Vec<u32>> for Menu {
    fn from(v: Vec<u32>) -> Menu {
        let u = MENU;
        let n = |i: usize, d: u32| v.get(i).copied().unwrap_or(d);
        let on = |i: usize, d: bool| n(i, d as u32) != 0;
        Menu {
            menu_look: n(0, u.menu_look as u32).min(1) as u8,
            menu_focus: n(1, u.menu_focus as u32).min(3) as u8,
            menu_far: n(2, u.menu_far as u32).clamp(30, 95) as u8,
            menu_size: n(3, u.menu_size as u32).clamp(50, 150) as u16,
            menu_labels: on(4, u.menu_labels),
            menu_keys: on(5, u.menu_keys),
            menu_fav: on(6, u.menu_fav),
            menu_order: on(7, u.menu_order),
            menu_grad: on(8, u.menu_grad),
            countdown: n(9, u.countdown as u32).min(2) as u8,
        }
    }
}

impl From<Menu> for Vec<u32> {
    fn from(m: Menu) -> Vec<u32> {
        vec![m.menu_look as u32, m.menu_focus as u32, m.menu_far as u32, m.menu_size as u32, m.menu_labels as u32, m.menu_keys as u32, m.menu_fav as u32, m.menu_order as u32, m.menu_grad as u32, m.countdown as u32]
    }
}

/// What `Config::menus` is read as from a file that has none (a size no menu can have).
fn no_menus() -> [Menu; 3] {
    [Menu { menu_size: 0, ..MENU }; 3]
}

/// The usual values of a kind of menu.
const MENU: Menu = Menu { menu_look: 0, menu_focus: 1, menu_far: 70, menu_size: 100, menu_labels: false, menu_keys: false, menu_fav: false, menu_order: false, menu_grad: false, countdown: 0 };

impl Config {
    /// The values of the kind of menu in use: what the toolbar, the rings, the countdown and
    /// Settings read.
    pub fn menu(&self) -> Menu {
        Menu {
            menu_look: self.menu_look,
            menu_focus: self.menu_focus,
            menu_far: self.menu_far,
            menu_size: self.menu_size,
            menu_labels: self.menu_labels,
            menu_keys: self.menu_keys,
            menu_fav: self.menu_fav,
            menu_order: self.menu_order,
            menu_grad: self.menu_grad,
            countdown: self.countdown,
        }
    }

    fn set_menu(&mut self, m: Menu) {
        self.menu_look = m.menu_look;
        self.menu_focus = m.menu_focus;
        self.menu_far = m.menu_far;
        self.menu_size = m.menu_size;
        self.menu_labels = m.menu_labels;
        self.menu_keys = m.menu_keys;
        self.menu_fav = m.menu_fav;
        self.menu_order = m.menu_order;
        self.menu_grad = m.menu_grad;
        self.countdown = m.countdown;
    }

    /// The kind of menu `k` is chosen (Settings > Appearance > Menu): the values in use stay
    /// with the kind left, and `k`'s own come back.
    pub fn choose_menu(&mut self, k: u8) {
        self.settle();
        self.capture_menu = k.min(2);
        self.set_menu(self.menus[k.min(2) as usize]);
    }

    /// The kind in use keeps the values in use (after any change of them).
    fn settle(&mut self) {
        self.rec_quality = crate::filmsize::settled(self.rec_quality);
        self.menus[self.capture_menu.min(2) as usize] = self.menu();
    }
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

/// "Freeform area": Ctrl+Alt+Print Screen on Windows (with the other Print Screen keys; Win+Alt+F
/// is Windows' own), Option+Shift+F on a Mac.
#[cfg(windows)]
pub const DEFAULT_FREE_HOTKEY: Hotkey = Hotkey { mods: 1 | 2, vk: 0x2C };
#[cfg(target_os = "macos")]
pub const DEFAULT_FREE_HOTKEY: Hotkey = Hotkey { mods: 0x0A00, vk: 3 };

/// "Repeat last area": Alt+Shift+Print Screen on Windows, Option+Shift+R on a Mac.
#[cfg(windows)]
pub const DEFAULT_REPEAT_HOTKEY: Hotkey = Hotkey { mods: 1 | 4, vk: 0x2C };
#[cfg(target_os = "macos")]
pub const DEFAULT_REPEAT_HOTKEY: Hotkey = Hotkey { mods: 0x0A00, vk: 15 };

/// "Active window": Alt+Print Screen on Windows (the system's own key for it, which copies the
/// window without a word; Skyshot's shows what was taken), Option+Shift+W on a Mac.
#[cfg(windows)]
pub const DEFAULT_WINDOW_HOTKEY: Hotkey = Hotkey { mods: 1, vk: 0x2C };
#[cfg(target_os = "macos")]
pub const DEFAULT_WINDOW_HOTKEY: Hotkey = Hotkey { mods: 0x0A00, vk: 13 };

/// How many shortcuts there are.
pub const HOTKEYS: usize = 9;

/// How many single-key annotation tool shortcuts there are (Arrow, Line, Rectangle, Ellipse, Pen,
/// Highlighter, Text, Step, Blur, Spotlight, Eyedropper, Select, Deselect).
pub const TOOL_SHORTCUTS: usize = 13;

/// Default single-key annotation tool shortcuts (`0` means unassigned).
pub const DEFAULT_TOOL_SHORTCUTS: [u8; TOOL_SHORTCUTS] = [b'A', b'L', b'R', b'O', b'P', b'M', b'T', b'N', b'B', b'H', b'I', b'V', b' '];

fn default_tool_shortcuts() -> [u8; TOOL_SHORTCUTS] {
    DEFAULT_TOOL_SHORTCUTS
}

/// Normalizes a candidate single-key annotation shortcut to `0`, `' '`, or `A..=Z`.
pub fn normalize_tool_shortcut(key: u8) -> Option<u8> {
    if key == 0 || key == b' ' {
        Some(key)
    } else if key.is_ascii_alphabetic() {
        Some(key.to_ascii_uppercase())
    } else {
        None
    }
}

/// Configured single-key annotation tool shortcuts (`A..=Z`, `' '`, or `0` for unassigned).
pub fn tool_shortcuts() -> [u8; TOOL_SHORTCUTS] {
    get().tool_shortcuts
}

/// Sets annotation tool shortcut `i`, clearing any duplicate assignment on another tool.
pub fn set_tool_shortcut(i: usize, key: u8) {
    if i >= TOOL_SHORTCUTS {
        return;
    }
    let Some(key) = normalize_tool_shortcut(key) else { return };
    update(|c| {
        if key != 0 {
            for (idx, slot) in c.tool_shortcuts.iter_mut().enumerate() {
                if idx != i && *slot == key {
                    *slot = 0;
                }
            }
        }
        c.tool_shortcuts[i] = key;
    });
}

/// Restores all single-key annotation tool shortcuts to their defaults.
pub fn reset_tool_shortcuts() {
    update(|c| c.tool_shortcuts = DEFAULT_TOOL_SHORTCUTS);
}

/// Human-readable chip label for a single-key annotation tool shortcut byte.
pub fn tool_shortcut_label(key: u8) -> String {
    match key {
        0 => "—".into(),
        b' ' => "Space".into(),
        b'A'..=b'Z' => (key as char).to_string(),
        _ => "—".into(),
    }
}

/// All the shortcuts: first those of the panel's actions, in their order (capture area, full
/// screen, freeform area, record video, copy text, copy all text, clipboard history:
/// `ui::panel::ACT_*`),
/// then repeat last area and active window. (The settings keep each under its own name, so
/// the order can change.)
pub fn hotkeys() -> [Hotkey; HOTKEYS] {
    let c = get();
    [c.hotkeys[0], c.hotkeys[1], c.free_hotkey, c.hotkeys[2], c.text_hotkey, c.alltext_hotkey, c.history_hotkey, c.repeat_hotkey, c.window_hotkey]
}

/// The shortcuts a fresh Skyshot has, in the order of `hotkeys`.
pub fn default_hotkeys() -> [Hotkey; HOTKEYS] {
    [DEFAULT_HOTKEYS[0], DEFAULT_HOTKEYS[1], DEFAULT_FREE_HOTKEY, DEFAULT_HOTKEYS[2], DEFAULT_TEXT_HOTKEY, Hotkey::NONE, DEFAULT_HISTORY_HOTKEY, DEFAULT_REPEAT_HOTKEY, DEFAULT_WINDOW_HOTKEY]
}

/// Sets every shortcut to the one a fresh Skyshot has ("Reset to defaults").
pub fn reset_hotkeys() {
    for (i, h) in default_hotkeys().into_iter().enumerate() {
        set_hotkey(i, h);
    }
}

/// Sets the shortcut of the panel's action `i` (as `hotkeys` counts them).
pub fn set_hotkey(i: usize, h: Hotkey) {
    update(|c| match i {
        0 | 1 => c.hotkeys[i] = h,
        2 => c.free_hotkey = h,
        3 => c.hotkeys[2] = h,
        4 => c.text_hotkey = h,
        5 => c.alltext_hotkey = h,
        6 => c.history_hotkey = h,
        7 => c.repeat_hotkey = h,
        _ => c.window_hotkey = h,
    });
}

/// Gives the shortcut `i` the keys `h` when they are free, and says whether it did; else it
/// keeps the ones it had. `register` takes all the shortcuts anew and names those the system
/// refused. Only this one counts: another program may hold others since the start.
pub fn change_hotkey(i: usize, h: Hotkey, register: impl Fn() -> Vec<usize>) -> bool {
    let old = hotkeys();
    // (the keys of another of Skyshot's own: of the two only the first would work)
    let own = !h.is_none() && old.iter().enumerate().any(|(j, o)| j != i && *o == h);
    if !own {
        set_hotkey(i, h);
        if !register().contains(&i) {
            return true;
        }
        set_hotkey(i, old[i]);
    }
    register();
    false
}

/// Gives every shortcut its default ("Reset to defaults"), unless another program holds one of
/// them that was not that shortcut's before: then all stay as they were (false). `register`:
/// see `change_hotkey`; those it refused at the end are given back.
pub fn reset_hotkeys_with(register: impl Fn() -> Vec<usize>) -> (bool, Vec<usize>) {
    let (old, new) = (hotkeys(), default_hotkeys());
    reset_hotkeys();
    let refused = register();
    if refused.iter().all(|i| old[*i] == new[*i]) {
        return (true, refused);
    }
    for (i, h) in old.into_iter().enumerate() {
        set_hotkey(i, h);
    }
    (false, register())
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
            share_pins: true,
            guides: true,
            check_updates: true,
            skipped_version: String::new(),
            arrow_color: 0xff3b30,
            arrow_width: 5.0,
            shots_dir: String::new(),
            videos_dir: String::new(),
            last_rect: None,
            last_shot: None,
            last_shot_display: None,
            update_checked_at: 0,
            update_check_ok: false,
            update_available: String::new(),
            history_on: true,
            rec_quality: crate::filmsize::HIGH,
            rec_sound: false,
            rec_mic: false,
            rec_mic_id: String::new(),
            rec_mic_name: String::new(),
            history_keep: true,
            history_max: crate::history::MAX_ITEMS,
            hotkeys: DEFAULT_HOTKEYS,
            history_hotkey: DEFAULT_HISTORY_HOTKEY,
            text_hotkey: DEFAULT_TEXT_HOTKEY,
            // (none at first: a shortcut of its own is chosen in Settings by whoever wants it)
            alltext_hotkey: Hotkey::NONE,
            free_hotkey: DEFAULT_FREE_HOTKEY,
            repeat_hotkey: DEFAULT_REPEAT_HOTKEY,
            window_hotkey: DEFAULT_WINDOW_HOTKEY,
            tool_shortcuts: DEFAULT_TOOL_SHORTCUTS,
            theme: 0,
            bar_side: 0,
            vars: [0; 7],
            stats: Stats::default(),
            history_pinned: false,
            history_pos: None,
            history_text: true,
            history_pictures: true,
            cut_edge: 0,
            capture_menu: 0,
            menu_look: 0,
            menu_focus: 1,
            menu_far: 70,
            menu_size: 100,
            menu_labels: false,
            menu_keys: false,
            menu_fav: false,
            menu_order: false,
            menu_grad: false,
            countdown: 0,
            menus: [MENU; 3],
            menu_uses: std::collections::BTreeMap::new(),
            menu_ranked: Vec::new(),
            menu_ranked_day: 0,
            desktop_menu: false,
            recent_colors: Vec::new(),
            ring_hint_seen: false,
            rec_in_film_seen: false,
            backdrop: 0,
            backdrop_pad: 1,
            window_shadow: false,
            mark_shadow: 0,
            save_format: 0,
            jpeg_quality: 90,
            file_names: 0,
            sharper_ocr: false,
            sounds: false,
        }
    }
}

/// A preset of Settings > Appearance: one click sets how the menu is built and looks. It never
/// touches the theme, nor the names on the ring and the shortcut in its middle.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Preset {
    pub name: &'static str,
    /// What it is, in a few words, under its name.
    pub sub: &'static str,
    pub capture_menu: u8,
    pub menu_look: u8,
    pub menu_focus: u8,
    pub menu_far: u8,
    pub menu_fav: bool,
    pub menu_order: bool,
    pub menu_size: u16,
    pub menu_grad: bool,
    pub countdown: u8,
}

/// The presets, in the order Settings shows them: Calm, Premium, Compact.
pub const PRESETS: [Preset; 3] = [
    Preset { name: "Calm", sub: "Toolbar", capture_menu: 0, menu_look: 0, menu_focus: 0, menu_far: 70, menu_fav: false, menu_order: false, menu_size: 100, menu_grad: false, countdown: 2 },
    Preset { name: "Premium", sub: "Ring with tools", capture_menu: 1, menu_look: 0, menu_focus: 1, menu_far: 60, menu_fav: true, menu_order: false, menu_size: 100, menu_grad: true, countdown: 0 },
    Preset { name: "Compact", sub: "Compact ring", capture_menu: 2, menu_look: 1, menu_focus: 2, menu_far: 50, menu_fav: true, menu_order: true, menu_size: 80, menu_grad: false, countdown: 1 },
];
/// The preset a fresh Skyshot starts with: Premium.
pub const FRESH_PRESET: usize = 1;

impl Preset {
    /// Chooses the preset's kind of menu and sets what it holds as that kind's own values; the
    /// rest of the settings (and the other kinds' values) stay as they are.
    pub fn apply(&self, c: &mut Config) {
        c.choose_menu(self.capture_menu);
        c.menu_look = self.menu_look;
        c.menu_focus = self.menu_focus;
        c.menu_far = self.menu_far;
        c.menu_fav = self.menu_fav;
        c.menu_order = self.menu_order;
        c.menu_size = self.menu_size;
        c.menu_grad = self.menu_grad;
        c.countdown = self.countdown;
        c.settle();
    }

    /// Whether the settings are this preset's. What cannot show does not count: how solid the
    /// far side stays while nothing goes see-through, and the countdown where this system has
    /// none (`ui::overlay::DELAYS`).
    pub fn matches(&self, c: &Config) -> bool {
        c.capture_menu == self.capture_menu
            && c.menu_look == self.menu_look
            && c.menu_focus == self.menu_focus
            && (self.menu_focus == 0 || c.menu_far == self.menu_far)
            && c.menu_fav == self.menu_fav
            && c.menu_order == self.menu_order
            && c.menu_size == self.menu_size
            && c.menu_grad == self.menu_grad
            && (!crate::ui::overlay::DELAYS || c.countdown == self.countdown)
    }
}

/// Which preset the settings are now, if any: None is what Settings calls "Custom".
pub fn preset_of(c: &Config) -> Option<usize> {
    PRESETS.iter().position(|p| p.matches(c))
}

/// The settings a fresh Skyshot starts with: the usual ones, with the preset of a new user.
/// (Not `Config::default`: that also fills in what an older settings file does not hold, and
/// whoever has such a file keeps the menu they had.)
pub fn fresh_config() -> Config {
    let mut c = Config::default();
    PRESETS[FRESH_PRESET].apply(&mut c);
    c
}

thread_local! {
    static CFG: RefCell<Config> = RefCell::new(load());
}

/// The folder of Skyshot's settings. (`SKYSHOT_CONFIG_DIR` gives a test instance its own.)
pub fn dir() -> PathBuf {
    // (the unit tests never touch the real settings: they get a folder of their own)
    #[cfg(test)]
    return std::env::temp_dir().join(format!("skyshot-unit-tests-{}", std::process::id()));
    #[cfg(not(test))]
    {
        dir_of(std::env::var_os("SKYSHOT_CONFIG_DIR").map(PathBuf::from), portable(), base_dir)
    }
}

/// Which folder it is: a test instance's own; else the portable copy's "Skyshot data"; else
/// the user's (`base`, asked for only then).
pub fn dir_of(test: Option<PathBuf>, portable: Option<PathBuf>, base: impl FnOnce() -> PathBuf) -> PathBuf {
    test.or(portable).unwrap_or_else(base)
}

/// The folder that makes a copy of Skyshot portable when it sits beside the program.
pub const PORTABLE_FOLDER: &str = "Skyshot data";

/// That folder beside the program `exe`, if it is there (a folder, not a file of that name).
pub fn portable_beside(exe: &std::path::Path) -> Option<PathBuf> {
    let d = exe.parent()?.join(PORTABLE_FOLDER);
    d.is_dir().then_some(d)
}

#[cfg(test)]
thread_local! {
    /// For the tests: the folder a portable copy would have (each test thread its own).
    pub static PORTABLE_MADE_UP: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// This copy is portable: its folder "Skyshot data", beside skyshot.exe. Then everything is
/// kept there, starting with Windows and the right-click entry are never switched on by
/// themselves, and nothing offers to install or remove. Only on Windows, and never for an
/// installed copy or the Store's (their folders are not theirs to write).
pub fn portable() -> Option<PathBuf> {
    #[cfg(test)]
    return PORTABLE_MADE_UP.with(|p| p.borrow().clone());
    #[cfg(all(windows, not(test)))]
    {
        static P: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
        P.get_or_init(|| {
            // (`SKYSHOT_PORTABLE=folder` in test mode: a render of how a portable copy looks)
            if let Some(d) = crate::test_env("SKYSHOT_PORTABLE") {
                return Some(PathBuf::from(d));
            }
            if crate::installed() {
                return None;
            }
            std::env::current_exe().ok().and_then(|e| portable_beside(&e))
        })
        .clone()
    }
    #[cfg(all(not(windows), not(test)))]
    None
}

/// Where a portable copy's screenshots (or recordings) go until a folder is chosen for them:
/// a folder of their own in "Skyshot data", made when first asked for. None: this copy is
/// not portable. Err (that folder): it is, and the folder cannot be made (a file of that
/// name, no right to write there); then nothing goes to Pictures or Videos instead.
pub fn portable_out(videos: bool) -> Option<Result<PathBuf, PathBuf>> {
    let d = portable()?.join(if videos { "Recordings" } else { "Screenshots" });
    Some(match std::fs::create_dir_all(&d) {
        Ok(()) => Ok(d),
        Err(_) => Err(d),
    })
}

#[cfg(all(windows, not(test)))]
fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Skyshot")
}

#[cfg(all(target_os = "macos", not(test)))]
fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/Skyshot")
}

fn path() -> PathBuf {
    dir().join("config.json")
}

/// Writes a file whole or not at all: into a temporary file beside it, then put in its place
/// (a crash or a full disk halfway leaves the old file as it was).
pub fn write_safely(p: &std::path::Path, data: &[u8]) -> bool {
    write_whole(p, data, true)
}

/// The final name may already occupy the entire directory entry.
pub(crate) fn writing_beside(path: &std::path::Path) -> PathBuf {
    path.with_file_name(format!(".skyshot-{:016x}.part", u64::from_le_bytes(crate::sync::proto::random())))
}

/// Commit a complete file. Automatic captures never replace an existing file.
pub fn write_whole(p: &std::path::Path, data: &[u8], replace: bool) -> bool {
    let tmp = writing_beside(p);
    use std::io::Write;
    // (made new: a file that already has that name is somebody else's, and is left alone,
    // also when this write is given up)
    let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) else { return false };
    let ok = f.write_all(data).and_then(|_| f.sync_all()).is_ok();
    drop(f);
    let move_into_place = || {
        if replace {
            std::fs::rename(&tmp, p).is_ok()
        } else {
            crate::rec::move_new(&tmp, p)
        }
    };
    if ok && move_into_place() {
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
    // (the unit tests run side by side, each on a thread with its own settings, but they write
    // one file: a test that began while another had, say, a round menu chosen would start with
    // it. Each starts from the usual settings.)
    #[cfg(test)]
    if true {
        return Config::default();
    }
    // (what is still on its way to the file is there first)
    wait_written(Some(std::time::Duration::from_secs(5)));
    load_from(&path())
}

/// The settings in the file `p` (see `load`).
fn load_from(p: &std::path::Path) -> Config {
    rescue(p);
    let bad = bad_of(p);
    match read_until(p, SETTINGS_MAX) {
        // (kept aside when it was last looked for, and nothing changed since: what could be read of
        // it still counts. Taken for a new user's, it shared again what someone had switched off)
        Found::Missing if bad.exists() => read_by_field(&read_limited(&bad, SETTINGS_MAX).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()).0,
        Found::Missing => {
            FRESH.store(true, std::sync::atomic::Ordering::Relaxed);
            // (a new user starts with the Premium preset)
            fresh_config()
        }
        // (nothing in it, as a power cut can leave it: nothing to keep aside in the place of what
        // may be there already)
        Found::Text(s) if s.trim().is_empty() => {
            notice(format!("The settings file was empty. Skyshot started with the usual settings{STAYS_OFF}"));
            read_by_field("").0
        }
        // (a file that is there but cannot be read, or not all of it, is kept aside, not written
        // over)
        Found::Text(s) => {
            let (c, lost) = read_by_field(&s);
            match lost {
                Some(lost) if lost.is_empty() => {}
                Some(lost) => aside(p, &format!("What could not be read of it has the usual settings{}", if lost.iter().any(|l| PRIVATE.iter().any(|(p, _)| l == p)) { STAYS_OFF } else { "." })),
                None => aside(p, &format!("Skyshot started with the usual settings{STAYS_OFF}")),
            }
            c
        }
        Found::NotText => {
            aside(p, &format!("Skyshot started with the usual settings{STAYS_OFF}"));
            read_by_field("").0
        }
        // (there, but it would not open: the usual settings for this run, and the file is
        // left as it is, to be read at the next start)
        Found::Unreadable => {
            hold(p);
            notice("Until then nothing you copy is shared with other computers or kept in the history.".into());
            read_by_field("").0
        }
    }
}

/// What the user is told where a setting of `PRIVATE` could not be read.
const STAYS_OFF: &str = ". What you copy is not shared or kept where that could not be read: turn it on again in Settings.";

/// The choices that let what is copied stay on this computer or leave it, and each at its most
/// private: so it is when the file cannot say what was chosen, until the user turns it on
/// again. (That the history is not kept after a restart would delete what is in it: it takes
/// nothing new instead.)
const PRIVATE: [(&str, fn(&mut Config)); 5] = [
    ("share_clip", |c| c.share_clip = false),
    ("share_pictures", |c| c.share_pictures = false),
    ("share_pins", |c| c.share_pins = false),
    ("history_on", |c| c.history_on = false),
    ("history_keep", |c| c.history_on = false),
];

/// What reading one of Skyshot's own files came to (`read_own`).
pub enum Found {
    /// There is no such file.
    Missing,
    Text(String),
    /// There, but not text (cut short in the middle of a letter, or not Skyshot's at all): it
    /// is set aside, as a file that is not what it should be.
    NotText,
    /// There, but it could not be read, even after a few tries: locked by a backup or a virus
    /// scanner, a OneDrive file that is not on this computer and could not be fetched. What it
    /// holds may be fine, so it is neither set aside nor written over (`hold`).
    Unreadable,
}

/// How many times a file that is there is tried before it counts as unreadable, and the rest
/// between two tries: a scanner or a backup lets go of a file within a moment.
const READ_TRIES: u32 = 5;
const READ_REST: std::time::Duration = std::time::Duration::from_millis(150);

/// Settings and device lists normally take a few KiB. Leave a much larger
/// or unreadable file in place, without adopting it or writing over it.
pub(crate) const SETTINGS_MAX: u64 = 4 * 1024 * 1024;

/// Check the open file, then limit the actual read as well. A file can
/// grow between the two. Do not reserve space from an untrusted length.
pub(crate) fn read_limited(p: &std::path::Path, limit: u64) -> std::io::Result<Vec<u8>> {
    use std::io::{ErrorKind, Read};
    let file = std::fs::File::open(p)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::with_capacity(meta.len().min(1024 * 1024) as usize);
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit { return Err(ErrorKind::InvalidData.into()); }
    Ok(bytes)
}

/// Reads one of Skyshot's own files (the settings, the history, sharing's list). A read that
/// fails is tried again for a moment: taken for a missing file, the usual values were written
/// over the real file later, pinned entries and the computer's group included.
pub fn read_own(p: &std::path::Path) -> Found {
    read_until(p, u64::MAX)
}

pub(crate) fn read_until(p: &std::path::Path, limit: u64) -> Found {
    for n in 1..=READ_TRIES {
        match read_limited(p, limit) {
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => return Found::Unreadable,
            Ok(b) => return String::from_utf8(b).map(Found::Text).unwrap_or(Found::NotText),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::Missing,
            Err(_) if n < READ_TRIES => std::thread::sleep(READ_REST),
            Err(_) => {}
        }
    }
    Found::Unreadable
}

/// The files that could not be read at this start (`Found::Unreadable`): not written in this
/// run, so that what they hold is still there at the next start.
static HELD: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// `file` could not be read: it is not written in this run (see `held`), and the user is told
/// once Skyshot is up (`take_notices`), as for a file set aside.
pub fn hold(file: &std::path::Path) {
    let Some(name) = file.file_name().map(|n| n.to_string_lossy().to_string()) else { return };
    HELD.lock().unwrap_or_else(|e| e.into_inner()).push(file.to_path_buf());
    notice(format!("{name} could not be opened (another program may be using it, or it is not downloaded yet). Skyshot goes on without it this time and leaves it as it is: changes made until the next start are not saved to it."));
}

/// For the tests: keeps a file from being opened by anyone else while the lock lives (as a
/// backup or a virus scanner may): on Windows shared with no one, elsewhere readable by no one.
#[cfg(test)]
pub fn locked(p: &std::path::Path) -> impl Drop {
    #[allow(dead_code)]
    struct Lock(Option<std::fs::File>, PathBuf);
    impl Drop for Lock {
        fn drop(&mut self) {
            self.0.take();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&self.1, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        Lock(Some(std::fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap()), p.to_path_buf())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o000)).unwrap();
        Lock(None, p.to_path_buf())
    }
}

/// Whether `file` is not to be written in this run (see `hold`).
pub fn held(file: &std::path::Path) -> bool {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|f| f == file)
}

/// The settings files that could not be read at this start and were kept aside (their names).
/// Held by the tests that set many settings at once (a preset's click) and by those whose
/// pictures depend on them, so that neither sees the other half done.
#[cfg(test)]
pub static PRESET_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What to tell the user about the files that could not be read at this start (see
/// `set_aside` and `hold`).
static NOTICES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn notice(text: String) {
    NOTICES.lock().unwrap_or_else(|e| e.into_inner()).push(text);
}

/// A file of Skyshot's own that is there but cannot be read (cut short, edited by hand, half
/// synced) is kept beside itself as "<name>.bad", an older one replaced, and the user is told
/// once Skyshot is up (`take_notices`). Without this, the next save wrote over it with the
/// usual values: every shortcut, folder, pinned entry or the computer's place in its group
/// was gone without a word.
pub fn set_aside(file: &std::path::Path) {
    aside(file, "Skyshot started with the usual settings for it.");
}

/// As `set_aside`; `then` says what is used in its place.
fn aside(file: &std::path::Path, then: &str) {
    let Some(name) = file.file_name().map(|n| n.to_string_lossy().to_string()) else { return };
    let bad = bad_of(file);
    if std::fs::rename(file, &bad).is_ok() {
        notice(format!("{name} was kept as {name}.bad. {then}"));
    }
}

/// Where a file that cannot be read is kept: "<name>.bad" beside it.
fn bad_of(file: &std::path::Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".bad");
    name.into()
}

/// What to tell the user (under "Settings could not be read") about the files that could not
/// be read since the last call: kept aside (`set_aside`) or left alone (`hold`).
pub fn take_notices() -> Vec<String> {
    std::mem::take(&mut *NOTICES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// "Shadow on marks" as written: a level 0 to 3, or the switch it was before (`true` is the
/// medium shadow it gave). Without this a file with the switch could not be read at all, and
/// was set aside with every other setting in it.
fn shadow_level<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Level {
        Switch(bool),
        Number(u64),
    }
    Ok(match <Level as serde::Deserialize>::deserialize(d)? {
        Level::Switch(on) => if on { 2 } else { 0 },
        Level::Number(n) => n.min(3) as u8,
    })
}

/// A settings file kept aside ("<name>.bad") that this version reads after all is put back in
/// its place: it was set aside by a version that could not read it (the shadow's switch in
/// the 2.6 builds of 18 Dec), and holds the user's real settings. One that still cannot be
/// read stays aside.
///
/// Only when there are no settings, or older ones than those kept aside: settings saved since
/// are the user's newer choices, and were lost to any old .bad that could be read. The
/// settings it replaces are kept beside it as "<name>.replaced".
fn rescue(file: &std::path::Path) {
    let Some(name) = file.file_name().map(|n| n.to_string_lossy().to_string()) else { return };
    let bad = bad_of(file);
    let Some(text) = read_limited(&bad, SETTINGS_MAX).ok().and_then(|b| String::from_utf8(b).ok()) else { return };
    if fields(&text).is_none_or(|(_, lost)| !lost.is_empty()) {
        return;
    }
    let changed = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified());
    match std::fs::metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Ok(_) => {
            match (changed(file), changed(&bad)) {
                (Ok(now), Ok(aside)) if now < aside => {}
                _ => return,
            }
            // Claim the backup exclusively. An existing rescue (including
            // a link to another file) keeps all three files in place.
            use std::io::Write;
            let Ok(bytes) = read_limited(file, SETTINGS_MAX) else { return };
            let backup = file.with_file_name(format!("{name}.replaced"));
            let mut options = std::fs::OpenOptions::new();
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let Ok(mut f) = options.write(true).create_new(true).open(&backup) else { return };
            if f.write_all(&bytes).and_then(|_| f.sync_all()).is_err() {
                drop(f);
                let _ = std::fs::remove_file(backup);
                return;
            }
        }
        // (there but not to be looked at: left as it is)
        Err(_) => return,
    }
    let _ = std::fs::rename(&bad, file);
}

/// The settings in a text, each by itself where they cannot be read at once, and the names of
/// those that could not be read. None: the text holds no settings at all.
fn fields(text: &str) -> Option<(Config, Vec<String>)> {
    use serde_json::{from_value, json, Value};
    // (a list would be read as settings too, as none of them: "[]" says nothing of what was chosen)
    if !text.trim_start().starts_with('{') {
        return None;
    }
    if let Ok(c) = serde_json::from_str(text) {
        return Some((c, Vec::new()));
    }
    let Ok(Value::Object(mut all)) = serde_json::from_str(text) else { return None };
    let reads = |name: &str, v: &Value| from_value::<Config>(json!({ name: v })).is_ok();
    let mut lost = Vec::new();
    all.retain(|name, v| {
        if reads(name, v) {
            return true;
        }
        lost.push(name.clone());
        // (of one that is made of several, as the counters are, the good ones stay)
        let Value::Object(parts) = v else { return false };
        parts.retain(|part, v| reads(name, &json!({ part: v })));
        !parts.is_empty() && reads(name, v)
    });
    Some((from_value(Value::Object(all)).ok()?, lost))
}

/// The settings a file's text holds, as this version uses them, and what could not be read
/// (`fields`). That has its usual value, or its private one (`PRIVATE`).
fn read_by_field(text: &str) -> (Config, Option<Vec<String>>) {
    let (read, lost) = fields(text).unzip();
    let mut c = read.unwrap_or_default();
    // (a file from before each kind of menu kept its own values: what it had is every kind's)
    if c.menus[0].menu_size == 0 {
        c.menus = [c.menu(); 3];
    }
    // (the values in use are the chosen kind's: written so, or edited by hand so)
    c.settle();
    // (Win+Alt+F, the first trial's freeform shortcut, is Windows' own: it never worked)
    #[cfg(windows)]
    if c.free_hotkey == (Hotkey { mods: 1 | 8, vk: 0x46 }) {
        c.free_hotkey = DEFAULT_FREE_HOTKEY;
    }
    for (name, off) in PRIVATE {
        if lost.as_ref().is_none_or(|l| l.iter().any(|l| l == name)) {
            off(&mut c);
        }
    }
    (c, lost)
}

/// (for the tests: the settings alone)
#[cfg(test)]
fn read(text: &str) -> Config {
    read_by_field(text).0
}

/// How many custom colours the palette remembers.
pub const RECENT_COLORS: usize = 6;

/// `c` was used: it comes first in `list`, once, and the oldest beyond `RECENT_COLORS` go.
pub fn recent_color(list: &mut Vec<u32>, c: u32) {
    let c = c & 0xffffff;
    list.retain(|x| *x & 0xffffff != c);
    list.insert(0, c);
    list.truncate(RECENT_COLORS);
}

#[inline(never)]
pub fn get() -> Config {
    CFG.with(|c| c.borrow().clone())
}

// Share the same settling and writing code among the many different edits.
#[inline(never)]
fn store_changed(c: &mut Config) {
    c.settle();
    write_soon(path(), c.clone());
}

/// Changes the settings. The change holds at once; the file is written by a thread of its
/// own (`writer`), started at once and never in the way of a frame: writing it here took 1.5
/// to 20 ms (the disk is asked to keep it), and a click's first frame waited for that.
/// Changes that come while a write is under way are written together, the newest whole.
/// Nothing is lost: what is waiting is written before Skyshot ends (`flush`, at the exit and
/// at a crash), before the file is read again, and when the Settings window closes.
pub fn update(f: impl FnOnce(&mut Config)) {
    if FAILED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        unsaved();
    }
    CFG.with(|c| {
        let mut c = c.borrow_mut();
        f(&mut c);
        store_changed(&mut c);
    });
    // (in the tests each change waits for its write, as it always did, but for the tests that
    // ask otherwise: hundreds of tests side by side, none of them waiting, kept the disk and
    // its scanner busy and slowed the timings of others)
    #[cfg(test)]
    if UPDATE_WAITS.with(|w| w.get()) {
        wait_written(None);
    }
}

#[cfg(test)]
thread_local! {
    /// For the tests: `update` waits for the file to be written (see there).
    pub static UPDATE_WAITS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Waits until every change made so far is in the file (at most a few seconds when the disk
/// does not answer), and says so when one could not be written.
pub fn flush() {
    wait_written(Some(std::time::Duration::from_secs(5)));
    if FAILED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        unsaved();
    }
}

/// The writes asked for: the newest settings waiting for each file (one, but for the tests),
/// how many writes were asked for in all and how many of them are in their files.
struct Writes {
    next: Vec<(PathBuf, Config)>,
    asked: u64,
    done: u64,
    started: bool,
}

static WRITES: std::sync::Mutex<Writes> = std::sync::Mutex::new(Writes { next: Vec::new(), asked: 0, done: 0, started: false });
/// The writer is woken by a write asked for; those who wait for it, by one done.
static WAKE: std::sync::Condvar = std::sync::Condvar::new();
static DONE: std::sync::Condvar = std::sync::Condvar::new();
/// A write failed since this was last said.
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn writes() -> std::sync::MutexGuard<'static, Writes> {
    WRITES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands `c` to the writer, in place of whatever was still waiting (it is newer).
fn write_soon(p: PathBuf, c: Config) {
    let mut w = writes();
    match w.next.iter_mut().find(|(q, _)| *q == p) {
        Some(waiting) => waiting.1 = c,
        None => w.next.push((p, c)),
    }
    w.asked += 1;
    if !w.started {
        w.started = std::thread::Builder::new().name("settings writer".into()).spawn(writer).is_ok();
        if w.started {
            at_end();
        } else {
            // (no thread to be had: written here, as it always was)
            let all = std::mem::take(&mut w.next);
            w.done = w.asked;
            drop(w);
            for (p, c) in all {
                if !write_file(&p, &c) {
                    FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
            return;
        }
    }
    drop(w);
    WAKE.notify_one();
}

/// The writer: writes the newest settings each time some are waiting.
fn writer() {
    loop {
        let (all, n) = {
            let mut w = writes();
            while w.next.is_empty() {
                w = WAKE.wait(w).unwrap_or_else(|e| e.into_inner());
            }
            (std::mem::take(&mut w.next), w.asked)
        };
        for (p, c) in all {
            if !write_file(&p, &c) {
                FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        writes().done = n;
        DONE.notify_all();
    }
}

// Only the local file inherits unfamiliar fields. They do not enter the settings sent to peers.
fn preserve(current: &mut serde_json::Value, old: serde_json::Value) {
    use serde_json::Value;
    match (current, old) {
        (Value::Object(now), Value::Object(before)) => {
            for (name, value) in before {
                // A usage counter is data, so removing a key from that map is intentional.
                if name == "menu_uses" { continue; }
                match now.get_mut(&name) {
                    Some(field) => preserve(field, value),
                    None => { now.insert(name, value); }
                }
            }
        }
        (Value::Array(now), Value::Array(before)) if now.len() == before.len() => {
            for (field, value) in now.iter_mut().zip(before) {
                preserve(field, value);
            }
        }
        _ => {}
    }
}

fn write_file(p: &std::path::Path, c: &Config) -> bool {
    // (the file could not be read at the start: written now, the usual settings would take
    // the place of the user's own; the user was told so at the start)
    if held(p) {
        return true;
    }
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut data = match serde_json::to_value(c) {
        Ok(data) => data,
        Err(_) => return false,
    };
    match read_limited(p, SETTINGS_MAX) {
        Ok(bytes) => if let Ok(old) = serde_json::from_slice(&bytes) { preserve(&mut data, old); },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // The first write after repair has the same source as load_from.
            if let Some(old) = read_limited(&bad_of(p), SETTINGS_MAX).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
                preserve(&mut data, old);
            }
        }
        Err(_) => return false,
    }
    match serde_json::to_string_pretty(&data) {
        Ok(s) => s.len() as u64 <= SETTINGS_MAX && write_safely(p, s.as_bytes()),
        Err(_) => true,
    }
}

/// Waits until every write asked for so far is done (at most `most`). True when they are.
fn wait_written(most: Option<std::time::Duration>) -> bool {
    let until = most.map(|d| std::time::Instant::now() + d);
    let mut w = writes();
    let want = w.asked;
    while w.done < want {
        match until {
            None => w = DONE.wait(w).unwrap_or_else(|e| e.into_inner()),
            Some(t) => {
                let now = std::time::Instant::now();
                if now >= t {
                    return false;
                }
                w = DONE.wait_timeout(w, t - now).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
    }
    true
}

/// Once the writer runs: what is waiting is written before the program ends, however it ends
/// (its main returns, `std::process::exit`, the system's own exit) and before a panic ends it.
fn at_end() {
    extern "C" {
        fn atexit(f: extern "C" fn()) -> std::os::raw::c_int;
    }
    extern "C" fn written() {
        wait_written(Some(std::time::Duration::from_secs(5)));
    }
    unsafe {
        atexit(written);
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        wait_written(Some(std::time::Duration::from_secs(2)));
        before(info);
    }));
}

/// The settings could not be written: said once in a run (the change holds until Skyshot
/// quits, and would be gone after that with no word).
fn unsaved() {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SAID.swap(true, std::sync::atomic::Ordering::SeqCst) {
        #[cfg(not(test))]
        crate::notify("Settings could not be saved", "Skyshot could not write its settings file. Your changes last until it quits.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_settings_keeps_unrecognised_fields_at_each_level() {
        let dir = folder("keep-fields");
        let file = dir.join("config.json");
        let mut data = serde_json::to_value(Config::default()).unwrap();
        data["extra"] = serde_json::json!({"words": ["ž", null], "number": 5});
        data["stats"]["extra"] = serde_json::json!(77);
        std::fs::write(&file, data.to_string()).unwrap();
        let mut current = load_from(&file);
        current.ask_save = true;
        assert!(write_file(&file, &current));
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["ask_save"], true);
        assert_eq!(saved["extra"], data["extra"]);
        assert_eq!(saved["stats"]["extra"], 77);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_presets_are_what_the_owner_decided() {
        let [calm, premium, compact] = PRESETS;
        assert_eq!((calm.name, premium.name, compact.name), ("Calm", "Premium", "Compact"));
        // Premium: ring with tools, Glass, Spotlight, 60 %, favourite, not most used, 100 %,
        // graduated, Big bang.
        assert_eq!((premium.capture_menu, premium.menu_look, premium.menu_focus, premium.menu_far), (1, 0, 1, 60));
        assert_eq!((premium.menu_fav, premium.menu_order, premium.menu_size, premium.menu_grad, premium.countdown), (true, false, 100, true, 0));
        // Calm: toolbar, Glass, nothing fades, neither switch, 100 %, not graduated, Edge line.
        assert_eq!((calm.capture_menu, calm.menu_look, calm.menu_focus), (0, 0, 0));
        assert_eq!((calm.menu_fav, calm.menu_order, calm.menu_size, calm.menu_grad, calm.countdown), (false, false, 100, false, 2));
        // Compact: compact ring, Halo, near only, 50 %, both switches, 80 %, Follows the menu.
        assert_eq!((compact.capture_menu, compact.menu_look, compact.menu_focus, compact.menu_far), (2, 1, 2, 50));
        assert_eq!((compact.menu_fav, compact.menu_order, compact.menu_size, compact.menu_grad, compact.countdown), (true, true, 80, false, 1));
        assert_eq!(crate::ui::overlay::count::STYLES, ["Big bang", "Follows the menu", "Edge line"]);
    }

    #[test]
    fn a_preset_sets_the_menu_and_never_the_theme() {
        for theme in 0..3u8 {
            for (i, p) in PRESETS.iter().enumerate() {
                let mut c = Config { theme, menu_labels: true, menu_keys: true, arrow_width: 9.0, ..Config::default() };
                c.menus = [c.menu(); 3];
                p.apply(&mut c);
                assert_eq!(preset_of(&c), Some(i));
                // (the theme, the names and the shortcut in the middle, and all else stay)
                assert_eq!((c.theme, c.menu_labels, c.menu_keys, c.arrow_width), (theme, true, true, 9.0));
                let mut rest = c.clone();
                let q = PRESETS[(i + 1) % 3];
                q.apply(&mut rest);
                p.apply(&mut rest);
                // (the other preset's kind keeps what it set: that is its own; all else is as
                // one click on `p` left it)
                assert_eq!(rest.menus[q.capture_menu as usize], { let mut m = c.clone(); q.apply(&mut m); m.menu() });
                rest.menus[q.capture_menu as usize] = c.menus[q.capture_menu as usize];
                assert_eq!(serde_json::to_string(&rest).unwrap(), serde_json::to_string(&c).unwrap());
            }
        }
    }

    /// Each kind of menu keeps its own look, size, countdown and switches (all of Settings >
    /// Appearance but the theme): choosing a kind brings its own back.
    #[test]
    fn each_kind_of_menu_keeps_its_own_values() {
        let mut c = Config { theme: 2, ..Config::default() };
        // (each kind made different by hand, as Settings does: choose it, then change it)
        let mine = |k: u8| Menu { menu_look: k % 2, menu_focus: k + 1, menu_far: 50 + k, menu_size: 60 + 20 * k as u16, menu_labels: k == 1, menu_keys: k == 2, menu_fav: k != 1, menu_order: k == 0, menu_grad: k == 2, countdown: 2 - k };
        for k in 0..3u8 {
            c.choose_menu(k);
            c.set_menu(mine(k));
            c.settle();
        }
        for k in [1u8, 0, 2, 2, 0, 1] {
            c.choose_menu(k);
            assert_eq!((c.capture_menu, c.menu(), c.theme), (k, mine(k), 2), "kind {k}");
        }
        // (a change touches the kind chosen, and no other)
        c.choose_menu(0);
        c.menu_size = 145;
        c.settle();
        assert_eq!(c.menus[0].menu_size, 145);
        assert_eq!((c.menus[1], c.menus[2]), (mine(1), mine(2)));
        // (and a choice that is the kind in use changes nothing)
        c.choose_menu(0);
        assert_eq!(c.menu_size, 145);
    }

    /// The settings themselves: a change through `update` goes to the kind chosen, and a click
    /// on Settings' Menu row brings each kind's own back (with the theme one for all).
    #[test]
    fn a_change_through_update_is_the_chosen_kinds_own() {
        let _one = PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = get();
        update(|c| c.choose_menu(1));
        update(|c| (c.menu_look, c.menu_size, c.countdown, c.menu_labels) = (1, 130, 2, true));
        update(|c| c.choose_menu(2));
        update(|c| (c.menu_focus, c.menu_grad, c.theme) = (3, true, 1));
        let (one, two) = (get().menus[1], get().menus[2]);
        assert_eq!((one.menu_look, one.menu_size, one.countdown, one.menu_labels, one.menu_focus, one.menu_grad), (1, 130, 2, true, 1, false));
        assert_eq!((two.menu_look, two.menu_size, two.countdown, two.menu_labels, two.menu_focus, two.menu_grad), (0, 100, 0, false, 3, true));
        assert_eq!(get().menus[0], MENU, "the toolbar was never touched");
        update(|c| c.choose_menu(1));
        assert_eq!((get().menu(), get().theme), (one, 1));
        // (what the toolbar and the rings read, and the countdown: the chosen kind's)
        let l = crate::ui::overlay::radial::look();
        assert_eq!((l.halo, l.focus, l.labels, l.grad, l.size), (true, 1, true, false, crate::ui::overlay::radial::size_of(130)));
        assert_eq!(crate::ui::overlay::count::style(), crate::ui::overlay::count::Style::Edge);
        update(|c| c.choose_menu(2));
        let l = crate::ui::overlay::radial::look();
        assert_eq!((l.halo, l.focus, l.labels, l.grad, l.size), (false, 3, false, true, 1.0));
        // (written per kind, and read back so; the file itself is shared by tests side by side)
        let back = read(&serde_json::to_string(&get()).unwrap());
        assert_eq!((back.capture_menu, back.menus, back.menu()), (2, get().menus, two));
        update(|c| *c = before.clone());
    }

    /// A settings file from before: what it had is every kind's, so nobody's menu changes.
    #[test]
    fn an_old_file_gives_every_kind_what_it_had() {
        let old = read(r#"{"theme":1,"capture_menu":2,"menu_look":1,"menu_focus":3,"menu_far":40,"menu_size":120,"menu_labels":true,"menu_keys":true,"menu_fav":true,"menu_order":true,"menu_grad":true,"countdown":1}"#);
        let had = Menu { menu_look: 1, menu_focus: 3, menu_far: 40, menu_size: 120, menu_labels: true, menu_keys: true, menu_fav: true, menu_order: true, menu_grad: true, countdown: 1 };
        assert_eq!((old.capture_menu, old.theme, old.menu(), old.menus), (2, 1, had, [had; 3]));
        // (so each kind, chosen, looks as before)
        for k in 0..3 {
            let mut c = old.clone();
            c.choose_menu(k);
            assert_eq!(c.menu(), had);
        }
        // (an older file without these values at all: the usual ones, for every kind)
        let older = read(r#"{"toasts":false}"#);
        assert_eq!((older.menu(), older.menus), (MENU, [MENU; 3]));
        assert_eq!(Config::default().menu(), MENU);
        // (a file of this version keeps each kind's own; the values in use are the chosen kind's)
        let mut c = old.clone();
        c.choose_menu(0);
        c.menu_size = 70;
        c.settle();
        let again = read(&serde_json::to_string(&c).unwrap());
        assert_eq!((again.capture_menu, again.menus[0].menu_size, again.menus[2], again.menu_size), (0, 70, had, 70));
        // (a kind's list cut short gets the usual values for the rest; a longer one, of a newer
        // version, is read as far as this one knows it; what cannot be is kept in bounds)
        let odd = read(r#"{"capture_menu":0,"menu_look":1,"menus":[[0,3],[1,2,50,120,1,1,1,1,1,2,9,9],[7,9,0,999,5,0,0,0,0,7]]}"#);
        let short: Menu = serde_json::from_str("[1,3]").unwrap();
        assert_eq!(short, Menu { menu_look: 1, menu_focus: 3, ..MENU });
        assert_eq!(odd.menus[1], Menu { menu_look: 1, menu_focus: 2, menu_far: 50, menu_size: 120, menu_labels: true, menu_keys: true, menu_fav: true, menu_order: true, menu_grad: true, countdown: 2 });
        assert_eq!(odd.menus[2], Menu { menu_look: 1, menu_focus: 3, menu_far: 30, menu_size: 150, menu_labels: true, countdown: 2, ..MENU });
        assert_eq!((odd.menus[0], odd.menu()), (Menu { menu_look: 1, ..MENU }, Menu { menu_look: 1, ..MENU }), "the kind in use has the values in use");
    }

    /// A preset chooses its kind of menu and sets that kind's values; the others keep theirs,
    /// and "Custom" is judged by the chosen kind's.
    #[test]
    fn a_preset_sets_its_kind_and_leaves_the_others() {
        let mut c = Config::default();
        c.choose_menu(1);
        c.menu_size = 140;
        c.settle();
        let ring = c.menus[1];
        PRESETS[2].apply(&mut c);
        assert_eq!((c.capture_menu, preset_of(&c)), (2, Some(2)));
        assert_eq!((c.menus[1], c.menus[0]), (ring, MENU), "the other kinds keep their own");
        assert_eq!((c.menus[2].menu_size, c.menus[2].menu_look, c.menus[2].countdown), (80, 1, 1));
        // (back on the ring with tools: its own values, which are no preset)
        c.choose_menu(1);
        assert_eq!((c.menu(), preset_of(&c)), (ring, None));
        PRESETS[0].apply(&mut c);
        assert_eq!((c.capture_menu, preset_of(&c), c.menus[1]), (0, Some(0), ring));
        // (Compact again: still Compact, as its kind kept it)
        c.choose_menu(2);
        assert_eq!(preset_of(&c), Some(2));
    }

    #[test]
    fn anything_changed_by_hand_is_custom_and_changed_back_is_the_preset_again() {
        for (i, p) in PRESETS.iter().enumerate() {
            let mut c = Config::default();
            p.apply(&mut c);
            let changes: [fn(&mut Config); 8] = [
                |c| c.capture_menu = (c.capture_menu + 1) % 3,
                |c| c.menu_look = 1 - c.menu_look,
                |c| c.menu_focus = if c.menu_focus == 3 { 1 } else { 3 },
                |c| c.menu_fav = !c.menu_fav,
                |c| c.menu_order = !c.menu_order,
                |c| c.menu_size += 5,
                |c| c.menu_grad = !c.menu_grad,
                |c| c.countdown = (c.countdown + 1) % 3,
            ];
            for (k, change) in changes.iter().enumerate() {
                let mut d = c.clone();
                change(&mut d);
                // (the countdown counts only where there is one)
                let counts = k != 7 || crate::ui::overlay::DELAYS;
                assert_eq!(preset_of(&d).is_none(), counts, "preset {i}, change {k}");
            }
            // (how solid the far side stays counts while something goes see-through)
            let mut d = c.clone();
            d.menu_far = 90;
            assert_eq!(preset_of(&d), if p.menu_focus == 0 { Some(i) } else { None });
            // (what no preset holds changes nothing)
            let mut d = c.clone();
            (d.theme, d.menu_labels, d.menu_keys, d.toasts) = (2, true, true, false);
            assert_eq!(preset_of(&d), Some(i));
        }
    }

    #[test]
    fn a_new_user_starts_with_premium_and_an_old_file_keeps_what_it_had() {
        let fresh = fresh_config();
        assert_eq!(preset_of(&fresh), Some(FRESH_PRESET));
        assert_eq!(PRESETS[FRESH_PRESET].name, "Premium");
        assert_eq!(fresh.theme, Config::default().theme);
        // (a settings file of 2.4, which holds no graduated sizes and no countdown: the menu
        // it had, and for what it does not hold the usual values, not Premium's)
        let old = read(r#"{"capture_menu":0,"menu_look":0,"menu_focus":1,"menu_far":70,"menu_size":100}"#);
        assert_eq!((old.capture_menu, old.menu_focus, old.menu_far, old.menu_grad, old.menu_fav, old.countdown), (0, 1, 70, false, false, 0));
        assert_eq!(preset_of(&old), None, "an old file with the usual settings is Custom");
        // (and one whose settings are a preset's says so)
        let mut c = Config::default();
        PRESETS[0].apply(&mut c);
        let calm = read(&serde_json::to_string(&c).unwrap());
        assert_eq!(preset_of(&calm), Some(0));
    }

    #[test]
    fn a_damaged_setting_keeps_the_other_local_fields_after_repair() {
        let p = folder("preserve after repair").join("config.json");
        std::fs::write(&p, br#"{"history_max":"bad","extra":{"mode":17}}"#).unwrap();
        let c = load_from(&p);
        assert!(write_file(&p, &c));
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert!(saved["history_max"].is_number());
        assert_eq!(saved["extra"]["mode"], 17);
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("skyshot-write-tests-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_folder_named_skyshot_data_beside_the_program_makes_it_portable() {
        let d = folder("portable");
        let exe = d.join("skyshot.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        // (no such folder: an ordinary copy, with the user's own settings folder)
        assert_eq!(portable_beside(&exe), None);
        let user = d.join("AppData").join("Skyshot");
        assert_eq!(dir_of(None, portable_beside(&exe), || user.clone()), user);
        // (a file of that name is not the folder)
        std::fs::write(d.join(PORTABLE_FOLDER), b"").unwrap();
        assert_eq!(portable_beside(&exe), None);
        std::fs::remove_file(d.join(PORTABLE_FOLDER)).unwrap();
        // (the folder: everything is kept in it, and the user's folder is not even asked for)
        std::fs::create_dir(d.join(PORTABLE_FOLDER)).unwrap();
        let data = d.join("Skyshot data");
        assert_eq!(portable_beside(&exe), Some(data.clone()));
        assert_eq!(dir_of(None, portable_beside(&exe), || panic!("the user's folder was asked for")), data);
        // (a test instance keeps its own folder even so)
        let test = d.join("test");
        assert_eq!(dir_of(Some(test.clone()), Some(data.clone()), || panic!()), test);
        // (the folder of another program beside it does not count)
        assert_eq!(portable_beside(&d.join("elsewhere").join("skyshot.exe")), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Everything Skyshot keeps is in `dir()`, so that a portable copy keeps it in its folder:
    /// no other part of the program asks Windows for the user's own folders, but the ones
    /// named here, which are not for what a portable copy keeps.
    #[test]
    fn nothing_is_kept_outside_the_settings_folder() {
        // (file, the name of the folder asked for, why it may)
        let may = [
            ("config.rs", "APPDATA", "the settings folder of a copy that is not portable"),
            ("win/setup.rs", "ProgramFiles", "where the installer puts the program"),
            ("win/setup.rs", "LOCALAPPDATA", "where versions before 1.0 installed themselves"),
            ("win/oneocr.rs", "LOCALAPPDATA", "the copy of the Snipping Tool's text recognition (a portable copy's is in its folder)"),
            ("win/setup.rs", "ProgramData", "the Start menu entry of an installed copy"),
            ("win/setup.rs", "APPDATA", "an older Start menu entry, and the settings an uninstall removes"),
            ("win/files.rs", "USERPROFILE", "Pictures and Videos, where a copy that is not portable saves"),
        ];
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        let mut dirs = vec![src.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    // (the Mac half has no portable copy)
                    if p.file_name().map(|n| n != "mac").unwrap_or(true) {
                        dirs.push(p);
                    }
                } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                    files.push(p);
                }
            }
        }
        assert!(files.len() > 40);
        for f in files {
            let name = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&f).unwrap();
            for folder in ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "ProgramData", "ProgramFiles", "HOMEPATH", "PUBLIC"] {
                // (as a name in quotes: what is asked of the environment; and not this list)
                let asked = text.lines().filter(|l| l.contains(&format!("\"{folder}\"")) && !l.contains("\"the ") && !l.trim_start().starts_with("(\"") && !l.contains("for folder in")).count();
                assert!(asked == 0 || may.iter().any(|(file, fo, _)| *file == name && *fo == folder), "{name} asks for %{folder}%: what it keeps there would not travel with a portable copy");
            }
        }
        // (and the settings folder is where the files of each part are: the settings here,
        // the rest by `dir()` in history.rs, sync/mod.rs and win/secret.rs)
        assert_eq!(path(), dir().join("config.json"));
        for (file, needs) in [("history.rs", "crate::config::dir().join(\"history"), ("sync/mod.rs", "crate::config::dir().join(\"sync.json\")"), ("win/secret.rs", "crate::config::dir().join(\"group.key\")")] {
            assert!(std::fs::read_to_string(src.join(file)).unwrap().contains(needs), "{file}");
        }
    }

    #[test]
    fn a_portable_copy_keeps_its_screenshots_and_recordings_in_its_folder() {
        assert_eq!((portable(), portable_out(false)), (None, None));
        let d = folder("portable-out");
        let data = d.join(PORTABLE_FOLDER);
        std::fs::create_dir(&data).unwrap();
        PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = Some(data.clone()));
        assert_eq!(portable_out(false), Some(Ok(data.join("Screenshots"))));
        assert_eq!(portable_out(true), Some(Ok(data.join("Recordings"))));
        assert!(data.join("Screenshots").is_dir() && data.join("Recordings").is_dir());
        // (where screenshots go: there, until a folder is chosen)
        assert_eq!(crate::output::pictures_dir(), data.join("Screenshots"));
        assert_eq!(crate::output::videos_dir(), data.join("Recordings"));
        PORTABLE_MADE_UP.with(|p| *p.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_is_written_whole() {
        let d = folder("whole");
        assert!(write_safely(&d.join("picture.png"), b"picture"));
        assert_eq!(std::fs::read(d.join("picture.png")).unwrap(), b"picture");
    }

    #[test]
    fn writing_a_file_leaves_nothing_else_behind() {
        let d = folder("clean");
        write_safely(&d.join("picture.png"), b"picture");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }

    #[test]
    fn writing_a_file_does_not_touch_a_tmp_file_of_the_same_name() {
        // (it used to write "picture.tmp" and take it away again: somebody's file was gone)
        let d = folder("tmp");
        std::fs::write(d.join("picture.tmp"), b"somebody's").unwrap();
        assert!(write_safely(&d.join("picture.png"), b"picture"));
        assert_eq!(std::fs::read(d.join("picture.tmp")).unwrap(), b"somebody's");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
    }

    #[test]
    fn writing_over_a_file_replaces_it() {
        let d = folder("over");
        write_safely(&d.join("settings.json"), b"old");
        assert!(write_safely(&d.join("settings.json"), b"new"));
        assert_eq!(std::fs::read(d.join("settings.json")).unwrap(), b"new");
    }

    #[test]
    fn a_file_that_cannot_be_written_says_so_and_leaves_nothing() {
        let d = folder("missing");
        assert!(!write_safely(&d.join("no-such-folder").join("picture.png"), b"picture"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    }

    #[test]
    fn a_file_without_an_extension_is_written_too() {
        let d = folder("plain");
        assert!(write_safely(&d.join("notes"), b"x"));
        assert_eq!(std::fs::read(d.join("notes")).unwrap(), b"x");
    }

    #[test]
    fn the_first_settings_are_the_usual_ones() {
        let c = Config::default();
        assert_eq!(c.vars, [0; 7]);
        assert_eq!(c.bar_side, 0);
        assert!(serde_json::to_string(&c).unwrap().contains("\"vars\""));
    }

    #[test]
    fn a_recent_colour_comes_first_once_and_the_seventh_goes() {
        let mut v = Vec::new();
        for c in [0x111111, 0x222222, 0x333333, 0x222222] {
            recent_color(&mut v, c);
        }
        assert_eq!(v, [0x222222, 0x333333, 0x111111], "used again, a colour moves to the front and is not there twice");
        for c in 1..=7u32 {
            recent_color(&mut v, 0xab0000 + c);
        }
        assert_eq!(v.len(), RECENT_COLORS);
        assert_eq!(v[0], 0xab0007);
        assert!(!v.contains(&0xab0001), "the oldest was not let go");
        // (old settings have no such list, and the list is written)
        let c: Config = serde_json::from_str("{\"toasts\":false}").expect("old settings");
        assert!(c.recent_colors.is_empty());
        assert!(serde_json::to_string(&Config::default()).unwrap().contains("\"recent_colors\""));
    }

    /// The chosen microphone is kept by its id and its name, and read back as it was; settings
    /// from before there was a choice (no id, or no name) take the system's default one, or
    /// the device by its id alone.
    #[test]
    fn the_chosen_microphone_is_kept_and_old_settings_take_the_default() {
        let mut c = Config::default();
        assert!(c.rec_mic_id.is_empty() && c.rec_mic_name.is_empty());
        (c.rec_mic_id, c.rec_mic_name) = ("{0.0.1.00000000}.{fake-1}".into(), "CABLE Output (Pretend Virtual Cable)".into());
        let back = read(&serde_json::to_string(&c).unwrap());
        assert_eq!((back.rec_mic_id.as_str(), back.rec_mic_name.as_str()), ("{0.0.1.00000000}.{fake-1}", "CABLE Output (Pretend Virtual Cable)"));
        let old = read("{\"rec_mic\":true}");
        assert!(old.rec_mic && old.rec_mic_id.is_empty() && old.rec_mic_name.is_empty());
        assert!(!crate::ui::mics::chosen(&old.rec_mic_id, &old.rec_mic_name), "no field: the default one");
        let by_id = read("{\"rec_mic_id\":\"{0.0.1.00000000}.{fake-2}\"}");
        assert_eq!((by_id.rec_mic_id.as_str(), by_id.rec_mic_name.as_str()), ("{0.0.1.00000000}.{fake-2}", ""));
    }

    /// The usual settings with every choice of `PRIVATE` at its most private.
    fn private() -> Config {
        Config { share_clip: false, share_pictures: false, share_pins: false, history_on: false, ..Config::default() }
    }

    fn json(c: &Config) -> serde_json::Value {
        serde_json::to_value(c).unwrap()
    }

    #[test]
    fn settings_that_are_not_settings_give_the_usual_ones() {
        // (what `load` does with a file that is damaged: every setting is the usual one, and
        // nothing that is copied is shared or kept)
        for text in ["", "{", "[]", "null", "42", "\"x\"", "[1]", "{\"toasts\":false,\"share_clip\":fal", "\u{0}\u{1}"] {
            assert_eq!(json(&read(text)), json(&private()), "{text:?}");
        }
        // (one that is broken is as one that is not there)
        assert_eq!(json(&read("{}")), json(&Config::default()));
        for text in ["{\"vars\":\"x\"}", "{\"toasts\":\"yes\"}"] {
            assert_eq!(json(&read(text)), json(&read("{\"toasts\":true}")), "{text:?}");
        }
        // (a setting this version does not know is passed over, and the rest is read)
        let c = read("{\"no_such_setting\":5,\"toasts\":false}");
        assert!(!c.toasts);
        assert_eq!(c.vars, [0; 7]);
    }

    /// Every setting there is, each with a value of a wrong kind in turn: it alone has its usual
    /// value (or its private one), all the others stay as the user chose them.
    #[test]
    fn a_broken_setting_takes_no_other_with_it() {
        // (a file in which nothing is as usual, as far as that can be made up)
        let usual = json(&Config::default());
        let mut chosen = usual.clone();
        for v in chosen.as_object_mut().unwrap().values_mut() {
            if let Some(b) = v.as_bool() {
                *v = (!b).into();
            }
        }
        chosen["history_max"] = 77.into();
        chosen["shots_dir"] = "D:/Pictures".into();
        chosen["stats"]["shots"] = 300.into();
        let chosen = json(&read(&chosen.to_string()));
        let all = chosen.as_object().unwrap();
        assert!(all.len() > 60, "{}", all.len());
        let mut off = Vec::new();
        for name in all.keys() {
            for wrong in [serde_json::json!({"no": ["such", 1]}), serde_json::json!("\u{1}no"), serde_json::json!(-1.5), serde_json::json!([[[]]]), serde_json::Value::Null] {
                let mut text = chosen.clone();
                text[name] = wrong.clone();
                if serde_json::from_value::<Config>(text.clone()).is_ok() {
                    // (a kind this setting takes)
                    continue;
                }
                let (got, lost) = read_by_field(&text.to_string());
                assert_eq!(lost, Some(vec![name.clone()]), "{wrong}");
                let mut want = chosen.clone();
                want[name] = usual[name].clone();
                let got = json(&got);
                for (n, v) in all.keys().map(|n| (n, &got[n])) {
                    let made_from_it = matches!((name.as_str(), n.as_str()), ("menus", _) | (_, "menus")) && n.starts_with("menu");
                    let private = PRIVATE.iter().any(|(p, _)| p == name) && ["share_clip", "share_pictures", "share_pins", "history_on"].contains(&n.as_str()) && (n == name || name == "history_keep" && n == "history_on");
                    if private {
                        assert_eq!(v, false, "{n} is on, with {name} as {wrong}");
                        off.push(name.clone());
                    } else {
                        assert!(*v == want[n] || made_from_it, "{n} is {v}, not {}, with {name} as {wrong}", want[n]);
                    }
                }
            }
        }
        off.dedup();
        off.sort();
        let mut names = PRIVATE.map(|(p, _)| p);
        names.sort();
        assert_eq!(off, names);
        // (a setting of sharing or of the history that is made later is one of them, or is known
        // to be none)
        for name in all.keys().filter(|n| (n.starts_with("share") || n.starts_with("history")) && usual[*n].is_boolean()) {
            assert!(names.contains(&name.as_str()) || ["history_pinned", "history_text", "history_pictures"].contains(&name.as_str()), "{name}: does it let what is copied stay or leave? Then PRIVATE has it");
        }
        // (of the counters, only what is broken in them)
        let mut text = chosen.clone();
        text["stats"]["pages"] = "x".into();
        let (got, lost) = read_by_field(&text.to_string());
        assert_eq!((got.stats.shots, got.history_max, lost), (300, 77, Some(vec!["stats".to_string()])));
    }

    /// Sharing switched off stays off through a broken file: at that start, at the next ones, and
    /// when the file cannot even be opened. Only who never had one is a new user.
    #[test]
    fn sharing_that_was_switched_off_stays_off_whatever_becomes_of_the_file() {
        let d = folder("private");
        let f = d.join("config.json");
        let shares = |c: &Config| [c.share_clip, c.share_pictures, c.share_pins, c.history_on];
        assert_eq!(shares(&load_from(&f)), [true; 4], "a new user");
        for (text, max) in [(r#"{"share_clip": false, "share_pictures": false, "share_pins": false, "history_on": false, "history_max": 9, "capture_menu": "x"}"#, 9), ("{\"share_clip\": fal", 50), ("", 50)] {
            std::fs::write(&f, text).unwrap();
            for start in 0..3 {
                let c = load_from(&f);
                assert_eq!((shares(&c), c.history_max), ([false; 4], max), "{text}, start {start}");
            }
            // (an empty one takes no other's place)
            let kept = if text.is_empty() { "{\"share_clip\": fal" } else { text };
            assert_eq!(std::fs::read_to_string(d.join("config.json.bad")).unwrap(), kept);
        }
        // (what is kept is kept: a history that takes nothing in loses nothing)
        std::fs::write(&f, r#"{"history_keep": 3}"#).unwrap();
        let c = load_from(&f);
        assert_eq!((shares(&c), c.history_keep), ([true, true, true, false], true));
        // (turned on again, it stays on)
        assert!(write_file(&f, &Config { history_on: true, ..c }));
        assert_eq!(shares(&load_from(&f)), [true; 4]);
        std::fs::write(&f, r#"{"share_clip": false}"#).unwrap();
        let lock = locked(&f);
        assert_eq!(shares(&load_from(&f)), [false; 4]);
        drop(lock);
    }

    /// A change holds at once and is in its file soon after, the newest of a burst whole; one
    /// file's waiting write never takes another file's place.
    #[test]
    fn a_change_is_written_soon_and_the_newest_wins() {
        let d = folder("soon");
        let (a, b) = (d.join("a.json"), d.join("b.json"));
        for i in 0..40u32 {
            write_soon(a.clone(), Config { history_max: i as usize, ..Config::default() });
            write_soon(b.clone(), Config { menu_far: i as u8, ..Config::default() });
        }
        assert!(wait_written(Some(std::time::Duration::from_secs(10))));
        assert_eq!(read(&std::fs::read_to_string(&a).unwrap()).history_max, 39);
        assert_eq!(read(&std::fs::read_to_string(&b).unwrap()).menu_far, 39);
        // (and nothing but the two files is left behind)
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        // (the settings themselves: changed in memory at once, in their file after a flush.
        // The tests side by side share that one file, and another's write can come between
        // this change and the look at it: then it is tried again, a few times)
        let ok = (0..10).any(|_| {
            UPDATE_WAITS.with(|w| w.set(false));
            update(|c| c.skipped_version = "soon".into());
            UPDATE_WAITS.with(|w| w.set(true));
            let now = get().skipped_version == "soon";
            flush();
            now && std::fs::read_to_string(path()).map(|t| t.contains("\"soon\"")).unwrap_or(false)
        });
        assert!(ok, "a change is in memory at once and in its file after a flush");
    }

    /// The shadow written as the switch it was is read as a level, and a file set aside for
    /// it is put back with everything in it; one that still cannot be read stays aside.
    #[test]
    fn a_file_with_the_old_shadow_switch_is_read_and_put_back() {
        assert_eq!(read(r#"{"mark_shadow": true}"#).mark_shadow, 2);
        assert_eq!(read(r#"{"mark_shadow": false}"#).mark_shadow, 0);
        assert_eq!(read(r#"{"mark_shadow": 9}"#).mark_shadow, 3);
        assert_eq!(read(r#"{"mark_shadow": 1, "history_max": 7}"#).history_max, 7);
        let d = folder("rescue");
        let f = d.join("config.json");
        std::fs::write(&f, "{}").unwrap();
        std::fs::write(d.join("config.json.bad"), r#"{"mark_shadow": true, "history_max": 7}"#).unwrap();
        // (the usual settings written after the file was set aside... an hour before that:
        // only settings older than those kept aside are replaced)
        aged(&f, 3600);
        rescue(&f);
        assert!(!d.join("config.json.bad").exists());
        assert_eq!(read(&std::fs::read_to_string(&f).unwrap()).history_max, 7);
        std::fs::write(d.join("config.json.bad"), "{ cut sho").unwrap();
        rescue(&f);
        assert!(d.join("config.json.bad").exists());
        assert_eq!(read(&std::fs::read_to_string(&f).unwrap()).history_max, 7);
    }

    /// Makes a file look as if it was last written `secs` seconds ago.
    fn aged(p: &std::path::Path, secs: u64) {
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
        std::fs::File::options().write(true).open(p).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn the_quality_of_a_recording_is_kept() {
        for quality in 0..crate::filmsize::QUALITIES.len() as u8 {
            let c = Config { rec_quality: quality, ..Config::default() };
            assert_eq!(read(&serde_json::to_string(&c).unwrap()).rec_quality, quality);
        }
        for old in ["{\"rec_mic\":true}", "{\"rec_quality\":3}", "{\"rec_quality\":\"best\"}"] {
            assert_eq!(read(old).rec_quality, crate::filmsize::HIGH, "{old}");
        }
    }

    #[test]
    fn a_quality_change_is_settled_before_it_is_saved() {
        let _one = PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = get();
        update(|c| c.rec_quality = 2);
        assert_eq!(get().rec_quality, 2);
        update(|c| c.rec_quality = u8::MAX);
        let after = get().rec_quality;
        update(|c| *c = before);
        assert_eq!(after, crate::filmsize::HIGH);
    }

    #[test]
    fn oversized_settings_are_left_alone_without_turning_sharing_on() {
        let dir = folder("overlong-settings");
        let path = dir.join("config.json");
        let mut bytes = br#"{"share_clip":true}"#.to_vec();
        bytes.resize(4 * 1024 * 1024 + 1, b' ');
        std::fs::write(&path, &bytes).unwrap();
        let c = load_from(&path);
        assert!(!c.share_clip && !c.share_pictures && !c.share_pins && !c.history_on);
        assert!(held(&path));
        write_file(&path, &c);
        assert!(std::fs::read(&path).is_ok_and(|b| b == bytes));
    }

    #[test]
    fn a_second_settings_rescue_cannot_overwrite_the_previous_backup() {
        let dir = folder("second-rescue");
        let file = dir.join("config.json");
        let bad = bad_of(&file);
        let previous = dir.join("config.json.replaced");
        std::fs::write(&previous, b"first rescue").unwrap();
        std::fs::write(&file, br#"{"history_max":7}"#).unwrap();
        std::fs::write(&bad, br#"{"history_max":9}"#).unwrap();
        aged(&file, 3600);
        rescue(&file);
        assert_eq!(std::fs::read(&previous).unwrap(), b"first rescue");
        assert!(bad.exists() && std::fs::read(&file).unwrap() == br#"{"history_max":7}"#);
    }

    /// Settings kept aside are put back only in place of none, or of older ones: settings
    /// saved after them are the user's newer choices. Those they replace are kept beside as
    /// "config.json.replaced".
    #[test]
    fn settings_kept_aside_never_replace_newer_ones() {
        let d = folder("rescue-newer");
        let f = d.join("config.json");
        let bad = d.join("config.json.bad");
        std::fs::write(&f, r#"{"history_max": 9}"#).unwrap();
        std::fs::write(&bad, r#"{"history_max": 7}"#).unwrap();
        aged(&bad, 3600);
        rescue(&f);
        assert_eq!(read(&std::fs::read_to_string(&f).unwrap()).history_max, 9, "newer settings were replaced by older ones kept aside");
        assert!(bad.exists());
        // (now the settings are older than those kept aside: these come back, the others stay
        // beside them)
        aged(&f, 7200);
        rescue(&f);
        assert_eq!(read(&std::fs::read_to_string(&f).unwrap()).history_max, 7);
        assert_eq!(read(&std::fs::read_to_string(d.join("config.json.replaced")).unwrap()).history_max, 9);
        assert!(!bad.exists());
        // (and with no settings at all, those kept aside come back too)
        std::fs::remove_file(&f).unwrap();
        std::fs::write(&bad, r#"{"history_max": 5}"#).unwrap();
        rescue(&f);
        assert_eq!(read(&std::fs::read_to_string(&f).unwrap()).history_max, 5);
        assert!(!bad.exists());
    }

    /// A settings file that is there but will not open is tried again for a moment; when it
    /// still will not, the usual settings are used, the user is told, and the file is not
    /// written over in this run. It used to be taken for no file, and the usual settings were
    /// written over the user's own at the next change.
    #[test]
    fn a_settings_file_that_will_not_open_is_never_written_over() {
        let d = folder("held");
        let f = d.join("held-settings.json");
        std::fs::write(&f, r#"{"history_max": 9}"#).unwrap();
        // (let go of within a moment: read after all)
        let lock = locked(&f);
        let freed = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(lock);
        });
        assert!(matches!(read_own(&f), Found::Text(t) if t.contains("9")), "a file let go of within a moment was not read");
        freed.join().unwrap();
        assert!(!held(&f));
        // (held for longer: the usual settings, and the file is left alone)
        let lock = locked(&f);
        assert_eq!(load_from(&f).history_max, Config::default().history_max);
        drop(lock);
        assert!(held(&f));
        assert!(NOTICES.lock().unwrap().iter().any(|t| t.contains("held-settings.json")), "the user is not told");
        write_soon(f.clone(), Config { history_max: 3, ..Config::default() });
        assert!(wait_written(Some(std::time::Duration::from_secs(10))));
        assert_eq!(read(&std::fs::read_to_string(&f).unwrap()).history_max, 9, "the settings that would not open were written over");
        assert!(!d.join("held-settings.json.bad").exists());
    }

    /// A settings file that is not text at all is kept aside, as one that is not settings.
    #[test]
    fn a_settings_file_that_is_not_text_is_kept_aside() {
        let d = folder("not-text");
        let f = d.join("config.json");
        std::fs::write(&f, b"{\"history_max\": 9, \"x\": \"\xff\xfe\"}").unwrap();
        assert_eq!(load_from(&f).history_max, Config::default().history_max);
        assert!(!f.exists());
        assert_eq!(std::fs::read(d.join("config.json.bad")).unwrap(), b"{\"history_max\": 9, \"x\": \"\xff\xfe\"}");
    }

    /// The program ends right after a change, or panics: the change is in the file. (This test
    /// starts the tests' own program again to make a change and end at once: by the C
    /// library's `exit`, the way the program ends when its `main` returns, and by a panic.)
    #[test]
    fn a_change_made_right_before_the_end_is_kept() {
        if let (Ok(f), Ok(how)) = (std::env::var("SKYSHOT_TEST_END_WRITE"), std::env::var("SKYSHOT_TEST_END_HOW")) {
            write_soon(PathBuf::from(f), Config { skipped_version: how.clone(), ..Config::default() });
            if how == "panic" {
                panic!("a panic right after a change");
            }
            extern "C" {
                fn exit(code: std::os::raw::c_int) -> !;
            }
            unsafe { exit(0) }
        }
        let d = folder("end");
        let f = d.join("config.json");
        for how in ["exit", "panic", "exit", "panic"] {
            let _ = std::fs::remove_file(&f);
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "config::tests::a_change_made_right_before_the_end_is_kept", "--test-threads=1", "--quiet"])
                .env("SKYSHOT_TEST_END_WRITE", &f)
                .env("SKYSHOT_TEST_END_HOW", how)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            let kept = std::fs::read_to_string(&f).unwrap_or_else(|_| panic!("the change was lost at the {how}"));
            assert_eq!(read(&kept).skipped_version, how);
        }
    }

    #[test]
    fn a_write_that_meets_another_files_name_leaves_that_file_alone() {
        // (every staging name taken is not something a test can force; what can be shown is
        // that a write into a folder that is not there fails and leaves nothing behind)
        let dir = dir().join("no such folder for a write");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!write_safely(&dir.join("file.txt"), b"data"));
        assert!(!dir.exists());
    }
}

#[cfg(test)]
mod hotkey_tests {
    use super::*;

    #[test]
    fn every_shortcut_has_a_default_and_no_two_are_the_same() {
        let d = default_hotkeys();
        assert_eq!(d.len(), HOTKEYS);
        // (but "Copy all text", which has none until one is chosen)
        assert!(d[crate::ui::panel::ACT_ALLTEXT] == Hotkey::NONE);
        for (i, a) in d.iter().enumerate().filter(|(i, _)| *i != crate::ui::panel::ACT_ALLTEXT) {
            assert!(a.vk != 0);
            for b in d.iter().skip(i + 1) {
                assert!(a != b, "two shortcuts are the same keys");
            }
        }
    }

    /// A key that types or moves something is not taken from every program: alone, or with
    /// Shift, it is no shortcut. Print Screen, the F keys and the like are, and so is any key
    /// with Ctrl, Alt or Win (Cmd, Control or Option), and every shortcut Skyshot comes with.
    #[test]
    fn a_letter_alone_is_no_global_shortcut() {
        // (S, Space, Enter, Left, 1, Tab, and Page Down)
        #[cfg(windows)]
        let (keys, shift, held, alone) = ([0x53u32, 0x20, 0x0D, 0x25, 0x31, 0x09, 0x22], 4u32, [1u32, 2, 8], [0x2Cu32, 0x78, 0x13]);
        #[cfg(not(windows))]
        let (keys, shift, held, alone) = ([1u32, 49, 36, 123, 18, 48, 121], 0x200u32, [0x100u32, 0x800, 0x1000], [105u32, 101, 122]);
        for vk in keys {
            assert!(!Hotkey { mods: 0, vk }.may_be_global(), "{vk:#x} alone");
            assert!(!Hotkey { mods: shift, vk }.may_be_global(), "Shift and {vk:#x}");
            for mods in held {
                assert!(Hotkey { mods, vk }.may_be_global() && Hotkey { mods: mods | shift, vk }.may_be_global());
            }
        }
        for vk in alone {
            assert!(Hotkey { mods: 0, vk }.may_be_global() && Hotkey { mods: shift, vk }.may_be_global());
        }
        assert!(default_hotkeys().iter().all(|h| h.is_none() || h.may_be_global()));
    }

    #[test]
    fn a_fresh_skyshot_has_the_default_shortcuts() {
        let c = Config::default();
        assert!(c.repeat_hotkey == DEFAULT_REPEAT_HOTKEY);
        assert!(c.window_hotkey == DEFAULT_WINDOW_HOTKEY);
        assert!(c.history_hotkey == DEFAULT_HISTORY_HOTKEY);
        assert!(c.text_hotkey == DEFAULT_TEXT_HOTKEY);
    }

    #[test]
    fn settings_written_before_the_new_shortcuts_get_their_defaults() {
        let c: Config = serde_json::from_str("{\"toasts\":false}").expect("old settings");
        assert!(!c.toasts);
        assert!(c.repeat_hotkey == DEFAULT_REPEAT_HOTKEY);
        assert!(c.window_hotkey == DEFAULT_WINDOW_HOTKEY);
        assert!(c.free_hotkey == DEFAULT_FREE_HOTKEY);
        // ("Copy all text" came later still: none)
        assert!(c.alltext_hotkey == Hotkey::NONE);
        let c = read("{\"text_hotkey\":{\"mods\":6,\"vk\":44}}");
        assert!(c.alltext_hotkey == Hotkey::NONE);
    }

    /// Two shortcuts are held by another program since the start: any of the others can still
    /// be changed and cleared, and so can those two; only keys that are taken are refused.
    #[test]
    fn a_shortcut_is_changed_whatever_other_programs_hold() {
        let before = hotkeys();
        reset_hotkeys();
        let d = default_hotkeys();
        let theirs = [d[0], d[4], Hotkey { mods: 2, vk: 0x4B }];
        // (as the system does it: a key held by them, or by an earlier one of these, is refused)
        let register = || {
            let all = hotkeys();
            (0..HOTKEYS).filter(|&i| !all[i].is_none() && (theirs.contains(&all[i]) || all[..i].contains(&all[i]))).collect::<Vec<usize>>()
        };
        assert_eq!(register(), [0, 4]);
        let free = |vk: u32| Hotkey { mods: 2 | 4, vk };
        // one of the two, another one, and one cleared
        assert!(change_hotkey(0, free(0x31), register) && hotkeys()[0] == free(0x31));
        assert!(change_hotkey(3, free(0x32), register) && hotkeys()[3] == free(0x32));
        assert!(change_hotkey(6, Hotkey::NONE, register) && hotkeys()[6].is_none());
        // (keys that are taken, by them or by another of Skyshot's own, are not)
        for h in [theirs[2], d[8], free(0x31)] {
            assert!(!change_hotkey(3, h, register) && hotkeys()[3] == free(0x32));
        }
        assert_eq!(register(), [4]);
        // The defaults: one of them was not this shortcut's before and is taken, so all stay.
        assert_eq!(reset_hotkeys_with(register), (false, vec![4]));
        assert!(hotkeys()[0] == free(0x31) && hotkeys()[3] == free(0x32));
        // (taken, but that shortcut had it all along: the others get theirs)
        set_hotkey(0, d[0]);
        assert_eq!(reset_hotkeys_with(register), (true, vec![0, 4]));
        assert!(hotkeys() == d);
        for (i, h) in before.into_iter().enumerate() {
            set_hotkey(i, h);
        }
    }

    #[test]
    fn the_first_trials_freeform_shortcut_gives_way_to_the_new_one() {
        #[cfg(windows)]
        {
            let c = read("{\"free_hotkey\":{\"mods\":9,\"vk\":70}}");
            assert!(c.free_hotkey == DEFAULT_FREE_HOTKEY && DEFAULT_FREE_HOTKEY == (Hotkey { mods: 3, vk: 0x2C }));
            // one the owner chose stays
            let c = read("{\"free_hotkey\":{\"mods\":10,\"vk\":70}}");
            assert!(c.free_hotkey == (Hotkey { mods: 10, vk: 70 }));
        }
        // no two default shortcuts are the same
        let all = default_hotkeys();
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert!(all[i] != all[j], "{i} and {j}");
            }
        }
    }

    #[test]
    fn tool_shortcuts_default_dedup_clear_and_reset() {
        let before = tool_shortcuts();
        assert_eq!(Config::default().tool_shortcuts, DEFAULT_TOOL_SHORTCUTS);
        let legacy: Config = serde_json::from_str("{\"toasts\":false}").expect("legacy config");
        assert_eq!(legacy.tool_shortcuts, DEFAULT_TOOL_SHORTCUTS);

        // Assigning 'R' to Arrow clears Rectangle (slot 2) to prevent duplicates.
        set_tool_shortcut(0, b'r');
        let now = tool_shortcuts();
        assert_eq!(now[0], b'R');
        assert_eq!(now[2], 0);
        assert_eq!(tool_shortcut_label(now[0]), "R");
        assert_eq!(tool_shortcut_label(now[2]), "—");
        assert_eq!(tool_shortcut_label(b' '), "Space");

        reset_tool_shortcuts();
        assert_eq!(tool_shortcuts(), DEFAULT_TOOL_SHORTCUTS);
        for (i, k) in before.into_iter().enumerate() {
            set_tool_shortcut(i, k);
        }
    }
}
