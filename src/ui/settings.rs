//! The Settings window as a picture: tabs at the left (General, Capture, Appearance, Menu,
//! Shortcuts, Devices, About), the chosen tab's rows at the right. Appearance (the presets,
//! the theme, the look, the size) and Menu (how the menu is built and behaves) have a small
//! picture beside each choice (ui/setpv.rs), one of which may play at a time (`pv_step`). Everything the tray panel used to carry besides
//! its actions lives here. The same on every system; the window, the mouse and the keys are
//! each system's own (src/win/settings.rs). What a click on a row does is what the panel did:
//! the rows are the panel's own items (`Item::P`).

use crate::draw::*;
use crate::glass;
use crate::text::{self, Font};
use crate::ui::anim::mix;
use crate::ui::panel::{self, fit, fit_end, Item as PItem, THEMES, TOGGLES, UPDATES};
use crate::ui::setpv::{self, Pv};
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, Transform};

// Design units (multiplied by the display scaling).
pub const W: f32 = 700.0;
/// The tallest the window is (its own window is this tall; a shorter tab leaves the rest
/// see-through, and the panel glides to each tab's own height: `tab_height`).
pub const H: f32 = 588.0;
/// Room around the window for its shadow.
pub const M: f32 = 24.0;
/// The part at the top by which the window is moved (the × excepted).
pub const HEAD: f32 = 52.0;
const P: f32 = 20.0;
/// The column of tabs.
const SIDE: f32 = 172.0;
const TOP: f32 = 64.0;
const ROW: f32 = 42.0;
const FOLD: f32 = 50.0;
const GAP: f32 = 12.0;

pub const TABS: [(&str, Icon); 7] = [("General", Icon::Gear), ("Capture", Icon::Area), ("Appearance", Icon::Look), ("Menu", Icon::Ring), ("Shortcuts", Icon::Keys), ("Devices", Icon::Monitor), ("About", Icon::Info)];
/// The tab of how Skyshot looks: the presets, the theme, the menu's look and size.
pub const LOOK_TAB: usize = 2;
/// The tab of the menu: which one, what goes see-through, its switches, the countdown.
pub const MENU_TAB: usize = 3;
pub const KEYS_TAB: usize = 4;
pub const DEVICES_TAB: usize = 5;
pub const ABOUT_TAB: usize = 6;
/// A row of those two tabs: high enough for its small picture.
const PROW: f32 = 50.0;
/// Where such a row's words begin, after its picture.
const PV_LEFT: f32 = 12.0 + setpv::PW + 10.0;
/// The card of presets: its head, and the three tiles under it.
const PRESET_HEAD: f32 = 32.0;
const PRESET_TILE: f32 = 52.0;
const PRESET_CARD: f32 = PRESET_HEAD + PRESET_TILE + 10.0;
pub const PRESET_TITLE: &str = "Presets";
pub const PRESET_SUB: &str = "One click sets the menu and how it looks";
/// Whether this system's Settings window works the presets (a click on `Item::Preset` must
/// reach `pick_menu`). Where it does not yet, the card of presets is not shown.
pub const PRESETS_HERE: bool = cfg!(windows);
/// Whether this system's Settings window plays the small pictures (it must draw again for
/// every frame while `animating()` says so). Where it does not yet, they are stills.
pub const PREVIEWS_MOVE: bool = cfg!(windows);
/// The switch for the guide lines (after the panel's six).
pub const GUIDES: usize = 6;
/// The two switches of sharing, on the Devices tab while in a group.
pub const SHARE_CLIP: usize = 7;
pub const SHARE_PICTURES: usize = 8;
/// How many switches the window has (`View::knobs`, `switches()`).
/// Which of the switches "Keep the clipboard history" is.
pub const HISTORY_KEEP: usize = 9;
/// "Show pictures pinned from my other computers", on the Devices tab while in a group.
pub const SHARE_PINS: usize = 10;
/// The four switches of the Menu tab (`MENU_SWITCHES`), after the rest.
pub const MENU_SW: usize = 11;
pub const SWITCHES: usize = 17;
/// "Graduated sizes", the last of them.
pub const GRAD_SW: usize = 16;
/// What that switch says.
pub const GRAD: (&str, &str) = ("Graduated sizes", "The commands are largest; tools and options a step smaller");
/// Under "Countdown", on the Menu tab: when it shows.
pub const COUNT_HELP: &str = "Before a delayed capture";
pub const LINKS: [(&str, &str); 4] = [
    ("GitHub page", "https://github.com/zoranmod/skyshot"),
    ("Release notes", "https://github.com/zoranmod/skyshot/releases"),
    ("Licence", "https://github.com/zoranmod/skyshot/blob/main/LICENSE"),
    ("Send feedback", "https://github.com/zoranmod/skyshot/discussions"),
];
/// Which of `LINKS` is "Send feedback": it has a row of its own on the About tab, over the
/// buttons at the foot, and says under its name where it leads.
pub const FEEDBACK: usize = 3;
pub const FEEDBACK_SUB: &str = "Ideas, questions and problems, on GitHub Discussions";
/// How high that row is.
const ABOUT_FEED: f32 = 44.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Tab(usize),
    /// The × at the top right.
    Close,
    /// A row the panel used to have: a switch, a theme, a folder, a shortcut, Check now,
    /// Install, Uninstall.
    P(PItem),
    /// The "Guide lines" switch.
    Guides,
    /// "Reset to defaults" under the shortcuts.
    ResetKeys,
    /// Opens the Devices window.
    OpenDevices,
    /// One of `LINKS`.
    Link(usize),
    /// "Show welcome": the first-run welcome again.
    Welcome,
    /// "Share copied text" on the Devices tab.
    ShareClip,
    /// "Share copied screenshots" on the Devices tab.
    SharePictures,
    /// "Show pictures pinned from my other computers" on the Devices tab.
    SharePins,
    /// "Keep the clipboard history after a restart".
    HistoryKeep,
    /// The slider for how many entries the clipboard history keeps (its track).
    HistoryMax,
    /// The slider for the size of the toolbar and the round menu (its track), 50 to 150 %.
    MenuSize,
    /// What shows after an area is chosen: 0 the toolbar, 1 the round menu with one ring, 2 with
    /// two (`MENUS`).
    Menu(u8),
    /// The look of the menu and the toolbar (`LOOKS`).
    Look(u8),
    /// How the far side goes see-through (`FOCUSES`).
    Focus(u8),
    /// How solid the far side stays (`FARS`).
    Far(u8),
    /// One of `MENU_SWITCHES`.
    MenuSw(u8),
    /// "Graduated sizes", under the menu's switches on the Menu tab.
    Grad,
    /// How a delayed capture or recording counts down (`count::STYLES`), on the Menu tab.
    Count(u8),
    /// One of `config::PRESETS`, on the Appearance tab.
    Preset(u8),
    /// The whole row of a small picture, where the row is not itself a switch: pointing at it
    /// plays the picture. A click on it does nothing.
    Row(Pv),
    /// "Skyshot" (capture an area) in the right-click menu of the desktop and of the background of
    /// folders (Windows, not the Store copy).
    DesktopMenu,
}

/// Whether Settings offers the right-click entry of the desktop and folders (Windows, and not
/// from the Store: a Store copy's registry is its own, and Explorer would not see the entry).
pub fn offers_desktop_menu() -> bool {
    cfg!(windows) && !crate::ui::store_copy()
}

/// The switch of the desktop's right-click entry, after the Menu tab's.
pub const DESKTOP_SW: usize = 15;
/// What that switch says: its title, and under it where the entry shows up and, on Windows
/// 11, behind which step (the entry is in the old menu there, and nothing else says so).
pub const DESKTOP_TITLE: &str = "Show Skyshot in right-click menus";
pub const DESKTOP_SUB: [&str; 2] = ["Desktop and folder backgrounds", "Show more options on Windows 11"];

/// The second line of the desktop switch as it is written at scaling `s`: both halves on one
/// line when they fit beside the switch (12 units before it), else one under the other; and
/// the height the row takes for it.
pub fn desktop_lines(s: f32) -> (Vec<String>, f32) {
    let one = format!("{} · {}", DESKTOP_SUB[0], DESKTOP_SUB[1]);
    // (the row's own 12 at the left, the switch with 12 on both its sides at the right)
    let room = content().1 - 12.0 - (12.0 + 36.0 + 12.0);
    if text::measure(&one, Font::Small, s).0 as f32 / s <= room {
        (vec![one], ROW)
    } else {
        (DESKTOP_SUB.iter().map(|l| l.to_string()).collect(), ROW + 18.0)
    }
}

pub const LOOKS: [&str; 2] = ["Glass", "Halo"];
pub const FOCUSES: [&str; 4] = ["Off", "Spotlight", "Near only", "Lens"];
pub const FARS: [u8; 5] = [50, 60, 70, 80, 90];
/// The switches of the menu, each with the line under it. The last two are told apart there:
/// the favourite moves the menu so that one command is at the pointer, the order moves the
/// commands themselves.
pub const MENU_SWITCHES: [(&str, &str); 4] = [
    ("Names on the ring", "Small names beside the icons"),
    ("Shortcuts in the middle", "The key of what is pointed at"),
    ("Favourite under the pointer", "Opens on your most used command; the order stays"),
    ("Most used first", "Your most used commands move to the front, once a day"),
];
/// How many of `MENU_SWITCHES`, from the first, only the rings have: the toolbar wears no names
/// and has no middle. The rest of the tab (see-through, the favourite, the order) serves the
/// toolbar too.
pub const RING_ONLY: usize = 2;
/// What such a row says under its name while the toolbar is the menu chosen.
pub const RING_ONLY_SUB: &str = "Applies to the rings, not the toolbar";
/// Under "Away from pointer": what its per cent measure; and what it says while nothing goes
/// see-through.
pub const FAR_SUB: &str = "How solid it stays";
pub const FAR_OFF_SUB: &str = "See-through is off";
/// Under "Menu": when it shows.
pub const MENU_SUB: &str = "After you select";
pub const THEME_SUB: &str = "All of Skyshot";
pub const LOOK_SUB: &str = "The body of the menu";
pub const SEE_SUB: &str = "The side you are not using";
pub const SIZE: (&str, &str) = ("Menu size", "Toolbar and rings");

/// Whether a row of the tab does nothing with the menu chosen now, and is shown dimmed.
pub fn dimmed_row(item: Item, capture_menu: u8) -> bool {
    capture_menu == 0 && matches!(item, Item::MenuSw(i) if (i as usize) < RING_ONLY)
}

/// The choices for what shows after an area is chosen (`config.capture_menu`): the toolbar,
/// the ring that has the drawing tools in an inner band, the smaller ring that opens them from
/// "Mark up". (They were "One ring" and "Two rings", which said how they are built and not
/// what they are for.)
pub const MENUS: [&str; 3] = ["Toolbar", "Ring with tools", "Compact ring"];

/// A row of chips: its picture, its label, the line under it, and each chip's name and width
/// (design units; as wide as its own words need, so that the label keeps its room).
struct Chips {
    pv: Pv,
    label: &'static str,
    sub: &'static str,
    chips: Vec<(String, f32)>,
}

impl Chips {
    fn item(&self, i: usize) -> Item {
        match self.pv {
            Pv::Theme => Item::P(PItem::Theme(i)),
            Pv::Look => Item::Look(i as u8),
            Pv::Menu => Item::Menu(i as u8),
            Pv::See => Item::Focus(i as u8),
            Pv::Far => Item::Far(i as u8),
            _ => Item::Count(i as u8),
        }
    }

    /// How wide the track of its chips is.
    fn wide(&self) -> f32 {
        self.chips.iter().map(|c| c.1).sum()
    }
}

fn chips_of(pv: Pv) -> Chips {
    let named = |names: &[&str], w: &[f32]| names.iter().zip(w).map(|(n, w)| (n.to_string(), *w)).collect::<Vec<_>>();
    match pv {
        Pv::Theme => Chips { pv, label: "Theme", sub: THEME_SUB, chips: named(&THEMES, &[60.0; 3]) },
        Pv::Look => Chips { pv, label: "Look", sub: LOOK_SUB, chips: named(&LOOKS, &[72.0; 2]) },
        Pv::Menu => Chips { pv, label: "Menu", sub: MENU_SUB, chips: named(&MENUS, &[66.0, 104.0, 96.0]) },
        Pv::See => Chips { pv, label: "See-through", sub: SEE_SUB, chips: named(&FOCUSES, &[44.0, 72.0, 74.0, 50.0]) },
        Pv::Far => Chips { pv, label: "Away from pointer", sub: FAR_SUB, chips: FARS.iter().map(|f| (format!("{f} %"), 46.0)).collect() },
        _ => Chips { pv: Pv::Count, label: "Countdown", sub: COUNT_HELP, chips: named(&crate::ui::overlay::count::STYLES, &[68.0, 112.0, 72.0]) },
    }
}

/// The small picture a part of the window belongs to: pointing at the part plays it.
pub fn pv_of(item: Item) -> Option<Pv> {
    Some(match item {
        Item::Row(p) => p,
        Item::P(PItem::Theme(_)) => Pv::Theme,
        Item::Look(_) => Pv::Look,
        Item::MenuSize => Pv::Size,
        Item::Menu(_) => Pv::Menu,
        Item::Focus(_) => Pv::See,
        Item::Far(_) => Pv::Far,
        Item::MenuSw(0) => Pv::Names,
        Item::MenuSw(1) => Pv::Keys,
        Item::MenuSw(2) => Pv::Fav,
        Item::MenuSw(_) => Pv::Order,
        Item::Grad => Pv::Grad,
        Item::Count(_) => Pv::Count,
        _ => return None,
    })
}

/// The small pictures of a tab, from the top.
pub fn pvs_of(tab: usize) -> &'static [Pv] {
    match tab {
        LOOK_TAB => &[Pv::Theme, Pv::Look, Pv::Size],
        MENU_TAB if crate::ui::overlay::DELAYS => &[Pv::Menu, Pv::See, Pv::Far, Pv::Names, Pv::Keys, Pv::Fav, Pv::Order, Pv::Grad, Pv::Count],
        MENU_TAB => &[Pv::Menu, Pv::See, Pv::Far, Pv::Names, Pv::Keys, Pv::Fav, Pv::Order, Pv::Grad],
        _ => &[],
    }
}

