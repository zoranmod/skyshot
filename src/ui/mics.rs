//! Which microphone recordings take (Settings > Capture > Microphone), the same on every
//! system: the inputs this computer has as the system lists them (win/audio.rs and
//! mac/mic.rs `microphones`), the choice kept in the settings by the device's id with its
//! name beside it (a device whose id changed, a driver installed again, is found again by its
//! name), and what the row says. A chosen device that is not there when a recording starts is
//! not waited for: the recording takes the system's default one, and the row says so.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// An input as the system names it: its id (Windows' endpoint id, the Mac's uniqueID), its
/// friendly name, and whether it is the system's default one now.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mic {
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// What the row is called, and what its button says while no device is chosen.
pub const TITLE: &str = "Microphone";
pub const DEFAULT: &str = "Default (system)";
/// What the row says of a chosen device that is not there, after its name.
pub const MISSING: &str = "(not connected) – using Default";
/// What the row says before the inputs were looked at, and when there are none.
pub const UNKNOWN: &str = "The system's default microphone";
pub const NONE: &str = "No microphone is connected";
/// What goes before the name of the device in use.
pub const IN_USE: &str = "In use now: ";

/// The device chosen (`id`, `name`: as the settings keep them) among `list`: the one with that
/// id, else the one with that name. None when none is chosen or it is not there.
pub fn find<'a>(list: &'a [Mic], id: &str, name: &str) -> Option<&'a Mic> {
    let by_id = list.iter().find(|m| !id.is_empty() && m.id == id);
    by_id.or_else(|| list.iter().find(|m| !name.is_empty() && m.name == name))
}

/// Whether a device is chosen at all (else the system's default one is).
pub fn chosen(id: &str, name: &str) -> bool {
    !id.is_empty() || !name.is_empty()
}

/// The id a recording opens: the chosen device's when it is in `list`, else empty (the
/// system's default one).
pub fn open_id(list: &[Mic], id: &str, name: &str) -> String {
    find(list, id, name).map(|m| m.id.clone()).unwrap_or_default()
}

/// What the row's button says: the chosen device's name, or "Default (system)".
pub fn label(id: &str, name: &str) -> String {
    match (chosen(id, name), name.is_empty()) {
        (false, _) => DEFAULT.into(),
        (true, false) => name.into(),
        (true, true) => id.into(),
    }
}

/// The line under the row's title: which device is in use now, and whether it is said in the
/// colour of something wrong (the chosen one is not connected, or there is none at all).
/// `list` is None before the inputs were looked at.
pub fn hint(list: Option<&[Mic]>, id: &str, name: &str) -> (String, bool) {
    let Some(list) = list else {
        return if chosen(id, name) { (format!("{IN_USE}{}", label(id, name)), false) } else { (UNKNOWN.into(), false) };
    };
    if chosen(id, name) {
        return match find(list, id, name) {
            Some(m) => (format!("{IN_USE}{}", m.name), false),
            None => (format!("{} {MISSING}", label(id, name)), true),
        };
    }
    match list.iter().find(|m| m.default).or(list.first()) {
        Some(m) => (format!("{IN_USE}{}", m.name), false),
        None => (NONE.into(), true),
    }
}

/// What the row's drop-down list holds: "Default (system)", then every input by its name (by
/// its id where it has none), in the order of `list`; and which entry is chosen (none for a
/// chosen device that is not connected: the row says so).
pub fn entries(list: &[Mic], id: &str, name: &str) -> (Vec<String>, Option<usize>) {
    let mut names = Vec::with_capacity(list.len() + 1);
    names.push(DEFAULT.to_string());
    names.extend(list.iter().map(|m| if m.name.is_empty() { m.id.clone() } else { m.name.clone() }));
    let at = if chosen(id, name) { find(list, id, name).and_then(|f| list.iter().position(|m| m == f)).map(|i| i + 1) } else { Some(0) };
    (names, at)
}

/// Keeps `m` as the microphone recordings take (None: the system's default one).
pub fn pick(m: Option<&Mic>) {
    crate::config::update(|c| {
        (c.rec_mic_id, c.rec_mic_name) = m.map(|m| (m.id.clone(), m.name.clone())).unwrap_or_default();
    });
}

/// Entry `i` of `entries` for `list` is picked: the default one (0), or that input.
pub fn pick_entry(list: &[Mic], i: usize) {
    match i {
        0 => pick(None),
        i => {
            if let Some(m) = list.get(i - 1) {
                pick(Some(m));
            }
        }
    }
}