/// What the small pictures show now: the settings, and the size its slider shows meanwhile.
pub fn pv_state() -> setpv::State {
    setpv::State { theme: theme(), size: menu_size_shown(), ..setpv::State::of(&crate::config::get()) }
}

/// Which small picture plays, and what was seen at the last frame (to know what changed).
struct Playing {
    on: Option<(Pv, std::time::Instant)>,
    row: Option<Pv>,
    seen: Option<(usize, setpv::State)>,
}

thread_local! {
    static PLAYING: std::cell::RefCell<Playing> = const { std::cell::RefCell::new(Playing { on: None, row: None, seen: None }) };
    /// For a test or a test render: this picture, this far into its play, whatever else.
    static PV_FORCED: std::cell::Cell<Option<(Pv, f32)>> = const { std::cell::Cell::new(None) };
}

/// For a test render (`SKYSHOT_SETTINGS_PV`): the picture `p` as it is `t` into its play.
pub fn pv_force(at: Option<(Pv, f32)>) {
    PV_FORCED.with(|f| f.set(at));
}

/// One frame of the small pictures: which of them plays now and how far it is (None: all are
/// stills). One plays at a time, once: when its row comes under the pointer, or when its
/// value changes (a preset may change several: the first of this tab's plays). A size being
/// dragged does not play: its still follows the slider. With less motion asked for, or where
/// the window does not draw the frames, nothing plays.
fn pv_step(v: &View, st: &setpv::State) -> Option<(Pv, f32)> {
    if let Some(forced) = PV_FORCED.with(|f| f.get()) {
        return Some(forced);
    }
    pv_step_at(v, st, crate::ui::anim::now(), crate::ui::anim::reduced())
}

/// `pv_step` at the moment `now`, with less motion asked for or not.
fn pv_step_at(v: &View, st: &setpv::State, now: std::time::Instant, reduced: bool) -> Option<(Pv, f32)> {
    let here = pvs_of(v.tab);
    PLAYING.with(|p| {
        let mut p = p.borrow_mut();
        let row = v.hover.and_then(pv_of).filter(|r| here.contains(r));
        let mut start = None;
        if row != p.row {
            p.row = row;
            start = row;
        }
        if let Some((tab, was)) = p.seen {
            if tab == v.tab {
                if let Some(changed) = here.iter().copied().find(|k| *k != Pv::Size && was.value(*k) != st.value(*k)) {
                    start = Some(changed);
                }
            }
        }
        p.seen = Some((v.tab, *st));
        if !PREVIEWS_MOVE || reduced {
            p.on = None;
            return None;
        }
        if let Some(k) = start {
            p.on = Some((k, now));
        }
        let (k, since) = p.on?;
        let t = now.saturating_duration_since(since).as_secs_f32() / k.secs();
        if t >= 1.0 || !here.contains(&k) {
            p.on = None;
            return None;
        }
        Some((k, t))
    })
}

/// True while a small picture plays: the window draws again for every frame.
pub fn animating() -> bool {
    PLAYING.with(|p| p.borrow().on.is_some())
}

/// The settings window was closed: nothing plays, and nothing is remembered for the next one.
pub fn pv_reset() {
    PLAYING.with(|p| *p.borrow_mut() = Playing { on: None, row: None, seen: None });
}

/// The preset the settings are now (`config::preset_of`): None is "Custom". The size is the
/// one set, not the one a slider shows meanwhile.
pub fn preset_now() -> Option<usize> {
    crate::config::preset_of(&crate::config::get())
}

/// The number the slider shows while it is being dragged (0: it is not): the settings are
/// written once, when it is let go.
static SLIDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How far the slider's knob stays from the ends of its track (design units).
const SLIDER_PAD: f32 = 9.0;
/// A row of the Shortcuts tab's list, and a row of the fixed keys under it.
const KEY_ROW: f32 = 40.0;
const FIXED_ROW: f32 = 22.0;

/// The About tab: how high its head and its three cards are, and where the cards begin.
const ABOUT_HEAD: f32 = 96.0;
const ABOUT_UP: f32 = 52.0;
const ABOUT_NET: f32 = 82.0;
const ABOUT_DONE: f32 = 100.0;

fn about_cards() -> [f32; 3] {
    let up = TOP + ABOUT_HEAD;
    let net = up + ABOUT_UP + GAP;
    [up, net, net + ABOUT_NET + GAP]
}