/// The inputs as last looked at (None: not yet), whether they changed since the window last
/// drew them, when they were last looked at, and whether a look is on its way.
static LIST: Mutex<Option<Vec<Mic>>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);
static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);
static LOOKING: AtomicBool = AtomicBool::new(false);

/// The inputs as last looked at, the default one first where the system says which.
pub fn known() -> Option<Vec<Mic>> {
    LIST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Keeps `list` as the inputs there are; the window draws again when they differ.
pub fn set(list: Option<Vec<Mic>>) {
    let mut l = LIST.lock().unwrap_or_else(|e| e.into_inner());
    if *l != list {
        *l = list;
        CHANGED.store(true, Ordering::SeqCst);
    }
}

/// Whether the inputs changed since this was last asked (the window then draws again).
pub fn changed() -> bool {
    CHANGED.swap(false, Ordering::SeqCst)
}

/// Looks at the inputs again, on a thread of its own (a driver that is slow to answer must not
/// hold the window up, and Windows' audio wants COM as that thread has it): `known` has them
/// once it is done, and `changed` says so.
pub fn look() {
    if LOOKING.swap(true, Ordering::SeqCst) {
        return;
    }
    *LOOKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let spawned = std::thread::Builder::new().name("microphones".into()).spawn(|| {
        set(Some(system_list()));
        LOOKING.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        LOOKING.store(false, Ordering::SeqCst);
    }
}

/// How often the inputs are looked at again while the Capture tab is open: one plugged in or
/// out shows in the row within this.
pub const AGAIN: Duration = Duration::from_secs(2);

/// Looks at the inputs again when they were last looked at `AGAIN` ago or longer (the window's
/// slow timer, while the Capture tab is open).
pub fn look_now_and_then() {
    let due = LOOKED.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() >= AGAIN);
    if due {
        look();
    }
}

/// The inputs as the system has them now. Never in the tests: they do not open the real
/// devices.
fn system_list() -> Vec<Mic> {
    if cfg!(test) {
        return Vec::new();
    }
    #[cfg(windows)]
    let list = crate::win::audio::microphones();
    #[cfg(target_os = "macos")]
    let list = crate::mac::mic::microphones();
    #[cfg(not(any(windows, target_os = "macos")))]
    let list = Vec::new();
    list
}

/// The id a recording opens now (Windows: on the recording's sound thread): the chosen
/// device's, looked for among the inputs there are now (by its id, else its name); empty for
/// the default one, also when the chosen one is not there.
pub fn open_now(id: &str, name: &str) -> String {
    if !chosen(id, name) {
        return String::new();
    }
    open_id(&system_list(), id, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mic(id: &str, name: &str, default: bool) -> Mic {
        Mic { id: id.into(), name: name.into(), default }
    }

    fn list() -> Vec<Mic> {
        vec![mic("{0.0.1.00000000}.{aaaa}", "Desk Microphone (Test Audio)", true), mic("{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)", false), mic("{0.0.1.00000000}.{cccc}", "Headset Mic (Made-up USB)", false)]
    }

    /// The chosen device is found by its id; with that id gone (a driver installed again gives
    /// it another), by its name; nothing chosen, or neither there, is none.
    #[test]
    fn a_device_is_found_by_its_id_and_else_by_its_name() {
        let l = list();
        assert_eq!(find(&l, "{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)").map(|m| m.name.as_str()), Some("CABLE Output (Pretend Virtual Cable)"));
        // (the id wins over a name that is another device's)
        assert_eq!(find(&l, "{0.0.1.00000000}.{cccc}", "Desk Microphone (Test Audio)").map(|m| m.id.as_str()), Some("{0.0.1.00000000}.{cccc}"));
        // (the id is new: found by the name)
        assert_eq!(find(&l, "{0.0.1.00000000}.{dddd}", "Headset Mic (Made-up USB)").map(|m| m.id.as_str()), Some("{0.0.1.00000000}.{cccc}"));
        assert_eq!(find(&l, "{0.0.1.00000000}.{dddd}", "Gone Mic"), None);
        assert_eq!(find(&l, "", ""), None);
        // (an empty name never matches a device without one)
        assert_eq!(find(&[mic("x", "", false)], "y", ""), None);
        assert_eq!(open_id(&l, "{0.0.1.00000000}.{dddd}", "Headset Mic (Made-up USB)"), "{0.0.1.00000000}.{cccc}");
        assert_eq!(open_id(&l, "{0.0.1.00000000}.{dddd}", "Gone Mic"), "", "a missing device: the default one");
        assert_eq!(open_id(&l, "", ""), "");
        // (in the tests nothing real is looked at, so a chosen device is never there)
        assert_eq!(open_now("{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)"), "");
    }

    /// The button says the chosen device's name, or "Default (system)"; the line under the
    /// title says which device is in use, and of a chosen one that is not there that the
    /// default one is used, in the colour of something wrong.
    #[test]
    fn the_row_says_what_is_chosen_and_what_is_in_use() {
        let l = list();
        assert_eq!(label("", ""), "Default (system)");
        assert_eq!(label("{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)"), "CABLE Output (Pretend Virtual Cable)");
        assert_eq!(hint(Some(&l), "", ""), ("In use now: Desk Microphone (Test Audio)".to_string(), false));
        assert_eq!(hint(Some(&l), "{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)"), ("In use now: CABLE Output (Pretend Virtual Cable)".to_string(), false));
        assert_eq!(hint(Some(&l), "{0.0.1.00000000}.{eeee}", "Studio Mic (Imaginary)"), ("Studio Mic (Imaginary) (not connected) – using Default".to_string(), true));
        assert_eq!(hint(Some(&[]), "", ""), (NONE.to_string(), true));
        assert_eq!(hint(Some(&[]), "{0.0.1.00000000}.{eeee}", "Studio Mic (Imaginary)").1, true);
        // (no default said: the first one, which the system would take)
        let undecided = vec![mic("a", "First Input (Fake)", false), mic("b", "Second Input (Fake)", false)];
        assert_eq!(hint(Some(&undecided), "", "").0, "In use now: First Input (Fake)");
        // (before the inputs were looked at)
        assert_eq!(hint(None, "", ""), (UNKNOWN.to_string(), false));
        assert_eq!(hint(None, "b", "Second Input (Fake)"), ("In use now: Second Input (Fake)".to_string(), false));
    }

    /// The list has "Default (system)" first, then every device by its name in the system's
    /// order; the chosen entry is found by id, else name; a chosen device that is gone has
    /// none. Picking an entry keeps that device, or the default one; past the end, nothing.
    #[test]
    fn the_list_has_the_default_and_every_device_and_a_pick_keeps_one() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = crate::config::get();
        let l = list();
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let all = names(&[DEFAULT, "Desk Microphone (Test Audio)", "CABLE Output (Pretend Virtual Cable)", "Headset Mic (Made-up USB)"]);
        assert_eq!(entries(&l, "", ""), (all.clone(), Some(0)));
        assert_eq!(entries(&l, "{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)"), (all.clone(), Some(2)));
        assert_eq!(entries(&l, "new id", "Headset Mic (Made-up USB)").1, Some(3), "found by its name");
        assert_eq!(entries(&l, "gone", "Gone Mic").1, None);
        assert_eq!(entries(&[], "", ""), (names(&[DEFAULT]), Some(0)));
        assert_eq!(entries(&[mic("{nameless}", "", false)], "", "").0[1], "{nameless}");
        pick_entry(&l, 2);
        let c = crate::config::get();
        assert_eq!((c.rec_mic_id.as_str(), c.rec_mic_name.as_str()), ("{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)"));
        pick_entry(&l, 9);
        assert_eq!(crate::config::get().rec_mic_name, "CABLE Output (Pretend Virtual Cable)", "past the end: nothing");
        pick_entry(&l, 0);
        assert!(!chosen(&crate::config::get().rec_mic_id, &crate::config::get().rec_mic_name));
        crate::config::update(|c| (c.rec_mic_id, c.rec_mic_name) = (before.rec_mic_id.clone(), before.rec_mic_name.clone()));
    }

    /// Kept in the settings by the device's id with its name; the default one keeps neither.
    #[test]
    fn the_choice_is_kept_by_id_and_name() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = crate::config::get();
        let l = list();
        pick(Some(&l[1]));
        let c = crate::config::get();
        assert_eq!((c.rec_mic_id.as_str(), c.rec_mic_name.as_str()), ("{0.0.1.00000000}.{bbbb}", "CABLE Output (Pretend Virtual Cable)"));
        pick(None);
        let c = crate::config::get();
        assert!(c.rec_mic_id.is_empty() && c.rec_mic_name.is_empty());
        crate::config::update(|c| (c.rec_mic_id, c.rec_mic_name) = (before.rec_mic_id.clone(), before.rec_mic_name.clone()));
    }

    /// The window draws again when the inputs differ, not when they are the same.
    #[test]
    fn the_window_hears_of_inputs_that_changed() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = known();
        set(Some(list()));
        changed();
        set(Some(list()));
        assert!(!changed());
        set(Some(list()[..1].to_vec()));
        assert!(changed());
        set(before);
        changed();
    }
}