/// What was done with Skyshot on this computer, for the About tab's last card: a number and
/// what it counts, for each kind that was done at least once.
pub fn stats_tiles(st: &crate::config::Stats) -> Vec<(String, &'static str)> {
    let n = |v: u64| {
        let d = v.to_string();
        let mut out = String::new();
        for (i, c) in d.chars().enumerate() {
            if i > 0 && (d.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    [(st.shots, "screenshot", "screenshots"), (st.pages, "whole page", "whole pages"), (st.recordings, "recording", "recordings")].into_iter().filter(|(v, _, _)| *v > 0).map(|(v, one, many)| (n(v), if v == 1 { one } else { many })).collect()
}

/// The card of the keys that work in an open capture (Shortcuts tab), as [y, height].
fn fixed_keys() -> [f32; 2] {
    let n = panel::shortcut_acts().count() as f32;
    let rows = crate::ui::overlay::capture_keys().len().div_ceil(3) as f32;
    [TOP + n * KEY_ROW + GAP + 28.0 + 30.0, rows * FIXED_ROW + 16.0]
}

/// The column of the `i`th of `n` keys of an open capture, in a card `cw` wide: how wide it is
/// and where it begins. Three across; a last row with fewer shares the width among those it
/// has, which are the longest names ("Copy at once", "Freeform area": they ended in "…"). A
/// last row that is full all the same gives its first, a short one (Undo), less than a third,
/// and the two long ones the rest.
fn fixed_col(i: usize, n: usize, cw: f32) -> (f32, f32) {
    let last = i / 3 == (n - 1) / 3;
    let in_row = if last { n - i / 3 * 3 } else { 3 };
    let w = cw - 24.0;
    if last && in_row == 3 {
        let (short, long) = (w * 0.24, w * 0.38);
        return if i % 3 == 0 { (short, 0.0) } else { (long, short + (i % 3 - 1) as f32 * long) };
    }
    let col = w / in_row as f32;
    (col, (i % 3) as f32 * col)
}

/// The number of entries the slider shows now.
pub fn history_max_shown() -> usize {
    match SLIDING.load(std::sync::atomic::Ordering::SeqCst) {
        0 => crate::history::max_items(),
        n => n,
    }
}

/// The number at `x` on the slider (design units, as the rectangles of `items`); `track` is
/// the rectangle of `Item::HistoryMax`. The track runs on a curve, 1 to `MOST_ITEMS` (1000):
/// the first half up to about 30, so that small numbers are as easy to set as large ones; the
/// number is rounded to a round one (to 5 from 20, to 10 from 50, to 25 from 200, to 50 from 500).
pub fn history_max_at(track: [f32; 4], x: f32) -> usize {
    let most = crate::history::MOST_ITEMS as f32;
    let t = ((x - track[0] - SLIDER_PAD) / (track[2] - 2.0 * SLIDER_PAD).max(1.0)).clamp(0.0, 1.0);
    let v = (t * most.ln()).exp();
    let step = match v {
        v if v < 20.0 => 1.0,
        v if v < 50.0 => 5.0,
        v if v < 200.0 => 10.0,
        v if v < 500.0 => 25.0,
        _ => 50.0,
    };
    ((v / step).round() * step).clamp(1.0, most) as usize
}

/// Where `n` lies along the history's slider, 0 to 1 (the curve of `history_max_at`).
pub fn history_max_along(n: usize) -> f32 {
    ((n.max(1) as f32).ln() / (crate::history::MOST_ITEMS as f32).ln()).clamp(0.0, 1.0)
}

/// The slider is pressed or dragged at `x`: it shows that number (nothing is written yet).
pub fn slide_history_max(v: &View, s: f32, x: f32) {
    let mut still = v.clone();
    still.slide = 0.0;
    if let Some((_, track)) = items(&still, s).into_iter().find(|(i, _)| *i == Item::HistoryMax) {
        SLIDING.store(history_max_at(track, x), std::sync::atomic::Ordering::SeqCst);
    }
}

/// The slider is let go: the number it shows is the setting now, and the history is cut to it.
pub fn commit_history_max() {
    let n = SLIDING.swap(0, std::sync::atomic::Ordering::SeqCst);
    if n != 0 && n != crate::history::max_items() {
        crate::config::update(|c| c.history_max = n);
        crate::history::settings_changed();
    }
}

/// The size of the toolbar and the round menu shown while its slider is dragged (0: it is
/// not), in per cent; written once, when it is let go.
static MENU_SLIDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Which slider the button went down on: 0 none, 1 the history's, 2 the menu's size.
static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The smallest and largest size of the toolbar and the round menu, and the step between.
pub const MENU_SIZE_MIN: u16 = 50;
pub const MENU_SIZE_MAX: u16 = 150;
const MENU_SIZE_STEP: f32 = 5.0;

/// The size of the toolbar and the round menu the slider shows now, in per cent.
pub fn menu_size_shown() -> u16 {
    match MENU_SLIDING.load(std::sync::atomic::Ordering::SeqCst) {
        0 => crate::config::get().menu_size.clamp(MENU_SIZE_MIN, MENU_SIZE_MAX),
        n => n as u16,
    }
}

/// The size at `x` on its slider (design units); `track` is the rectangle of `Item::MenuSize`.
/// Steps of 5 %, so 100 is easy to find again.
pub fn menu_size_at(track: [f32; 4], x: f32) -> u16 {
    let t = ((x - track[0] - SLIDER_PAD) / (track[2] - 2.0 * SLIDER_PAD).max(1.0)).clamp(0.0, 1.0);
    let v = MENU_SIZE_MIN as f32 + t * (MENU_SIZE_MAX - MENU_SIZE_MIN) as f32;
    ((v / MENU_SIZE_STEP).round() * MENU_SIZE_STEP) as u16
}

/// Whether `i` is a slider: pressed, it follows the pointer until let go (`slide_start`).
pub fn is_slider(i: Item) -> bool {
    matches!(i, Item::HistoryMax | Item::MenuSize)
}

/// The button went down on the slider `i` at `x`: it shows the value there.
pub fn slide_start(i: Item, v: &View, s: f32, x: f32) {
    // The history's slider, pressed beside its knob: one step towards the press, and no more
    // while the button is held. Its knob is taken and dragged as any. (A press anywhere on the
    // track used to set that number at once, and letting go removed every entry over it: one
    // stray click could empty most of the history.)
    if i == Item::HistoryMax {
        let mut still = v.clone();
        still.slide = 0.0;
        if let Some((_, track)) = items(&still, s).into_iter().find(|(it, _)| *it == Item::HistoryMax) {
            let n = history_max_shown();
            let knob = track[0] + SLIDER_PAD + history_max_along(n) * (track[2] - 2.0 * SLIDER_PAD);
            if (x - knob).abs() > 12.0 {
                let dir = if x > knob { 1.0 } else { -1.0 };
                let mut at = knob;
                let mut next = n;
                while next == n && (track[0]..=track[0] + track[2]).contains(&at) {
                    at += dir * 0.5;
                    next = history_max_at(track, at);
                }
                SLIDING.store(next, std::sync::atomic::Ordering::SeqCst);
                HELD.store(0, std::sync::atomic::Ordering::SeqCst);
                return;
            }
        }
    }
    HELD.store(if i == Item::MenuSize { 2 } else { 1 }, std::sync::atomic::Ordering::SeqCst);
    slide(v, s, x);
}

/// The slider held follows the pointer to `x` (nothing is written yet).
pub fn slide(v: &View, s: f32, x: f32) {
    match HELD.load(std::sync::atomic::Ordering::SeqCst) {
        1 => slide_history_max(v, s, x),
        2 => {
            let mut still = v.clone();
            still.slide = 0.0;
            if let Some((_, track)) = items(&still, s).into_iter().find(|(i, _)| *i == Item::MenuSize) {
                MENU_SLIDING.store(menu_size_at(track, x) as usize, std::sync::atomic::Ordering::SeqCst);
            }
        }
        _ => {}
    }
}

/// The slider is let go: what it shows is the setting now.
pub fn commit_slide() {
    HELD.store(0, std::sync::atomic::Ordering::SeqCst);
    commit_history_max();
    let n = MENU_SLIDING.swap(0, std::sync::atomic::Ordering::SeqCst) as u16;
    if n != 0 && n != crate::config::get().menu_size {
        crate::config::update(|c| c.menu_size = n);
    }
}

/// The settings window is closing: a drag of a slider that was under way ends as if the
/// button was let go (the number it showed must not stay on show without being the setting).
pub fn end_slide() {
    commit_slide();
}

/// The switch "Keep the clipboard history after a restart" is clicked.
pub fn toggle_history_keep() {
    crate::config::update(|c| c.history_keep = !c.history_keep);
    crate::history::settings_changed();
}

/// What the window shows at this moment.
#[derive(Clone)]
pub struct View {
    pub tab: usize,
    pub hover: Option<Item>,
    /// How far the hover highlight has faded in, 0 to 1.
    pub hover_a: f32,
    /// Where each switch's knob is, 0 (off) to 1 (on): the panel's six, guide lines, then the
    /// two of sharing.
    pub knobs: [f32; SWITCHES],
    /// How far the tab's content is still shifted to the side (design units): it slides in.
    pub slide: f32,
    /// How high the panel is drawn at this moment (design units): it glides to the tab's own
    /// height when the tab changes. 0: the tab's own height at once.
    pub height: f32,
    /// What the keyboard has reached with Tab (Space or Enter then works it), if anything.
    pub focus: Option<Item>,
}

/// What Tab goes through on the tab shown, in order: every switch, choice, button and link
/// (not the tabs: Ctrl+Tab and the arrows go through those).
pub fn focusable(v: &View, s: f32) -> Vec<Item> {
    items(v, s).into_iter().map(|(i, _)| i).filter(|i| !matches!(i, Item::Tab(_) | Item::Close | Item::HistoryMax | Item::MenuSize | Item::Row(_))).collect()
}

/// The next part for Tab (Shift+Tab: the one before), round the tab.
pub fn focus_step(v: &View, s: f32, back: bool) -> Option<Item> {
    let all = focusable(v, s);
    if all.is_empty() {
        return None;
    }
    let at = v.focus.and_then(|f| all.iter().position(|i| *i == f));
    let n = all.len();
    let k = match (at, back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    };
    Some(all[k])
}

/// The height a tab needs: down to its lowest card or part, with room under it, and never
/// less than the column of tabs with the version under it needs.
pub fn tab_height(v: &View, s: f32) -> f32 {
    let (cards, its) = build(v, s);
    let low = cards.iter().map(|c| c[0] + c[1]).chain(its.iter().map(|(_, r)| r[1] + r[3])).fold(0.0f32, f32::max);
    let least = TOP + TABS.len() as f32 * 40.0 + 74.0;
    (low + 26.0).max(least).min(H).round()
}

/// How high the panel is drawn now.
pub fn shown_height(v: &View, s: f32) -> f32 {
    if v.height > 0.0 {
        v.height.min(H)
    } else {
        tab_height(v, s)
    }
}

/// How the switches stand now: the panel's six, guide lines, then the two of sharing.
pub fn switches() -> [bool; SWITCHES] {
    let t = panel::toggles();
    let c = crate::config::get();
    [t[0], t[1], t[2], t[3], t[4], t[5], c.guides, c.share_clip, c.share_pictures, c.history_keep, c.share_pins, c.menu_labels, c.menu_keys, c.menu_fav, c.menu_order, c.desktop_menu, c.menu_grad]
}

/// A switch of the Menu tab is clicked.
pub fn toggle_menu_switch(i: u8) {
    crate::config::update(|c| match i {
        0 => c.menu_labels = !c.menu_labels,
        1 => c.menu_keys = !c.menu_keys,
        2 => c.menu_fav = !c.menu_fav,
        _ => c.menu_order = !c.menu_order,
    });
}

/// A chip of the Menu tab is clicked.
pub fn pick_menu(item: Item) {
    crate::config::update(|c| match item {
        Item::Menu(i) => c.capture_menu = i.min(2),
        Item::Look(i) => c.menu_look = i.min(1),
        Item::Focus(i) => c.menu_focus = i.min(3),
        Item::Far(i) => c.menu_far = FARS[(i as usize).min(FARS.len() - 1)],
        Item::Count(i) => c.countdown = i.min(2),
        Item::Grad => c.menu_grad = !c.menu_grad,
        // (a preset: everything it holds at once; the theme and the rest stay)
        Item::Preset(i) => crate::config::PRESETS[(i as usize).min(crate::config::PRESETS.len() - 1)].apply(c),
        _ => {}
    });
}

/// The content's left edge and width.
fn content() -> (f32, f32) {
    (SIDE + 16.0, W - SIDE - 16.0 - P)
}

/// A row of chips at `y`: its chips, from the right edge inward, then the row itself (after
/// them: a chip wins where it lies).
fn chip_row(it: &mut Vec<(Item, [f32; 4])>, pv: Pv, cx: f32, cw: f32, y: f32) {
    let row = chips_of(pv);
    let mut x = cx + cw - 12.0 - row.wide();
    for (i, (_, w)) in row.chips.iter().enumerate() {
        it.push((row.item(i), [x, y + (PROW - 26.0) / 2.0, *w, 26.0]));
        x += w;
    }
    it.push((Item::Row(pv), [cx, y, cw, PROW]));
}

/// The cards (top, height) and the clickable parts of the chosen tab, in design units.
fn build(v: &View, s: f32) -> (Vec<[f32; 2]>, Vec<(Item, [f32; 4])>) {
    let (cx, cw) = content();
    let mut cards = Vec::new();
    let mut it: Vec<(Item, [f32; 4])> = Vec::new();
    let chip = |label: &str| text::measure(label, Font::Small, s).0 as f32 / s + 16.0;
    match v.tab {
        0 => {
            // Start with the system, the note. (The theme is on the Appearance tab, the updates
            // on the About tab.)
            cards.push([TOP, 2.0 * ROW]);
            it.push((Item::P(PItem::Toggle(5)), [cx, TOP, cw, ROW]));
            it.push((Item::P(PItem::Toggle(1)), [cx, TOP + ROW, cw, ROW]));
            // The clipboard history: kept or not, and how many entries.
            let y = TOP + 2.0 * ROW + GAP;
            cards.push([y, 2.0 * ROW]);
            it.push((Item::HistoryKeep, [cx, y, cw, ROW]));
            it.push((Item::HistoryMax, [cx + cw - 12.0 - 190.0, y + ROW, 190.0, ROW]));
        }
        1 => {
            // (with the desktop's right-click entry on offer, one row more)
            // (and that row grows when its second line needs two)
            let desk = if offers_desktop_menu() { desktop_lines(s).1 } else { 0.0 };
            cards.push([TOP, 4.0 * ROW + desk]);
            it.push((Item::Guides, [cx, TOP, cw, ROW]));
            for (k, i) in [0usize, 2, 3].into_iter().enumerate() {
                it.push((Item::P(PItem::Toggle(i)), [cx, TOP + (k + 1) as f32 * ROW, cw, ROW]));
            }
            if offers_desktop_menu() {
                it.push((Item::DesktopMenu, [cx, TOP + 4.0 * ROW, cw, desk]));
            }
            let y = TOP + 4.0 * ROW + desk + GAP;
            cards.push([y, 2.0 * FOLD]);
            for i in 0..2 {
                it.push((Item::P(PItem::Change(i)), [cx + cw - 12.0 - 72.0, y + i as f32 * FOLD + 12.0, 72.0, 26.0]));
                it.push((Item::P(PItem::Folder(i)), [cx, y + i as f32 * FOLD, cw, FOLD]));
            }
        }
        LOOK_TAB => {
            // The presets; the theme of all of Skyshot; the menu's look and its size.
            let mut y = TOP;
            if PRESETS_HERE {
                cards.push([y, PRESET_CARD]);
                let n = crate::config::PRESETS.len();
                let tile = (cw - 24.0 - 8.0 * (n - 1) as f32) / n as f32;
                for i in 0..n {
                    it.push((Item::Preset(i as u8), [cx + 12.0 + i as f32 * (tile + 8.0), y + PRESET_HEAD, tile, PRESET_TILE]));
                }
                y += PRESET_CARD + GAP;
            }
            cards.push([y, PROW]);
            chip_row(&mut it, Pv::Theme, cx, cw, y);
            y += PROW + GAP;
            cards.push([y, 2.0 * PROW]);
            chip_row(&mut it, Pv::Look, cx, cw, y);
            it.push((Item::MenuSize, [cx + cw - 12.0 - 190.0, y + PROW, 190.0, PROW]));
            it.push((Item::Row(Pv::Size), [cx, y + PROW, cw, PROW]));
        }
        MENU_TAB => {
            // Which menu, and its far side; its switches; how a countdown looks.
            cards.push([TOP, 3.0 * PROW]);
            for (k, pv) in [Pv::Menu, Pv::See, Pv::Far].into_iter().enumerate() {
                chip_row(&mut it, pv, cx, cw, TOP + k as f32 * PROW);
            }
            let mut y = TOP + 3.0 * PROW + GAP;
            cards.push([y, 5.0 * PROW]);
            for i in 0..MENU_SWITCHES.len() {
                it.push((Item::MenuSw(i as u8), [cx, y + i as f32 * PROW, cw, PROW]));
            }
            it.push((Item::Grad, [cx, y + 4.0 * PROW, cw, PROW]));
            y += 5.0 * PROW + GAP;
            // (where a capture can be delayed: how its countdown looks)
            if crate::ui::overlay::DELAYS {
                cards.push([y, PROW]);
                chip_row(&mut it, Pv::Count, cx, cw, y);
            }
        }
        KEYS_TAB => {
            let n = panel::shortcut_acts().count() as f32;
            cards.push([TOP, n * KEY_ROW]);
            for (i, k) in panel::key_labels().iter().enumerate() {
                let c = chip(k) + 4.0;
                it.push((Item::P(PItem::Key(i)), [cx + cw - 12.0 - c, TOP + i as f32 * KEY_ROW + (KEY_ROW - 24.0) / 2.0, c, 24.0]));
            }
            let c = chip("Reset to defaults") + 8.0;
            it.push((Item::ResetKeys, [cx + cw - c, TOP + n * KEY_ROW + GAP, c, 28.0]));
            // (under them: the keys that work while a capture is open, which do not change)
            let [y, h] = fixed_keys();
            cards.push([y, h]);
        }
        DEVICES_TAB => {
            let n = crate::sync::view();
            let rows = if n.in_group { (1 + n.peers.len()).min(5) } else { 2 };
            cards.push([TOP, rows as f32 * 38.0 + 8.0]);
            let mut y = TOP + rows as f32 * 38.0 + 8.0 + GAP;
            // (in a group: what is shared, three switches)
            if n.in_group {
                cards.push([y, 3.0 * 44.0]);
                it.push((Item::ShareClip, [cx, y, cw, 44.0]));
                it.push((Item::SharePictures, [cx, y + 44.0, cw, 44.0]));
                it.push((Item::SharePins, [cx, y + 88.0, cw, 44.0]));
                y += 3.0 * 44.0 + GAP;
            }
            it.push((Item::OpenDevices, [cx + cw - 132.0, y, 132.0, 32.0]));
        }
        _ => {
            // Updates (the switch, when it last looked, and looking now), what goes over the
            // network, what was done with Skyshot here; the buttons stand at the tab's foot.
            let [up, net, done] = about_cards();
            cards.push([up, ABOUT_UP]);
            if crate::ui::store_copy() {
                // (from the Store: no switch; the chip opens Skyshot's Store page)
                let c = chip("Open Store") + 16.0;
                it.push((Item::P(PItem::CheckNow), [cx + cw - 12.0 - c, up + (ABOUT_UP - 22.0) / 2.0, c, 22.0]));
            } else {
                let c = chip("Check now").max(chip("Checking") + 16.0);
                it.push((Item::P(PItem::CheckNow), [cx + cw - 12.0 - 36.0 - 10.0 - c, up + (ABOUT_UP - 22.0) / 2.0, c, 22.0]));
                it.push((Item::P(PItem::Toggle(UPDATES)), [cx, up, cw, ABOUT_UP]));
            }
            cards.push([net, ABOUT_NET]);
            cards.push([done, ABOUT_DONE]);
            // The buttons at the tab's foot, in one row that is as wide as the cards above it:
            // what room is left over is shared out among them, so the last one ends where
            // the cards end.
            // (over them, "Send feedback" in a row of its own)
            let feed = done + ABOUT_DONE + GAP;
            cards.push([feed, ABOUT_FEED]);
            it.push((Item::Link(FEEDBACK), [cx, feed, cw, ABOUT_FEED]));
            let y = feed + ABOUT_FEED + 22.0;
            let mut row: Vec<(Item, f32)> = Vec::new();
            #[cfg(windows)]
            {
                let (item, label) = if crate::installed() { (PItem::Uninstall, "Uninstall") } else { (PItem::Install, "Install") };
                row.push((Item::P(item), chip(label) + 22.0));
            }
            for (i, (label, _)) in LINKS.iter().enumerate().filter(|(i, _)| *i != FEEDBACK) {
                row.push((Item::Link(i), chip(label)));
            }
            if crate::ui::welcome::HERE {
                row.push((Item::Welcome, chip("Show welcome")));
            }
            let gaps = 8.0 * row.len().saturating_sub(1) as f32;
            // (each as wide as its words need at least; should they ever not fit, each gives
            // up the same, so that the row still ends with the cards)
            let more = (cw - gaps - row.iter().map(|(_, w)| *w).sum::<f32>()) / row.len().max(1) as f32;
            let mut x = cx;
            for (item, w) in row {
                it.push((item, [x, y, w + more, 30.0]));
                x += w + more + 8.0;
            }
        }
    }
    (cards, it)
}

/// "1,240 screenshots · 12 whole pages · 37 recordings · since November 2026": only what was
/// done at least once; None before anything was.
pub fn stats_line(st: &crate::config::Stats) -> Option<String> {
    let n = |v: u64| {
        // (thousands apart, as English writes them)
        let d = v.to_string();
        let mut out = String::new();
        for (i, c) in d.chars().enumerate() {
            if i > 0 && (d.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    let mut parts = Vec::new();
    for (v, one, many) in [(st.shots, "screenshot", "screenshots"), (st.pages, "whole page", "whole pages"), (st.recordings, "recording", "recordings")] {
        if v > 0 {
            parts.push(format!("{} {}", n(v), if v == 1 { one } else { many }));
        }
    }
    if parts.is_empty() {
        return None;
    }
    if st.since > 0 {
        // The month and year of a day count since 1970 (the civil calendar, no time zones:
        // a month is all this says).
        let z = (st.since / 86_400) as i64 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        parts.push(format!("since {} {}", MONTHS[(month - 1) as usize], year));
    }
    Some(parts.join(" · "))
}

/// Every clickable part as (item, [x, y, w, h]) in design units.
pub fn items(v: &View, s: f32) -> Vec<(Item, [f32; 4])> {
    let mut out = vec![(Item::Close, [W - P - 24.0, P - 6.0, 28.0, 28.0])];
    for i in 0..TABS.len() {
        out.push((Item::Tab(i), [12.0, TOP + i as f32 * 40.0, SIDE - 24.0, 36.0]));
    }
    out.extend(build(v, s).1);
    out
}

/// A small picture in its box at the left of the row at `y`: lit while its row is pointed at
/// or it plays, and at the moment of its play that `playing` says.
fn picture_box(pm: &mut PixmapMut, v: &View, pst: &setpv::State, playing: Option<(Pv, f32)>, p: Pv, y: f32, s: f32) {
    let (o, cx) = (M * s, content().0);
    let live = playing.map(|(k, _)| k == p).unwrap_or(false) || v.hover.and_then(pv_of) == Some(p);
    let t = playing.filter(|(k, _)| *k == p).map(|(_, t)| t).unwrap_or(1.0);
    let (bx, by) = ((o + (cx + v.slide + 12.0) * s).round(), (o + (y + (PROW - setpv::PH) / 2.0) * s).round());
    fill_rrect(pm, bx, by, setpv::PW * s, setpv::PH * s, 8.0 * s, layer(), la(18));
    setpv::draw(pm, p, pst, bx, by, s, t, if live { ink() } else { muted() });
    stroke_rrect(pm, bx, by, setpv::PW * s, setpv::PH * s, 8.0 * s, 1.0, if live { ACCENT } else { layer() }, if live { 210 } else { la(22) });
}

/// Everything the picture of the Appearance or the Menu tab is made from, but how far the
/// small picture that plays has come: while that is all that changes, the window is not
/// drawn anew for every frame of it (`FRAME`).
#[derive(Clone, PartialEq)]
struct FrameKey {
    view: (usize, Option<Item>, u32, [u32; SWITCHES], u32, u32, Option<Item>),
    size: (i32, i32, u32),
    state: setpv::State,
    behind: u64,
    plays: Pv,
}

thread_local! {
    /// The window as it was last drawn while a small picture played, without that picture:
    /// what it was drawn for, and the pixels. A frame of the play is a copy of it with the
    /// one picture drawn in. (The two tabs show nothing but the settings in `setpv::State`,
    /// the switches and what is pointed at, all of which the key holds.)
    static FRAME: std::cell::RefCell<Option<(FrameKey, Vec<u8>)>> = const { std::cell::RefCell::new(None) };
}

/// Draws the window into a premultiplied BGRA buffer of lw x lh pixels (the window and the
/// room for its shadow). `bd` is the blurred screen behind it.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>) {
    // The small pictures of the Appearance and Menu tabs: which of them plays now.
    let pst = pv_state();
    let playing = pv_step(v, &pst);
    let (cards, its) = build(v, s);
    // While one plays, only its box changes from frame to frame.
    let plays = playing.and_then(|(p, _)| its.iter().find(|(i, _)| matches!(i, Item::Row(_) | Item::MenuSw(_) | Item::Grad) && pv_of(*i) == Some(p)).map(|(_, r)| (p, r[1])));
    let key = plays.map(|(p, _)| FrameKey {
        view: (v.tab, v.hover, v.hover_a.to_bits(), v.knobs.map(f32::to_bits), v.slide.to_bits(), v.height.to_bits(), v.focus),
        size: (lw, lh, s.to_bits()),
        state: pst,
        behind: bd.map(|b| b.data().iter().step_by(61).fold(b.data().len() as u64, |a, &x| a.wrapping_mul(31).wrapping_add(x as u64))).unwrap_or(0),
        plays: p,
    });
    match (&key, plays) {
        (Some(key), Some((p, y))) => {
            let kept = FRAME.with(|f| match f.borrow().as_ref() {
                Some((k, px)) if k == key && px.len() == buf.len() => {
                    buf.copy_from_slice(px);
                    true
                }
                _ => false,
            });
            if !kept {
                draw_all(buf, lw, lh, s, v, bd, &pst, playing, Some(p), &cards, &its);
                FRAME.with(|f| *f.borrow_mut() = Some((key.clone(), buf.to_vec())));
            }
            if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
                picture_box(&mut pm, v, &pst, playing, p, y, s);
            }
        }
        _ => {
            FRAME.with(|f| *f.borrow_mut() = None);
            draw_all(buf, lw, lh, s, v, bd, &pst, playing, None, &cards, &its);
        }
    }
}

/// The whole window; the small picture `skip` is left out (it is drawn in afterwards).
#[allow(clippy::too_many_arguments)]
fn draw_all(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>, pst: &setpv::State, playing: Option<(Pv, f32)>, skip: Option<Pv>, cards: &[[f32; 2]], its: &[(Item, [f32; 4])]) {
    buf.fill(0);
    let (cards, its) = (cards.to_vec(), its.to_vec());
    let (cx, cw) = content();
    // Text is laid on afterwards: (text, x, y, font, colour), in design units.
    let mut labels: Vec<(String, f32, f32, Font, u32)> = Vec::new();
    let mut big: Vec<(String, f32, f32, f32, u32)> = Vec::new();
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
    let keys = panel::key_labels();
    let sync = crate::sync::view();
    // (the tab's content slides in from the side it is shifted to)
    let dx = v.slide;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        let o = M * s;
        let u = |x: f32| o + x * s;
        let hh = shown_height(v, s);
        let bottom = u(hh).round();
        glass::panel(&mut pm, bd, o, o, W * s, bottom - o, 14.0 * s, s, 132);

        // The column of tabs: a darker strip that follows the window's left corners.
        {
            let (x0, y0, x1, y1, r) = (u(0.0) + 1.0, u(0.0) + 1.0, u(SIDE).round(), bottom - 1.0, 13.0 * s);
            let k = r * 0.5523;
            let mut pb = PathBuilder::new();
            pb.move_to(x0 + r, y0);
            pb.line_to(x1, y0);
            pb.line_to(x1, y1);
            pb.line_to(x0 + r, y1);
            pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
            pb.line_to(x0, y0 + r);
            pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(0x000000, la(30)), FillRule::Winding, Transform::identity(), None);
            }
            fill_rect(&mut pm, u(SIDE).round(), u(0.0) + 1.0, 1.0, hh * s - 2.0, layer(), la(20));
        }
        draw_logo(&mut pm, u(18.0), u(16.0), 30.0 * s);
        labels.push(("Skyshot".into(), 56.0, 16.0, Font::Title, ink()));
        labels.push(("Settings".into(), 56.0, 35.0, Font::Small, muted()));
        labels.push((concat!("Version ", env!("CARGO_PKG_VERSION")).into(), 22.0, hh - 30.0, Font::Small, faint()));
        for (i, (name, icon)) in TABS.iter().enumerate() {
            let [x, y, w, h] = [12.0, TOP + i as f32 * 40.0, SIDE - 24.0, 36.0];
            let chosen = v.tab == i;
            if chosen {
                fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 8.0 * s, ACCENT_FILL, 255);
            } else if v.hover == Some(Item::Tab(i)) {
                hover_tile(&mut pm, u(x), u(y), w * s, h * s, 8.0 * s, v.hover_a, false, true, s);
            }
            draw_icon(&mut pm, *icon, u(x + 20.0), u(y + h / 2.0), 17.0 * s, if chosen { 0xffffff } else { muted() });
            labels.push(((*name).into(), x + 40.0, y + (h - th(Font::Body)) / 2.0, Font::Body, if chosen { 0xffffff } else { soft() }));
        }

        // The tab's title and the ×.
        big.push((TABS[v.tab.min(TABS.len() - 1)].0.into(), cx + dx, 20.0, 20.0, ink()));
        if v.hover == Some(Item::Close) {
            hover_tile(&mut pm, u(W - P - 24.0), u(P - 6.0), 28.0 * s, 28.0 * s, 7.0 * s, v.hover_a, true, true, s);
        }
        draw_icon(&mut pm, Icon::Close, u(W - P - 10.0), u(P + 8.0), 14.0 * s, if v.hover == Some(Item::Close) { lit_ink(true) } else { muted() });

        // Cards, and a hairline over every row but a card's first.
        for [y, h] in &cards {
            let top = u(*y).round();
            let height = u(y + h).round() - top;
            fill_rrect(&mut pm, u(cx + dx).round(), top, (cw * s).round(), height, 10.0 * s, layer(), la(13));
            stroke_rrect(&mut pm, u(cx + dx).round(), top, (cw * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
        }
        let line = |pm: &mut PixmapMut, y: f32| {
            if !cards.iter().any(|c| (c[0] - y).abs() < 0.5) {
                fill_rect(pm, u(cx + dx + 12.0), u(y).round(), (cw - 24.0) * s, 1.0, layer(), la(16));
            }
        };
        // A switch at the right of a row, its knob wherever it has come to.
        let switch = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, k: f32| {
            let (sw, sh) = (36.0, 20.0);
            let (sx, sy) = (x + w - 12.0 - sw, y + (h - sh) / 2.0);
            fill_rrect(pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, layer(), la(30));
            stroke_rrect(pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, 1.0, layer(), (la(36) as f32 * (1.0 - k)) as u8);
            fill_rrect(pm, u(sx), u(sy), sw * s, sh * s, 10.0 * s, ACCENT, (255.0 * k) as u8);
            let kx = mix(sx + 10.0, sx + sw - 10.0, k);
            fill_circle(pm, u(kx), u(sy + 10.0), mix(6.0, 6.5, k) * s, muted(), 255);
            fill_circle(pm, u(kx), u(sy + 10.0), mix(6.0, 6.5, k) * s, 0xffffff, (255.0 * k) as u8);
        };
        let button = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, hot: f32| {
            fill_rrect(pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(18));
            stroke_rrect(pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(22));
            hover_tile(pm, u(x), u(y), w * s, h * s, 7.0 * s, hot, false, true, s);
        };

        // The small pictures of the Appearance and Menu tabs, each in its box at the left of
        // its row.
        let cfg = crate::config::get();
        let picture = |pm: &mut PixmapMut, p: Pv, y: f32| {
            if skip != Some(p) {
                picture_box(pm, v, pst, playing, p, y, s);
            }
        };
        if v.tab == LOOK_TAB || v.tab == MENU_TAB {
            // (the rows that are not switches: the picture, the label and the line under it,
            // and the track of the chips)
            for (item, [_, y, _, _]) in &its {
                let Item::Row(p) = *item else { continue };
                let y = *y;
                line(&mut pm, y);
                picture(&mut pm, p, y);
                let (label, sub, off) = match p {
                    Pv::Size => (SIZE.0, SIZE.1, false),
                    // (nothing goes see-through: how solid the far side stays shows nowhere)
                    Pv::Far if cfg.menu_focus == 0 => ("Away from pointer", FAR_OFF_SUB, true),
                    _ => {
                        let row = chips_of(p);
                        (row.label, row.sub, false)
                    }
                };
                labels.push((label.into(), cx + dx + PV_LEFT, y + 8.0, Font::Body, if off { dimmed() } else { soft() }));
                labels.push((sub.into(), cx + dx + PV_LEFT, y + 27.0, Font::Small, if off { dimmed() } else { muted() }));
                if p != Pv::Size {
                    let wide = chips_of(p).wide();
                    fill_rrect(&mut pm, u(cx + dx + cw - 12.0 - wide - 2.0), u(y + (PROW - 26.0) / 2.0 - 2.0), (wide + 4.0) * s, 30.0 * s, 8.0 * s, layer(), la(18));
                }
            }
        }
        if v.tab == LOOK_TAB && PRESETS_HERE {
            // (the head of the presets: what they are, and "Custom" once anything they set
            // was changed by hand)
            labels.push((PRESET_TITLE.into(), cx + dx + 12.0, TOP + (PRESET_HEAD - th(Font::Body)) / 2.0 + 1.0, Font::Body, soft()));
            labels.push((PRESET_SUB.into(), cx + dx + 12.0 + tw(PRESET_TITLE, Font::Body) + 10.0, TOP + (PRESET_HEAD - th(Font::Small)) / 2.0 + 2.0, Font::Small, muted()));
            if preset_now().is_none() {
                let (pw_, ph_) = (tw("Custom", Font::Small) + 18.0, 20.0);
                let (px, py) = (cx + dx + cw - 12.0 - pw_, TOP + (PRESET_HEAD - ph_) / 2.0 + 2.0);
                fill_rrect(&mut pm, u(px), u(py), pw_ * s, ph_ * s, ph_ / 2.0 * s, ACCENT, 40);
                stroke_rrect(&mut pm, u(px), u(py), pw_ * s, ph_ * s, ph_ / 2.0 * s, 1.0, ACCENT, 130);
                labels.push(("Custom".into(), px + 9.0, py + (ph_ - th(Font::Small)) / 2.0, Font::Small, tool_ink()));
            }
        }
        if v.tab == KEYS_TAB {
            for (i, (title, sub, icon, tint)) in panel::shortcut_acts().enumerate() {
                let y = TOP + i as f32 * KEY_ROW;
                line(&mut pm, y);
                // (the pastels are for dark glass: on the light theme, the same hues darker)
                let tint = tinted(*tint);
                fill_rrect(&mut pm, u(cx + dx + 12.0), u(y + (KEY_ROW - 28.0) / 2.0), 28.0 * s, 28.0 * s, 7.0 * s, tint, 46);
                draw_icon(&mut pm, *icon, u(cx + dx + 26.0), u(y + KEY_ROW / 2.0), 16.0 * s, tint);
                labels.push(((*title).into(), cx + dx + 50.0, y + 3.0, Font::Body, soft()));
                labels.push(((*sub).into(), cx + dx + 50.0, y + 21.0, Font::Small, muted()));
            }
            let y = TOP + panel::shortcut_acts().count() as f32 * KEY_ROW + GAP;
            labels.push(("Click a shortcut, then press the new keys".into(), cx + dx + 2.0, y + (28.0 - th(Font::Small)) / 2.0, Font::Small, faint()));
            // The keys of an open capture: what each does, then its keys, three across.
            let [fy, _] = fixed_keys();
            labels.push(("In a capture".into(), cx + dx + 2.0, fy - 20.0, Font::Small, faint()));
            let all = crate::ui::overlay::capture_keys();
            for (i, (name, k)) in all.iter().copied().enumerate() {
                let (col, x) = fixed_col(i, all.len(), cw);
                let (x, y) = (cx + dx + 12.0 + x, fy + 8.0 + (i / 3) as f32 * FIXED_ROW);
                let k = crate::ui::keys(k);
                let kw = tw(&k, Font::Small);
                labels.push((crate::ui::panel::fit_end(name, col - kw - 22.0, Font::Small, s), x, y + (FIXED_ROW - th(Font::Small)) / 2.0, Font::Small, muted()));
                labels.push((k, x + col - 14.0 - kw, y + (FIXED_ROW - th(Font::Small)) / 2.0, Font::Small, soft()));
            }
        }
        if v.tab == DEVICES_TAB {
            if sync.in_group {
                let mut rows: Vec<(String, &str, bool)> = vec![(sync.name.clone(), "This computer", true)];
                rows.extend(sync.peers.iter().map(|p| (p.name.clone(), if p.connected { "Connected" } else { "Not connected" }, p.connected)));
                for (n, (name, state, lit)) in rows.iter().take(5).enumerate() {
                    let y = TOP + 4.0 + n as f32 * 38.0;
                    if n > 0 {
                        line(&mut pm, y);
                    }
                    draw_icon(&mut pm, Icon::Monitor, u(cx + dx + 24.0), u(y + 19.0), 16.0 * s, muted());
                    labels.push((fit_end(name, cw - 190.0, Font::Body, s), cx + dx + 44.0, y + (38.0 - th(Font::Body)) / 2.0, Font::Body, soft()));
                    let sw = tw(state, Font::Small);
                    labels.push(((*state).into(), cx + dx + cw - 14.0 - sw, y + (38.0 - th(Font::Small)) / 2.0, Font::Small, muted()));
                    fill_circle(&mut pm, u(cx + dx + cw - 24.0 - sw), u(y + 19.0), 3.5 * s, if *lit { 0x34c759 } else { 0x8e8e93 }, 255);
                }
            } else {
                draw_icon(&mut pm, Icon::Monitor, u(cx + dx + 26.0), u(TOP + 42.0), 20.0 * s, muted());
                labels.push(("This computer is not in a group".into(), cx + dx + 52.0, TOP + 22.0, Font::Body, soft()));
                labels.push(("In a group, what you copy goes to your other computers".into(), cx + dx + 52.0, TOP + 43.0, Font::Small, muted()));
            }
        }
        if v.tab == ABOUT_TAB {
            draw_logo(&mut pm, u(cx + dx + 4.0), u(TOP + 4.0), 72.0 * s);
            big.push(("Skyshot".into(), cx + dx + 94.0, TOP + 12.0, 26.0, ink()));
            labels.push((concat!("Version ", env!("CARGO_PKG_VERSION"), " · free and open source (GPL-3.0)").into(), cx + dx + 94.0, TOP + 50.0, Font::Small, muted()));
            let [up, net, done] = about_cards();
            if crate::ui::store_copy() {
                labels.push(("Updates".into(), cx + dx + 12.0, up + 6.0, Font::Body, soft()));
                labels.push(("The Microsoft Store keeps Skyshot up to date".into(), cx + dx + 12.0, up + 25.0, Font::Small, muted()));
            }
            draw_icon(&mut pm, Icon::Info, u(cx + dx + 24.0), u(net + 22.0), 16.0 * s, muted());
            labels.push(("On the network".into(), cx + dx + 44.0, net + 10.0, Font::Body, soft()));
            let (l1, l2) = if crate::ui::store_copy() {
                ("Skyshot uses your local network only to find and pair", "your own computers. No account, no server.")
            } else {
                ("Skyshot asks GitHub for a newer version, and uses your local network", "to find and pair your own computers. No account, no server.")
            };
            labels.push((l1.into(), cx + dx + 44.0, net + 32.0, Font::Small, muted()));
            labels.push((l2.into(), cx + dx + 44.0, net + 50.0, Font::Small, muted()));
            // What was done with Skyshot on this computer: a number for each kind, side by
            // side, and since when; before anything was done, a line that says so.
            let st = crate::config::get().stats;
            let tiles = stats_tiles(&st);
            labels.push(("On this computer".into(), cx + dx + 14.0, done + 10.0, Font::Small, muted()));
            if let Some(since) = stats_line(&st).and_then(|l| l.rsplit(" · ").next().filter(|p| p.starts_with("since ")).map(|p| p.to_string())) {
                labels.push((since.clone(), cx + dx + cw - 14.0 - tw(&since, Font::Small), done + 10.0, Font::Small, faint()));
            }
            if tiles.is_empty() {
                labels.push(("What you capture is counted here.".into(), cx + dx + 14.0, done + 48.0, Font::Body, faint()));
            }
            let col = (cw - 28.0) / 3.0;
            for (i, (n, what)) in tiles.iter().enumerate() {
                let x = cx + dx + 14.0 + i as f32 * col;
                if i > 0 {
                    fill_rect(&mut pm, u(x - 8.0), u(done + 38.0), 1.0, 46.0 * s, layer(), la(18));
                }
                big.push((n.clone(), x, done + 34.0, 26.0, ink()));
                labels.push(((*what).into(), x, done + 70.0, Font::Small, muted()));
            }
        }

        // What the keyboard has reached: a ring round it.
        if let Some((_, [x, y, w, h])) = its.iter().find(|(i, _)| v.focus == Some(*i)) {
            stroke_rrect(&mut pm, u(*x + dx - 2.0), u(*y - 2.0), (w + 4.0) * s, (h + 4.0) * s, 9.0 * s, (2.0 * s).max(1.0), ACCENT, 230);
        }
        for (item, [x, y, w, h]) in &its {
            let (x, y, w, h) = (*x + dx, *y, *w, *h);
            let hot = if v.hover == Some(*item) { v.hover_a } else { 0.0 };
            let row_light = |pm: &mut PixmapMut| {
                hover_tile(pm, u(x + 4.0), u(y + 4.0), (w - 8.0) * s, (h - 8.0) * s, 7.0 * s, hot, false, false, s);
            };
            match item {
                Item::P(PItem::Toggle(i)) => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    if *i == UPDATES {
                        labels.push((TOGGLES[*i].into(), x + 12.0, y + 6.0, Font::Body, soft()));
                        let room = its.iter().find(|(it, _)| *it == Item::P(PItem::CheckNow)).map(|(_, r)| r[0] + dx - 8.0 - (x + 12.0)).unwrap_or(w);
                        labels.push((fit_end(&crate::update::status(), room, Font::Small, s), x + 12.0, y + 25.0, Font::Small, if crate::update::checking() { ACCENT } else { muted() }));
                    } else {
                        labels.push((TOGGLES[*i].into(), x + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, soft()));
                    }
                    switch(&mut pm, x, y, w, h, v.knobs[*i]);
                }
                Item::MenuSize => {
                    let n = menu_size_shown();
                    let num = format!("{n} %");
                    labels.push((num.clone(), x - 10.0 - tw(&num, Font::Body), y + (h - th(Font::Body)) / 2.0, Font::Body, ink()));
                    let (x0, x1, cy) = (x + SLIDER_PAD, x + w - SLIDER_PAD, y + h / 2.0);
                    let at = x0 + (x1 - x0) * (n - MENU_SIZE_MIN) as f32 / (MENU_SIZE_MAX - MENU_SIZE_MIN) as f32;
                    fill_rrect(&mut pm, u(x0), u(cy - 2.0), (x1 - x0) * s, 4.0 * s, 2.0 * s, layer(), la(40));
                    fill_rrect(&mut pm, u(x0), u(cy - 2.0), (at - x0).max(0.0) * s, 4.0 * s, 2.0 * s, ACCENT, 255);
                    // (a small mark where 100 % is, the size it was made at)
                    let mid = x0 + (x1 - x0) * (100 - MENU_SIZE_MIN) as f32 / (MENU_SIZE_MAX - MENU_SIZE_MIN) as f32;
                    fill_rect(&mut pm, u(mid) - 0.5 * s, u(cy + 6.0), 1.0 * s, 4.0 * s, layer(), la(70));
                    fill_circle(&mut pm, u(at), u(cy), (7.0 + 1.5 * hot) * s, 0xffffff, 255);
                }
                Item::HistoryKeep => {
                    row_light(&mut pm);
                    labels.push(("Keep the clipboard history after a restart".into(), x + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, soft()));
                    switch(&mut pm, x, y, w, h, v.knobs[HISTORY_KEEP]);
                }
                Item::HistoryMax => {
                    line(&mut pm, y);
                    let n = history_max_shown();
                    // (a number under what the history holds says, before it is let go, how
                    // many older entries it will remove)
                    let sliding = SLIDING.load(std::sync::atomic::Ordering::SeqCst) != 0;
                    let goes = if sliding && n < crate::history::max_items() {
                        let (texts, pictures) = crate::history::counts();
                        (texts + pictures).saturating_sub(n)
                    } else {
                        0
                    };
                    let (label, rgb) = if goes > 0 { (format!("Removes {goes} older"), RED) } else { ("Entries kept".to_string(), soft()) };
                    labels.push((label, cx + dx + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, rgb));
                    // The number, then the track with its filled part and the knob.
                    let num = n.to_string();
                    labels.push((num.clone(), x - 10.0 - tw(&num, Font::Body), y + (h - th(Font::Body)) / 2.0, Font::Body, ink()));
                    let (x0, x1, cy) = (x + SLIDER_PAD, x + w - SLIDER_PAD, y + h / 2.0);
                    let at = x0 + (x1 - x0) * history_max_along(n);
                    fill_rrect(&mut pm, u(x0), u(cy - 2.0), (x1 - x0) * s, 4.0 * s, 2.0 * s, layer(), la(40));
                    fill_rrect(&mut pm, u(x0), u(cy - 2.0), (at - x0).max(0.0) * s, 4.0 * s, 2.0 * s, ACCENT, 255);
                    fill_circle(&mut pm, u(at), u(cy), (7.0 + 1.5 * hot) * s, 0xffffff, 255);
                }
                Item::ShareClip | Item::SharePictures | Item::SharePins => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    let (title, sub, k) = match item {
                        Item::ShareClip => ("Share copied text", "What you copy here can be pasted on the others", v.knobs[SHARE_CLIP]),
                        Item::SharePictures => ("Share copied screenshots", "Screenshots you copy go to the others too", v.knobs[SHARE_PICTURES]),
                        _ => ("Show pictures pinned from my other computers", "They can pin a picture on this screen", v.knobs[SHARE_PINS]),
                    };
                    labels.push((title.into(), x + 12.0, y + 5.0, Font::Body, soft()));
                    labels.push((sub.into(), x + 12.0, y + 24.0, Font::Small, muted()));
                    switch(&mut pm, x, y, w, h, k);
                }
                Item::Guides => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    labels.push(("Guide lines and a magnifier while selecting".into(), x + 12.0, y + (h - th(Font::Body)) / 2.0, Font::Body, soft()));
                    switch(&mut pm, x, y, w, h, v.knobs[GUIDES]);
                }
                Item::DesktopMenu => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    labels.push((DESKTOP_TITLE.into(), x + 12.0, y + 5.0, Font::Body, soft()));
                    for (k, l) in desktop_lines(s).0.into_iter().enumerate() {
                        labels.push((l, x + 12.0, y + 24.0 + k as f32 * 16.0, Font::Small, muted()));
                    }
                    switch(&mut pm, x, y, w, h, v.knobs[DESKTOP_SW]);
                }
                Item::Grad => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    picture(&mut pm, Pv::Grad, y);
                    labels.push((GRAD.0.into(), x + PV_LEFT, y + 8.0, Font::Body, soft()));
                    labels.push((GRAD.1.into(), x + PV_LEFT, y + 27.0, Font::Small, muted()));
                    switch(&mut pm, x, y, w, h, v.knobs[GRAD_SW]);
                }
                Item::Preset(i) => {
                    // A preset: its menu drawn small, its name, what it is. The one the
                    // settings are now is ringed in blue.
                    let pre = crate::config::PRESETS[*i as usize];
                    let chosen = preset_now() == Some(*i as usize);
                    if chosen {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 9.0 * s, ACCENT, 46);
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 9.0 * s, 1.5 * s, ACCENT, 255);
                    } else {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 9.0 * s, layer(), la(18));
                        stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 9.0 * s, 1.0, layer(), la(22));
                        hover_tile(&mut pm, u(x), u(y), w * s, h * s, 9.0 * s, hot, false, true, s);
                    }
                    setpv::draw_preset(&mut pm, pre.capture_menu, pre.menu_grad, u(x + 4.0), u(y + (h - setpv::PH) / 2.0), s, if chosen || hot > 0.5 { ink() } else { soft() });
                    let tx = x + 4.0 + setpv::PRESET_W + 4.0;
                    labels.push((pre.name.into(), tx, y + 9.0, Font::Body, ink()));
                    labels.push((fit_end(pre.sub, x + w - 6.0 - tx, Font::Small, s), tx, y + 28.0, Font::Small, muted()));
                }
                Item::Row(_) => {}
                Item::Menu(_) | Item::Look(_) | Item::Focus(_) | Item::Far(_) | Item::Count(_) => {
                    let c = crate::config::get();
                    let (chosen, name) = match item {
                        Item::Count(i) => (c.countdown.min(2) == *i, crate::ui::overlay::count::STYLES[*i as usize].to_string()),
                        Item::Menu(i) => (c.capture_menu.min(2) == *i, MENUS[*i as usize].to_string()),
                        Item::Look(i) => (c.menu_look.min(1) == *i, LOOKS[*i as usize].to_string()),
                        Item::Focus(i) => (c.menu_focus.min(3) == *i, FOCUSES[*i as usize].to_string()),
                        Item::Far(i) => {
                            let v = FARS[*i as usize];
                            // (the stored value, or the nearest chip to it)
                            let near = FARS.iter().min_by_key(|f| (**f as i32 - c.menu_far as i32).abs()).copied() == Some(v);
                            (near, format!("{v} %"))
                        }
                        _ => (false, String::new()),
                    };
                    if chosen {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, ACCENT_FILL, 255);
                    } else {
                        hover_tile(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, hot, false, true, s);
                    }
                    labels.push((name.clone(), x + (w - tw(&name, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if chosen { 0xffffff } else { soft() }));
                }
                Item::MenuSw(i) => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    let (title, sub) = MENU_SWITCHES[*i as usize];
                    // (with the toolbar chosen, what only the rings have is dimmed and says so;
                    // it can still be set, for the ring chosen later)
                    let off = dimmed_row(*item, crate::config::get().capture_menu);
                    if let Some(p) = pv_of(*item) {
                        picture(&mut pm, p, y);
                    }
                    labels.push((title.into(), x + PV_LEFT, y + 8.0, Font::Body, if off { dimmed() } else { soft() }));
                    labels.push((if off { RING_ONLY_SUB } else { sub }.into(), x + PV_LEFT, y + 27.0, Font::Small, if off { dimmed() } else { muted() }));
                    switch(&mut pm, x, y, w, h, v.knobs[MENU_SW + *i as usize] * if off { 0.45 } else { 1.0 });
                }
                Item::P(PItem::Theme(i)) => {
                    let chosen = theme() as usize == *i;
                    if chosen {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, ACCENT_FILL, 255);
                    } else {
                        hover_tile(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, hot, false, true, s);
                    }
                    labels.push((THEMES[*i].into(), x + (w - tw(THEMES[*i], Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if chosen { 0xffffff } else { soft() }));
                }
                Item::P(PItem::CheckNow) => {
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, layer(), la(16) + ((la(36) - la(16)) as f32 * hot) as u8);
                    if crate::update::checking() {
                        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
                        draw_spinner(&mut pm, u(x + 14.0), u(y + h / 2.0), 5.0 * s, (t % 900) as f32 / 900.0 * std::f32::consts::TAU, (1.6 * s).max(1.0), ACCENT);
                        labels.push(("Checking".into(), x + 24.0, y + (h - th(Font::Small)) / 2.0, Font::Small, muted()));
                    } else {
                        let label = if crate::ui::store_copy() { "Open Store" } else { "Check now" };
                        labels.push((label.into(), x + (w - tw(label, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                    }
                }
                Item::P(PItem::Folder(i)) => {
                    line(&mut pm, y);
                    row_light(&mut pm);
                    let (title, icon) = panel::FOLDERS[*i];
                    draw_icon(&mut pm, icon, u(x + 26.0), u(y + h / 2.0), 18.0 * s, muted());
                    labels.push((title.into(), x + 50.0, y + 8.0, Font::Body, soft()));
                    labels.push((fit(&panel::folder(*i).to_string_lossy(), w - 50.0 - 72.0 - 30.0, s), x + 50.0, y + 27.0, Font::Small, muted()));
                }
                Item::P(PItem::Change(_)) => {
                    button(&mut pm, x, y, w, h, hot);
                    labels.push(("Change".into(), x + (w - tw("Change", Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                }
                Item::P(PItem::Key(i)) => {
                    let waiting = panel::capturing() == Some(*i);
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, if waiting { ACCENT_FILL } else { layer() }, if waiting { 255 } else { la(18) + ((la(40) - la(18)) as f32 * hot) as u8 });
                    stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 6.0 * s, 1.0, layer(), la(24));
                    let k = keys[*i].as_str();
                    labels.push((k.into(), x + (w - tw(k, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, if waiting { 0xffffff } else { ink() }));
                }
                Item::Link(i) if *i == FEEDBACK => {
                    // (a row as the switches' rows: what it is, where it leads, and the mark
                    // of a link that opens in the browser)
                    row_light(&mut pm);
                    draw_icon(&mut pm, Icon::Callout, u(x + 24.0), u(y + h / 2.0), 16.0 * s, muted());
                    labels.push((LINKS[FEEDBACK].0.into(), x + 44.0, y + 5.0, Font::Body, soft()));
                    labels.push((FEEDBACK_SUB.into(), x + 44.0, y + 24.0, Font::Small, muted()));
                    draw_icon_turned(&mut pm, Icon::Arrow, u(x + w - 24.0), u(y + h / 2.0), 14.0 * s, if hot > 0.5 { ink() } else { muted() }, 0.0);
                }
                Item::ResetKeys | Item::Link(_) | Item::Welcome | Item::P(PItem::Install) | Item::P(PItem::Uninstall) => {
                    button(&mut pm, x, y, w, h, hot);
                    let label = match item {
                        Item::ResetKeys => "Reset to defaults",
                        Item::Link(i) => LINKS[*i].0,
                        Item::Welcome => "Show welcome",
                        Item::P(PItem::Install) => "Install",
                        _ => "Uninstall",
                    };
                    let icon = match item {
                        Item::P(PItem::Install) => Some(Icon::Install),
                        Item::P(PItem::Uninstall) => Some(Icon::Trash),
                        _ => None,
                    };
                    let lw_ = tw(label, Font::Small) + if icon.is_some() { 22.0 } else { 0.0 };
                    let tx = x + (w - lw_) / 2.0;
                    if let Some(ic) = icon {
                        draw_icon(&mut pm, ic, u(tx + 8.0), u(y + h / 2.0), 16.0 * s, muted());
                    }
                    labels.push((label.into(), tx + if icon.is_some() { 22.0 } else { 0.0 }, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                }
                Item::OpenDevices => {
                    hover_tile(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, hot, false, true, s);
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, ACCENT_FILL, 255);
                    if hot > 0.0 {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 0xffffff, (FILL_LIT as f32 * hot) as u8);
                    }
                    let t = if sync.in_group { "Manage devices" } else { "Set up devices" };
                    labels.push((t.into(), x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, 0xffffff));
                }
                _ => {}
            }
        }
    }
    let o = M * s;
    for (t, x, y, font, rgb) in labels {
        text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, font, rgb, 255, s);
    }
    for (t, x, y, px, rgb) in big {
        text::draw_px(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, &t, px * s, rgb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the toolbar chosen, the two switches only the rings have are dimmed; the rest of
    /// the tab serves the toolbar too and stays as it is. With a ring chosen nothing is dimmed.
    #[test]
    fn what_only_the_rings_have_is_dimmed_for_the_toolbar() {
        let v = View { tab: MENU_TAB, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let its = items(&v, 1.0);
        let dim: Vec<Item> = its.iter().map(|(i, _)| *i).filter(|i| dimmed_row(*i, 0)).collect();
        assert_eq!(dim, [Item::MenuSw(0), Item::MenuSw(1)]);
        assert_eq!((MENU_SWITCHES[0].0, MENU_SWITCHES[1].0), ("Names on the ring", "Shortcuts in the middle"));
        for menu in [1, 2] {
            assert!(its.iter().all(|(i, _)| !dimmed_row(*i, menu)));
        }
        // (see-through, the far side, the favourite and the order work on the toolbar)
        for i in [Item::Focus(1), Item::Far(2), Item::MenuSw(2), Item::MenuSw(3), Item::Menu(0), Item::Look(1), Item::MenuSize] {
            assert!(!dimmed_row(i, 0), "{i:?}");
        }
    }

    fn view(tab: usize) -> View {
        View { tab, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None }
    }

    /// Every word of the Appearance and Menu tabs has its room: the names in their chips, the
    /// labels and the lines under them between the picture and the chips or the switch, the
    /// presets' words in their tiles. And the ring kinds keep their names, Look its own.
    #[test]
    fn the_words_of_the_appearance_and_menu_tabs_fit() {
        assert_eq!(MENUS, ["Toolbar", "Ring with tools", "Compact ring"]);
        assert_eq!(LOOKS, ["Glass", "Halo"]);
        assert_eq!(chips_of(Pv::Look).label, "Look");
        let (cx, cw) = content();
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let wide = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
            for pv in [Pv::Theme, Pv::Look, Pv::Menu, Pv::See, Pv::Far, Pv::Count] {
                let row = chips_of(pv);
                for (name, chip) in &row.chips {
                    assert!(wide(name, Font::Small) <= chip - 8.0, "{name} in a chip of {chip} at {s}: {}", wide(name, Font::Small));
                }
                // (between the picture and the chips' track, 8 units clear of it)
                let room = cw - PV_LEFT - row.wide() - 2.0 - 12.0 - 8.0;
                for (t, f) in [(row.label, Font::Body), (row.sub, Font::Small)].into_iter().chain((pv == Pv::Far).then_some((FAR_OFF_SUB, Font::Small))) {
                    assert!(wide(t, f) <= room, "{t} at {s}: {} in {room}", wide(t, f));
                }
            }
            // (the size: left of its number and its slider)
            let room = cw - PV_LEFT - 12.0 - 190.0 - 10.0 - wide("150 %", Font::Body) - 8.0;
            assert!(wide(SIZE.0, Font::Body) <= room && wide(SIZE.1, Font::Small) <= room);
            for (title, sub) in MENU_SWITCHES.iter().copied().chain([("", RING_ONLY_SUB), GRAD]) {
                let room = cw - PV_LEFT - (12.0 + 36.0 + 12.0);
                assert!(wide(title, Font::Body) <= room && wide(sub, Font::Small) <= room, "{title}: {sub} at {s}");
            }
            // (the presets: each tile's name and words beside its picture; the head's words
            // left of "Custom")
            if PRESETS_HERE {
                let its = build(&view(LOOK_TAB), s).1;
                for (i, p) in crate::config::PRESETS.iter().enumerate() {
                    let r = its.iter().find(|(it, _)| *it == Item::Preset(i as u8)).expect("a preset").1;
                    let room = r[2] - 4.0 - setpv::PRESET_W - 4.0 - 6.0;
                    assert!(wide(p.name, Font::Body) <= room && wide(p.sub, Font::Small) <= room, "{} at {s}: {} in {room}", p.sub, wide(p.sub, Font::Small));
                    assert!(r[0] >= cx + 12.0 - 0.5 && r[0] + r[2] <= cx + cw - 12.0 + 0.5);
                }
                let head = 12.0 + wide(PRESET_TITLE, Font::Body) + 10.0 + wide(PRESET_SUB, Font::Small);
                assert!(head <= cw - 12.0 - (wide("Custom", Font::Small) + 18.0) - 8.0, "the head at {s}");
            }
        }
    }

    /// The tabs: Appearance and Menu are two, each with an icon of its own, and no two tabs
    /// share one.
    #[test]
    fn appearance_and_menu_are_two_tabs_with_icons_of_their_own() {
        assert_eq!(TABS.map(|t| t.0), ["General", "Capture", "Appearance", "Menu", "Shortcuts", "Devices", "About"]);
        assert_eq!((TABS[LOOK_TAB].0, TABS[MENU_TAB].0, TABS[KEYS_TAB].0, TABS[DEVICES_TAB].0, TABS[ABOUT_TAB].0), ("Appearance", "Menu", "Shortcuts", "Devices", "About"));
        assert!(TABS[LOOK_TAB].1 != Icon::Spot && TABS[MENU_TAB].1 != Icon::Spot, "an icon of its own, not the Spotlight tool's");
        assert!(TABS.iter().enumerate().all(|(i, a)| TABS.iter().skip(i + 1).all(|b| a.1 != b.1)));
    }

    /// What is on which of the two: Appearance has the presets on top, then the theme, Look
    /// and the size; Menu has the menu's kind, see-through and its far side, the switches,
    /// graduated sizes and the countdown. Nothing is on both, and nothing was lost.
    #[test]
    fn each_of_the_two_tabs_has_its_rows_in_order() {
        let tops = |tab: usize, of: &dyn Fn(Item) -> bool| build(&view(tab), 1.0).1.iter().filter(|(i, _)| of(*i)).map(|(_, r)| r[1]).fold(f32::MAX, f32::min);
        let has = |tab: usize, of: &dyn Fn(Item) -> bool| build(&view(tab), 1.0).1.iter().any(|(i, _)| of(*i));
        // Appearance, top to bottom.
        let order: [&dyn Fn(Item) -> bool; 4] = [&|i| matches!(i, Item::Preset(_)), &|i| matches!(i, Item::P(PItem::Theme(_))), &|i| matches!(i, Item::Look(_)), &|i| i == Item::MenuSize];
        let ys: Vec<f32> = order.iter().filter(|of| has(LOOK_TAB, **of)).map(|of| tops(LOOK_TAB, *of)).collect();
        assert_eq!(ys.len(), if PRESETS_HERE { 4 } else { 3 });
        assert!(ys.windows(2).all(|w| w[0] < w[1]), "{ys:?}");
        assert_eq!(build(&view(LOOK_TAB), 1.0).1.iter().filter(|(i, _)| matches!(i, Item::Preset(_))).count(), if PRESETS_HERE { 3 } else { 0 });
        assert_eq!(build(&view(LOOK_TAB), 1.0).1.iter().filter(|(i, _)| matches!(i, Item::P(PItem::Theme(_)))).count(), 3);
        // Menu, top to bottom.
        let order: [&dyn Fn(Item) -> bool; 9] = [
            &|i| matches!(i, Item::Menu(_)),
            &|i| matches!(i, Item::Focus(_)),
            &|i| matches!(i, Item::Far(_)),
            &|i| i == Item::MenuSw(0),
            &|i| i == Item::MenuSw(1),
            &|i| i == Item::MenuSw(2),
            &|i| i == Item::MenuSw(3),
            &|i| i == Item::Grad,
            &|i| matches!(i, Item::Count(_)),
        ];
        let ys: Vec<f32> = order.iter().filter(|of| has(MENU_TAB, **of)).map(|of| tops(MENU_TAB, *of)).collect();
        assert_eq!(ys.len(), if crate::ui::overlay::DELAYS { 9 } else { 8 });
        assert!(ys.windows(2).all(|w| w[0] < w[1]), "{ys:?}");
        // (each on its own tab only; the countdown is no longer on Capture)
        let look_only: &dyn Fn(Item) -> bool = &|i| matches!(i, Item::Preset(_) | Item::P(PItem::Theme(_)) | Item::Look(_) | Item::MenuSize);
        let menu_only: &dyn Fn(Item) -> bool = &|i| matches!(i, Item::Menu(_) | Item::Focus(_) | Item::Far(_) | Item::MenuSw(_) | Item::Grad | Item::Count(_));
        for tab in 0..TABS.len() {
            assert_eq!(has(tab, look_only), tab == LOOK_TAB, "tab {tab}");
            assert_eq!(has(tab, menu_only), tab == MENU_TAB, "tab {tab}");
        }
        // (and nothing scrolls: both are within the window, as every tab)
        for tab in [LOOK_TAB, MENU_TAB] {
            assert!(tab_height(&view(tab), 1.0) <= H);
        }
    }

    /// Every row of the two tabs has its small picture: its box lies in the row, left of the
    /// words, and the chips and the switch never reach it. Pointing anywhere in the row is
    /// pointing at its picture.
    #[test]
    fn every_row_has_its_picture_and_the_whole_row_points_at_it() {
        let (cx, cw) = content();
        for tab in [LOOK_TAB, MENU_TAB] {
            let its = build(&view(tab), 1.0).1;
            let mut seen = Vec::new();
            for (item, r) in &its {
                let Some(p) = pv_of(*item) else { continue };
                assert!(pvs_of(tab).contains(&p), "{p:?} is not of tab {tab}");
                // (a chip or the slider leaves the picture and the words their room)
                if !matches!(item, Item::Row(_) | Item::MenuSw(_) | Item::Grad) {
                    assert!(r[0] >= cx + PV_LEFT + 60.0, "{item:?} reaches the words: {r:?}");
                }
                if matches!(item, Item::Row(_) | Item::MenuSw(_) | Item::Grad) {
                    assert_eq!((r[0], r[2], r[3]), (cx, cw, PROW), "{item:?}");
                    assert!(PROW >= setpv::PH + 8.0);
                    seen.push(p);
                }
            }
            assert_eq!(seen.len(), pvs_of(tab).len(), "tab {tab}: {seen:?}");
            assert!(pvs_of(tab).iter().all(|p| seen.contains(p)));
            // (a chip wins over its row where it lies; beside it, the row)
            let at = |x: f32, y: f32| its.iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| *i);
            for (item, r) in its.iter().filter(|(i, _)| matches!(i, Item::Look(_) | Item::Menu(_) | Item::Focus(_) | Item::Far(_) | Item::Count(_) | Item::P(PItem::Theme(_)))) {
                assert_eq!(at(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(*item));
                assert_eq!(at(cx + 30.0, r[1] + r[3] / 2.0).and_then(pv_of), pv_of(*item));
                assert!(matches!(at(cx + 30.0, r[1] + r[3] / 2.0), Some(Item::Row(_))));
            }
        }
        // (the row of a picture is not something Tab stops at)
        assert!(!focusable(&view(MENU_TAB), 1.0).iter().any(|i| matches!(i, Item::Row(_))));
        assert_eq!(pvs_of(0).len() + pvs_of(1).len() + pvs_of(ABOUT_TAB).len(), 0);
    }

    /// One picture plays at a time, once: when its row comes under the pointer, or when its
    /// value changes; then all are stills again. With less motion asked for, stills only.
    #[test]
    fn one_picture_plays_once_when_its_row_is_pointed_at_or_changed() {
        if !PREVIEWS_MOVE {
            return;
        }
        // (on a clock of its own, which stands still between the steps)
        let t0 = std::time::Instant::now();
        let at = std::cell::Cell::new(0u64);
        let less = std::cell::Cell::new(false);
        let set_film_time = |us: Option<u64>| at.set(us.unwrap_or(0));
        let pv_step = |v: &View, st: &setpv::State| pv_step_at(v, st, t0 + std::time::Duration::from_micros(at.get()), less.get());
        pv_reset();
        let mut st = setpv::State::of(&crate::config::Config::default());
        let mut v = view(MENU_TAB);
        assert_eq!(pv_step(&v, &st), None);
        assert!(!animating());
        // Pointed at: it starts, and goes on while the pointer stays.
        v.hover = Some(Item::Focus(2));
        assert_eq!(pv_step(&v, &st), Some((Pv::See, 0.0)));
        assert!(animating());
        set_film_time(Some(800_000));
        let (k, t) = pv_step(&v, &st).expect("still playing");
        assert_eq!(k, Pv::See);
        assert!((t - 0.8 / Pv::See.secs()).abs() < 0.01);
        // Another row pointed at: that one plays, and only that one.
        v.hover = Some(Item::MenuSw(3));
        assert_eq!(pv_step(&v, &st), Some((Pv::Order, 0.0)));
        // Over: stills, and it does not start again while the pointer rests there.
        set_film_time(Some(800_000 + 1_100_000));
        assert_eq!(pv_step(&v, &st), None);
        assert!(!animating());
        set_film_time(Some(5_000_000));
        assert_eq!(pv_step(&v, &st), None);
        // A value changed (wherever the pointer is): its picture plays.
        st.fav = !st.fav;
        assert_eq!(pv_step(&v, &st), Some((Pv::Fav, 0.0)));
        set_film_time(Some(5_500_000));
        assert_eq!(pv_step(&v, &st).map(|p| p.0), Some(Pv::Fav));
        // A preset changes several at once: one plays, the first of the tab's.
        (st.menu, st.focus, st.grad, st.count) = (2, 3, !st.grad, 2);
        assert_eq!(pv_step(&v, &st), Some((Pv::Menu, 0.0)));
        // The other tab: what played here is not carried there, and a change made before
        // the tab was shown does not play on it.
        let look = view(LOOK_TAB);
        st.look = 1;
        assert_eq!(pv_step(&look, &st), None);
        st.look = 0;
        assert_eq!(pv_step(&look, &st), Some((Pv::Look, 0.0)));
        // The size being dragged does not play: its still follows the slider.
        set_film_time(Some(9_000_000));
        assert_eq!(pv_step(&look, &st), None);
        st.size = 120;
        assert_eq!(pv_step(&look, &st), None);
        // Less motion: nothing plays, pointed at or changed.
        less.set(true);
        let mut v = view(MENU_TAB);
        assert_eq!(pv_step(&v, &st), None);
        v.hover = Some(Item::Row(Pv::Menu));
        st.menu = 0;
        assert_eq!(pv_step(&v, &st), None);
        assert!(!animating());
        set_film_time(None);
        pv_reset();
    }

    /// While a picture plays the window is not drawn anew for every frame: what is kept and
    /// has the one picture drawn in is, to the pixel, the window drawn in full.
    #[test]
    fn a_frame_of_a_playing_picture_is_the_window_drawn_in_full() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let s = 1.0;
        let (lw, lh) = (((W + 2.0 * M) * s) as i32, ((H + 2.0 * M) * s) as i32);
        let mut last = Ok(());
        for _ in 0..6 {
            let th = theme();
            last = (|| {
                for (tab, p) in [(MENU_TAB, Pv::See), (MENU_TAB, Pv::Fav), (LOOK_TAB, Pv::Look), (LOOK_TAB, Pv::Theme)] {
                    let v = View { hover: Some(Item::Row(Pv::Menu)), ..view(tab) };
                    let pst = pv_state();
                    let (cards, its) = build(&v, s);
                    let mut kept = vec![0u8; (lw * lh * 4) as usize];
                    let mut full = kept.clone();
                    FRAME.with(|f| *f.borrow_mut() = None);
                    for t in [0.1, 0.5, 0.9] {
                        pv_force(Some((p, t)));
                        draw(&mut kept, lw, lh, s, &v, None);
                        draw_all(&mut full, lw, lh, s, &v, None, &pst, Some((p, t)), None, &cards, &its);
                        pv_force(None);
                        if FRAME.with(|f| f.borrow().is_none()) {
                            return Err("nothing was kept while a picture played");
                        }
                        if kept != full {
                            return Err("a kept frame differs from the window drawn in full");
                        }
                    }
                    // (nothing playing: nothing kept, and the plain picture)
                    let v = View { hover: None, ..v };
                    pv_reset();
                    draw(&mut kept, lw, lh, s, &v, None);
                    draw_all(&mut full, lw, lh, s, &v, None, &pst, None, None, &cards, &its);
                    if FRAME.with(|f| f.borrow().is_some()) || kept != full {
                        return Err("the still frame is not the plain one");
                    }
                }
                Ok(())
            })();
            if last.is_ok() && theme() == th {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        pv_reset();
        last.unwrap();
    }

    /// The presets' row: the one the settings are is ringed, and "Custom" shows once anything
    /// was changed by hand. A click sets all of it and never the theme.
    #[test]
    fn a_preset_click_sets_the_menu_and_custom_shows_after_a_change_by_hand() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = crate::config::get();
        // (the usual settings of the tests are no preset's)
        assert_eq!(preset_now(), None);
        for (i, p) in crate::config::PRESETS.iter().enumerate() {
            crate::config::update(|c| c.theme = 2);
            pick_menu(Item::Preset(i as u8));
            let c = crate::config::get();
            assert_eq!(preset_now(), Some(i));
            assert_eq!((c.capture_menu, c.menu_look, c.menu_focus, c.menu_size, c.menu_grad), (p.capture_menu, p.menu_look, p.menu_focus, p.menu_size, p.menu_grad));
            assert_eq!(c.theme, 2, "a preset changed the theme");
            // (changed by hand: Custom; changed back: the preset again)
            pick_menu(Item::Look(1 - p.menu_look));
            assert_eq!(preset_now(), None);
            pick_menu(Item::Look(p.menu_look));
            assert_eq!(preset_now(), Some(i));
            toggle_menu_switch(2);
            assert_eq!(preset_now(), None);
            toggle_menu_switch(2);
            // (the names and the shortcut in the middle are no part of a preset)
            toggle_menu_switch(0);
            toggle_menu_switch(1);
            assert_eq!(preset_now(), Some(i));
            toggle_menu_switch(0);
            toggle_menu_switch(1);
        }
        crate::config::update(|c| *c = before.clone());
    }

    /// The window's picture: the row pointed at lights its small picture, a playing one
    /// differs from its still, and the preset chosen is ringed while "Custom" is gone.
    #[test]
    fn the_two_tabs_draw_their_pictures_and_the_preset_chosen() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let s = 1.0;
        let (lw, lh) = (((W + 2.0 * M) * s) as i32, ((H + 2.0 * M) * s) as i32);
        let paint = |v: &View| {
            let mut buf = vec![0u8; (lw * lh * 4) as usize];
            draw(&mut buf, lw, lh, s, v, None);
            buf
        };
        let part = |buf: &[u8], r: [f32; 4]| -> Vec<u8> {
            let px = |d: f32| ((M + d) * s).round() as usize;
            (px(r[1])..px(r[1] + r[3])).flat_map(|y| buf[(y * lw as usize + px(r[0])) * 4..(y * lw as usize + px(r[0] + r[2])) * 4].to_vec()).collect()
        };
        let (cx, cw) = content();
        // (other tests change the theme for a moment: what is seen is taken again then)
        let mut last = Ok(());
        for _ in 0..6 {
            let th = theme();
            pv_reset();
            last = (|| {
                let v = view(MENU_TAB);
                let its = build(&v, s).1;
                let row = its.iter().find(|(i, _)| *i == Item::Row(Pv::See)).unwrap().1;
                let pic = [cx + 12.0, row[1] + 5.0, setpv::PW, setpv::PH];
                let still = paint(&v);
                pv_force(Some((Pv::See, 0.4)));
                let playing = paint(&v);
                pv_force(None);
                if part(&still, pic) == part(&playing, pic) {
                    return Err("the picture playing is its still");
                }
                // (and nothing else in the window moved with it)
                let other = its.iter().find(|(i, _)| *i == Item::Row(Pv::Menu)).unwrap().1;
                if part(&still, [cx, other[1], cw, PROW]) != part(&playing, [cx, other[1], cw, PROW]) {
                    return Err("another row changed while one picture played");
                }
                let lit = paint(&View { hover: Some(Item::Row(Pv::See)), ..v.clone() });
                if part(&still, pic) == part(&lit, pic) {
                    return Err("the row pointed at does not light its picture");
                }
                if !PRESETS_HERE {
                    return Ok(());
                }
                let v = view(LOOK_TAB);
                let its = build(&v, s).1;
                let tile = its.iter().find(|(i, _)| *i == Item::Preset(1)).unwrap().1;
                let head = [cx + cw - 80.0, TOP + 4.0, 76.0, PRESET_HEAD - 6.0];
                let custom = paint(&v);
                let before = crate::config::get();
                pick_menu(Item::Preset(1));
                let chosen = paint(&v);
                crate::config::update(|c| *c = before.clone());
                if part(&custom, tile) == part(&chosen, tile) {
                    return Err("the preset chosen looks as the others");
                }
                if part(&custom, head) == part(&chosen, head) {
                    return Err("Custom shows with a preset chosen, or never");
                }
                Ok(())
            })();
            if last.is_ok() && theme() == th {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        pv_reset();
        last.unwrap();
    }

    /// The keys of an open capture are named in full, the long ones of the last row too.
    #[test]
    fn the_keys_of_a_capture_are_named_in_full() {
        let (_, cw) = content();
        let all = crate::ui::overlay::capture_keys();
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            for (i, (name, k)) in all.iter().copied().enumerate() {
                let (col, x) = fixed_col(i, all.len(), cw);
                let kw = text::measure(&crate::ui::keys(k), Font::Small, s).0 as f32 / s;
                assert_eq!(fit_end(name, col - kw - 22.0, Font::Small, s), name, "at {s}");
                assert!(x + col <= cw - 24.0 + 0.01);
            }
        }
        // (three across; a last row of two shares the width between the two)
        assert_eq!(fixed_col(4, 14, 424.0), (400.0 / 3.0, 400.0 / 3.0));
        assert_eq!(fixed_col(13, 14, 424.0), (200.0, 200.0));
        assert_eq!(fixed_col(12, 13, 424.0), (400.0, 0.0));
        // (a last row of three: the short one first, the two long ones share the rest)
        assert_eq!((fixed_col(12, 15, 424.0), fixed_col(13, 15, 424.0), fixed_col(14, 15, 424.0)), ((96.0, 0.0), (152.0, 96.0), (152.0, 248.0)));
        assert_eq!(fixed_col(4, 15, 424.0), (400.0 / 3.0, 400.0 / 3.0));
    }

    /// A press on the history's track beside its knob moves it one step towards the press, not
    /// to the press: one stray click no longer removes most of the history.
    #[test]
    fn a_press_beside_the_knob_moves_it_one_step() {
        let v = View { tab: 0, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let track = items(&v, 1.0).into_iter().find(|(i, _)| *i == Item::HistoryMax).expect("the slider").1;
        let n = history_max_shown();
        let low = n.saturating_sub(1).max(1);
        slide_start(Item::HistoryMax, &v, 1.0, track[0] + 2.0);
        let shown = history_max_shown();
        SLIDING.store(0, std::sync::atomic::Ordering::SeqCst);
        assert!(shown < n && shown >= low.min(n - 1).saturating_sub(10), "{n} went to {shown}");
        // and further on the far left is not reached at once
        assert!(shown > 1, "{n} went to {shown}");
    }

    const TRACK: [f32; 4] = [400.0, 300.0, 190.0, 42.0];

    #[test]
    fn the_slider_runs_from_one_to_a_thousand() {
        assert_eq!(history_max_at(TRACK, TRACK[0]), 1);
        assert_eq!(history_max_at(TRACK, TRACK[0] - 500.0), 1);
        assert_eq!(history_max_at(TRACK, TRACK[0] + SLIDER_PAD), 1);
        assert_eq!(history_max_at(TRACK, TRACK[0] + TRACK[2] - SLIDER_PAD), 1000);
        assert_eq!(history_max_at(TRACK, TRACK[0] + TRACK[2] + 500.0), 1000);
        // (the knob stands where its number is: the usual 50 and 100 can be found again)
        for n in [1usize, 10, 50, 100, 250, 1000] {
            let x = TRACK[0] + SLIDER_PAD + history_max_along(n) * (TRACK[2] - 2.0 * SLIDER_PAD);
            assert_eq!(history_max_at(TRACK, x), n);
        }
    }

    #[test]
    fn the_numbers_rise_with_the_pointer_and_are_round() {
        let mut seen = std::collections::BTreeSet::new();
        let mut last = 0;
        let mut x = TRACK[0];
        while x <= TRACK[0] + TRACK[2] {
            let n = history_max_at(TRACK, x);
            assert!(n >= last && (1..=1000).contains(&n));
            let round = match n {
                n if n < 20 => 1,
                n if n < 50 => 5,
                n if n < 200 => 10,
                n if n < 500 => 25,
                _ => 50,
            };
            assert_eq!(n % round, 0, "{n}");
            last = n;
            seen.insert(n);
            x += 0.25;
        }
        // (every number from 1 to 20 can be set, and the round ones above)
        assert!((1..=20).all(|n| seen.contains(&n)));
        assert!([25, 50, 100, 200, 500, 1000].iter().all(|n| seen.contains(n)));
    }

    /// The switch of the right-click entry says where the entry shows and, on Windows 11,
    /// behind which step: under its title, on one line where that fits beside the switch, else
    /// on two, and then the row grows to hold them. Offered only where the entry can be made.
    #[test]
    fn the_right_click_switch_says_where_the_entry_is() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let wide = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
            let room = content().1 - 12.0 - 60.0;
            let (lines, h) = desktop_lines(s);
            assert!(wide(DESKTOP_TITLE, Font::Body) <= room);
            assert!(lines.iter().all(|l| wide(l, Font::Small) <= room), "a line runs under the switch at {s}");
            assert!((lines.len() == 1 && h == ROW) || (lines.len() == 2 && h == ROW + 18.0), "{lines:?} in {h}");
            assert!(lines.concat().contains("Desktop and folder backgrounds") && lines.concat().contains("Show more options on Windows 11"));
            // the row in the window is that high, and the card under it begins after it
            let v = View { tab: 1, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
            let (cards, its) = build(&v, s);
            // (the countdown's looks moved to the Menu tab)
            assert!(!its.iter().any(|(i, _)| matches!(i, Item::Count(_))));
            match its.iter().find(|(i, _)| *i == Item::DesktopMenu) {
                Some((_, r)) => {
                    assert!(offers_desktop_menu());
                    assert_eq!((r[1], r[3]), (TOP + 4.0 * ROW, h));
                    assert_eq!(cards[0], [TOP, 4.0 * ROW + h]);
                    assert_eq!(cards[1][0], TOP + 4.0 * ROW + h + GAP);
                }
                // (a Store copy, and a Mac: no such switch, and no room left for one)
                None => assert!(!offers_desktop_menu() && cards[0] == [TOP, 4.0 * ROW]),
            }
        }
    }

    #[test]
    fn the_general_tab_has_the_history_rows() {
        let v = View { tab: 0, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let its = items(&v, 1.0);
        let keep = its.iter().find(|(i, _)| *i == Item::HistoryKeep).expect("the switch").1;
        let max = its.iter().find(|(i, _)| *i == Item::HistoryMax).expect("the slider").1;
        // (the slider is under the switch, inside the window)
        assert!(max[1] >= keep[1] + keep[3] - 0.5);
        assert!(max[1] + max[3] <= H - 8.0, "{max:?}");
        assert!(max[0] + max[2] <= W);
        // (and they are on no other tab)
        for tab in 1..TABS.len() {
            let v = View { tab, ..v.clone() };
            assert!(!items(&v, 1.0).iter().any(|(i, _)| matches!(i, Item::HistoryKeep | Item::HistoryMax)));
        }
    }

    #[test]
    fn checking_for_updates_is_on_the_about_tab_and_everything_there_is_inside() {
        let v = View { tab: ABOUT_TAB, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let (cards, its) = build(&v, 1.0);
        let switch = its.iter().find(|(i, _)| *i == Item::P(PItem::Toggle(UPDATES))).expect("the switch").1;
        let now = its.iter().find(|(i, _)| *i == Item::P(PItem::CheckNow)).expect("Check now").1;
        // (the button lies in the switch's row, left of the switch itself)
        assert!(now[1] >= switch[1] && now[1] + now[3] <= switch[1] + switch[3]);
        assert!(now[0] + now[2] <= switch[0] + switch[2] - 12.0 - 36.0);
        // (three cards and the row of "Send feedback", one under the other, and the buttons
        // under the last, in the window)
        assert_eq!(cards.len(), 4);
        // (the row of buttons at the foot, Show welcome among them, is as wide as the cards:
        // it begins where they begin and ends where they end, with even gaps)
        let (cx, cw) = content();
        let mut row: Vec<[f32; 4]> = its.iter().filter(|(i, _)| matches!(i, Item::Link(_) | Item::Welcome | Item::P(PItem::Uninstall) | Item::P(PItem::Install)) && *i != Item::Link(FEEDBACK)).map(|(_, r)| *r).collect();
        row.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert!(its.iter().any(|(i, _)| *i == Item::Welcome) && row.len() >= 4);
        assert!((row[0][0] - cx).abs() < 0.5 && (row.last().unwrap()[0] + row.last().unwrap()[2] - (cx + cw)).abs() < 0.5, "{row:?}");
        assert!(row.windows(2).all(|w| (w[1][0] - w[0][0] - w[0][2] - 8.0).abs() < 0.5 && w[0][1] == w[1][1]));
        for w in cards.windows(2) {
            assert!(w[0][0] + w[0][1] <= w[1][0], "{cards:?}");
        }
        let foot = cards[2][0] + cards[2][1];
        for (item, r) in &its {
            assert!(r[1] >= TOP - 0.5 && r[1] + r[3] <= H - 8.0 && r[0] + r[2] <= W, "{r:?}");
            if matches!(item, Item::Link(_)) {
                assert!(r[1] >= foot, "a button lies on the last card: {r:?}");
            }
        }
        // (and it is on no other tab)
        for tab in 0..ABOUT_TAB {
            let v = View { tab, ..v.clone() };
            assert!(!items(&v, 1.0).iter().any(|(i, _)| matches!(i, Item::P(PItem::CheckNow) | Item::P(PItem::Toggle(UPDATES)))), "tab {tab}");
        }
    }

    /// "Send feedback" has a row of its own on the About tab, as wide as the cards, between
    /// the last card and the buttons, and leads to the project's discussions.
    #[test]
    fn send_feedback_has_its_own_row_and_opens_the_discussions() {
        assert_eq!(LINKS[FEEDBACK], ("Send feedback", "https://github.com/zoranmod/skyshot/discussions"));
        let v = View { tab: ABOUT_TAB, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let (cx, cw) = content();
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let (cards, its) = build(&v, s);
            let rows: Vec<[f32; 4]> = its.iter().filter(|(i, _)| *i == Item::Link(FEEDBACK)).map(|(_, r)| *r).collect();
            assert_eq!(rows.len(), 1);
            let r = rows[0];
            assert_eq!((r[0], r[2]), (cx, cw));
            assert!(cards.iter().any(|c| c[0] == r[1] && c[1] == r[3]), "the row has no card of its own");
            // (nothing else in its row: under the cards before it, over every button)
            let [_, _, done] = about_cards();
            assert!(r[1] >= done + ABOUT_DONE + GAP - 0.5);
            for (i, o) in its.iter().filter(|(i, _)| matches!(i, Item::Link(_) | Item::Welcome | Item::P(PItem::Install) | Item::P(PItem::Uninstall)) && *i != Item::Link(FEEDBACK)) {
                assert!(o[1] >= r[1] + r[3] + 8.0, "{i:?} lies on the feedback row");
            }
            // (its words fit beside the icon and the mark of a link)
            let wide = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
            assert!(wide(FEEDBACK_SUB, Font::Small) <= cw - 44.0 - 40.0 && wide(LINKS[FEEDBACK].0, Font::Body) <= cw - 44.0 - 40.0);
            // (Tab reaches it)
            assert!(focusable(&v, s).contains(&Item::Link(FEEDBACK)));
        }
    }

    #[test]
    fn every_tab_is_as_high_as_it_needs_and_nothing_lies_below_its_foot() {
        let mut heights = Vec::new();
        for tab in 0..TABS.len() {
            let v = View { tab, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
            let h = tab_height(&v, 1.0);
            assert!(h <= H, "tab {tab}: {h}");
            let (cards, its) = build(&v, 1.0);
            for c in &cards {
                assert!(c[0] + c[1] <= h - 8.0, "tab {tab}: a card below the foot: {c:?} in {h}");
            }
            for (item, r) in &its {
                let _ = item;
                assert!(r[1] + r[3] <= h - 8.0, "tab {tab}: a part below the foot: {r:?} in {h}");
            }
            heights.push(h);
        }
        // (General no longer stands half empty: it is clearly lower than the tallest)
        let most = heights.iter().copied().fold(0.0f32, f32::max);
        assert!(heights[0] < most - 120.0, "{heights:?}");
        // (a height being glided to is drawn as it is; none drawn taller than the window)
        let v = View { tab: 0, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 400.0, focus: None };
        assert_eq!(shown_height(&v, 1.0), 400.0);
        assert_eq!(shown_height(&View { height: 9_000.0, ..v.clone() }, 1.0), H);
    }

    #[test]
    fn what_was_done_is_told_in_numbers_only_for_what_was_done() {
        let st = crate::config::Stats { shots: 1240, pages: 0, recordings: 1, since: 0 };
        assert_eq!(stats_tiles(&st), vec![("1,240".to_string(), "screenshots"), ("1".to_string(), "recording")]);
        assert!(stats_tiles(&crate::config::Stats { shots: 0, pages: 0, recordings: 0, since: 5 }).is_empty());
    }

    #[test]
    fn the_shortcuts_tab_lists_every_shortcut_inside_the_window() {
        let v = View { tab: KEYS_TAB, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let its = items(&v, 1.0);
        let keys: Vec<[f32; 4]> = its.iter().filter(|(i, _)| matches!(i, Item::P(PItem::Key(_)))).map(|(_, r)| *r).collect();
        assert_eq!(keys.len(), crate::config::HOTKEYS);
        assert_eq!(panel::shortcut_acts().count(), crate::config::HOTKEYS);
        let reset = its.iter().find(|(i, _)| *i == Item::ResetKeys).expect("the reset button").1;
        for r in keys.iter().chain(std::iter::once(&reset)) {
            assert!(r[1] >= TOP - 0.5 && r[1] + r[3] <= H - 8.0, "{r:?}");
        }
        // (the reset button is under the last row)
        assert!(keys.iter().all(|r| r[1] + r[3] <= reset[1]));
    }

    #[test]
    fn there_is_a_knob_for_every_switch() {
        assert_eq!(switches().len(), SWITCHES);
        assert!(HISTORY_KEEP < SWITCHES && SHARE_PINS < SWITCHES && HISTORY_KEEP != SHARE_PINS);
    }

    #[test]
    fn tab_goes_through_the_menu_tabs_choices_and_switches() {
        let v = View { tab: MENU_TAB, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None };
        let all = focusable(&v, 1.0);
        assert!(all.contains(&Item::Menu(2)) && all.contains(&Item::Focus(3)) && all.contains(&Item::Far(4)) && all.contains(&Item::MenuSw(3)) && all.contains(&Item::Grad));
        // (and through the Appearance tab's: the presets, the theme, the look)
        let look = focusable(&View { tab: LOOK_TAB, ..v.clone() }, 1.0);
        assert!(look.contains(&Item::Look(1)) && look.contains(&Item::P(PItem::Theme(2))) && (!PRESETS_HERE || look.contains(&Item::Preset(0))));
        assert!(!all.iter().any(|i| matches!(i, Item::Tab(_))));
        // round, both ways
        let first = focus_step(&v, 1.0, false).unwrap();
        assert_eq!(first, all[0]);
        let last = focus_step(&v, 1.0, true).unwrap();
        assert_eq!(last, *all.last().unwrap());
        let v2 = View { focus: Some(last), ..v.clone() };
        assert_eq!(focus_step(&v2, 1.0, false), Some(all[0]));
    }

}
