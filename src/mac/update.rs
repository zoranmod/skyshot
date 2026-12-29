//! Updating on a Mac: Skyshot asks GitHub what the latest release is (when it starts, once a
//! day, and when asked in the panel), offers a newer one in its own window (ui/update.rs), and
//! on "Update" downloads it, checks that it is Skyshot's own, puts it in the place of this
//! copy and starts it.
//!
//! "Skyshot's own" means signed by the same signer as the copy that is running: a download
//! that is not is refused. (A build without a real signature can therefore not update itself.)
#![cfg_attr(feature = "appstore", allow(unreachable_code, unused))]

use super::capture;
use super::surface::{Ev, Kind, Surface, LEVEL_FLOAT};
use crate::glass;
use crate::ui::update::{draw_with, height, items_in, lay_out, scroll_max, Item, NewsLine, Page, View, M, W};
use crate::update::{self as upd, Release};
use crate::config;
use crate::rollback::{named_backup, Copied, Pair, OLD};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tiny_skia::Pixmap;

struct Win {
    surface: Surface,
    bd: Option<Pixmap>,
    s: f32,
    view: View,
    pressed: Option<(Page, Item)>,
    release: Release,
    started: Instant,
    /// What is new, laid out for this window's scale (empty when the notes do not say), and
    /// the first line of it shown.
    news: Vec<NewsLine>,
    scroll: usize,
    /// The wheel's fine movement not yet a whole line (a trackpad's).
    wheel: f64,
    /// How often the window's timer gives it frames now (s), if it runs: at the screen's rate
    /// while a failure's words fade in (`ui::update::animating`); slower for the travelling
    /// bar while it works.
    frames: Option<f64>,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

/// A look is under way (one at a time).
static LOOKING: AtomicBool = AtomicBool::new(false);
/// Whether this copy starts at login, as it was before the new version took its place: the
/// new copy signs itself up again (macOS lets go of the entry when the app is replaced, and
/// Skyshot then did not start after the next restart).
static AUTOSTART: AtomicBool = AtomicBool::new(false);

/// What a look came to, handed from its thread to the main one.
struct Found {
    manual: bool,
    /// None when GitHub could not be asked.
    release: Option<Release>,
}

/// The look Skyshot takes by itself: now, and again in a day. (Not with the switch off.)
pub fn daily() {
    // (the Mac App Store build has no updater: the App Store updates it. Nothing here runs
    // there, and what only this called is left out of it)
    #[cfg(feature = "appstore")]
    return;
    if config::get().check_updates {
        check(false);
    }
    super::later(24.0 * 3600.0, daily);
}

/// Asks GitHub, on a thread of its own, what the latest release is. `manual` when the user
/// asked for it in the panel: then the answer is always said, whatever it is.
pub fn check(manual: bool) {
    #[cfg(feature = "appstore")]
    {
        let _ = manual;
        return;
    }
    if WIN.with(|w| w.borrow().is_some()) || LOOKING.swap(true, Ordering::SeqCst) {
        return;
    }
    upd::begin();
    std::thread::spawn(move || {
        let release = ask();
        let ptr = Box::into_raw(Box::new(Found { manual, release })) as usize;
        super::update_found(ptr);
    });
}

/// What the newest release is (see `update::ask`).
fn ask() -> Option<Release> {
    upd::ask(get, "Skyshot-mac.zip")
}

/// GitHub's answer at `url` as text; None when it could not be had. (At most 2 MB; https all
/// the way, redirects included, unless a test points at its own made-up answer.)
fn get(url: &str) -> Option<String> {
    let options: &[&str] = if url.starts_with("https://") { &["--proto", "=https", "--proto-redir", "=https"] } else { &[] };
    upd::page(upd::curl("/usr/bin/curl"), options, url)
}

/// The look is over (on the main thread).
pub fn found(ptr: usize) {
    // (the Mac App Store build has no updater: the App Store updates it. Nothing here runs
    // there, and what only this called is left out of it)
    #[cfg(feature = "appstore")]
    return;
    LOOKING.store(false, Ordering::SeqCst);
    if ptr == 0 {
        return;
    }
    let Found { manual, release } = unsafe { *Box::from_raw(ptr as *mut Found) };
    upd::done(release.is_some());
    upd::note_found(release.as_ref().map(|r| r.version.as_str()));
    // (an open panel or Settings window shows the answer itself)
    let quiet = super::flyout::is_open() || super::settings::is_open();
    if quiet {
        super::flyout::refresh();
        super::settings::refresh();
    }
    super::log(&format!("update: found {:?} (this is {}; asked by hand: {manual})", release.as_ref().map(|r| r.version.as_str()), upd::current()));
    match release {
        // A copy that cannot be replaced in place (not in an app bundle, or signed without a
        // signer: an ad hoc build) is not offered a download that would fail at the end.
        Some(r) if upd::worth_offering(&r.version, manual) && !in_place() => {
            super::log("update: this copy cannot be updated in place (no bundle, or no signer)");
            if manual {
                crate::notify(&format!("Skyshot {} is out", r.version), "This copy cannot update itself: download it from the GitHub page in Settings > About.");
            }
        }
        Some(r) if upd::worth_offering(&r.version, manual) => {
            // (not over a capture or a recording: then a little later)
            if super::overlay::is_open() || super::rec::active() || super::scroll::active() {
                // (a look Skyshot took by itself asks again only if the switch is still on)
                super::later(600.0, move || {
                    if manual || config::get().check_updates {
                        check(manual);
                    }
                });
            } else {
                open(r);
            }
        }
        // A look by hand always gets an answer; one Skyshot took by itself stays quiet. (An
        // open panel shows the answer itself, in its update row: no note on top of it.)
        Some(_) if manual && !quiet => crate::notify("Skyshot is up to date", concat!("Version ", env!("CARGO_PKG_VERSION"))),
        None if manual && !quiet => crate::notify("Skyshot", "Could not check for updates."),
        _ => {}
    }
}

/// Shows the window that offers the release, in the middle of the screen the pointer is on.
fn open(release: Release) {
    let (mx, my) = capture::mouse();
    let Some(screen) = capture::screen_at(mx, my) else { return };
    let (vx, vy, vw, vh) = screen.visible;
    let s = screen.scale as f32;
    // (taller when the release says what is new)
    let news = lay_out(&release.news, s);
    let h = height(!news.is_empty());
    let (x, y) = (vx + (vw - W as f64) / 2.0, (vy + (vh - h as f64) / 2.0).max(vy));
    let (pw, ph) = ((W * s) as i32, (h * s) as i32);
    let bd = capture::allowed()
        .then(|| capture::capture_points(x, y, W as f64, h as f64))
        .flatten()
        .and_then(|(bw, bh, px)| glass::backdrop(&px, bw as usize, bh as usize, 0, 0, pw, ph));
    let m = M as f64;
    let Some(surface) = Surface::new(Kind::Update, x - m, y - m, W as f64 + 2.0 * m, h as f64 + 2.0 * m, screen.scale, LEVEL_FLOAT, true, false) else { return };
    let view = View { page: Page::Offer, hover: None, phase: 0.0 };
    // (the pages start afresh)
    crate::ui::update::closed();
    let mut w = Win { surface, bd, s, view, pressed: None, release, started: Instant::now(), news, scroll: 0, wheel: 0.0, frames: None };
    w.render();
    WIN.with(|c| *c.borrow_mut() = Some(w));
    WIN.with(|c| {
        if let Some(w) = c.borrow().as_ref() {
            w.surface.appear(true);
        }
    });
    test_drive();
}

impl Win {
    fn render(&mut self) {
        let (lw, lh) = (self.surface.w, self.surface.h);
        let news = (!self.news.is_empty()).then_some((&self.news[..], self.scroll));
        draw_with(&mut self.surface.buf, lw, lh, self.s, &self.view, self.bd.as_ref(), &self.release.version, news);
        self.surface.invalidate(None);
        self.pace();
    }

    /// Keeps the window's timer running for exactly as long as something moves: a failure's
    /// words fading in (`ui::update::animating`), and the bar while it works (it stands still
    /// with less motion: no frames for it).
    fn pace(&mut self) {
        let want = if crate::ui::update::animating() {
            Some(1.0 / 60.0)
        } else if self.view.page == Page::Working && !crate::ui::anim::reduced() {
            Some(0.03)
        } else {
            None
        };
        if want != self.frames {
            match want {
                Some(t) => super::start_timer(super::Timer::Update, t),
                None => super::stop_timer(super::Timer::Update),
            }
            self.frames = want;
        }
    }

    /// Scrolls what is new by `lines` (up when below zero), within its lines.
    fn scroll_by(&mut self, lines: i32) {
        let to = (self.scroll as i32 + lines).clamp(0, scroll_max(&self.news) as i32) as usize;
        if to != self.scroll {
            self.scroll = to;
            self.render();
        }
    }

    /// The item under a point of the window, in pixels.
    fn item_at(&self, mx: i32, my: i32) -> Option<Item> {
        let (x, y) = (mx as f32 / self.s - M, my as f32 / self.s - M);
        items_in(&self.view, !self.news.is_empty()).into_iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| i)
    }
}

/// What a click or a key asked for.
enum Act {
    None,
    /// Download the release and put it in place.
    Work,
    /// "Skip this version": this version is not offered again by itself.
    Later,
    Close,
}

fn click(w: &Win, item: Item) -> Act {
    match (item, w.view.page) {
        (Item::Primary, Page::Offer | Page::Failed) => Act::Work,
        (Item::Secondary, Page::Offer) => Act::Later,
        (Item::Secondary, _) => Act::Close,
        _ => Act::None,
    }
}

pub fn event(ev: Ev) {
    // (the Mac App Store build has no updater: the App Store updates it. Nothing here runs
    // there, and what only this called is left out of it)
    #[cfg(feature = "appstore")]
    return;
    let act = WIN.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else { return Act::None };
        let Some(w) = g.as_mut() else { return Act::None };
        match ev {
            Ev::Draw(dirty) => {
                w.surface.blit(dirty);
                Act::None
            }
            Ev::MouseMove(x, y) => {
                let h = w.item_at(x, y);
                if h != w.view.hover {
                    w.view.hover = h;
                    w.render();
                }
                Act::None
            }
            Ev::Exited | Ev::ResignKey => {
                w.pressed = None;
                if w.view.hover.take().is_some() {
                    w.render();
                }
                Act::None
            }
            Ev::MouseDown(x, y) => {
                w.pressed = w.item_at(x, y).map(|i| (w.view.page, i));
                Act::None
            }
            Ev::MouseUp(x, y) => {
                let over = w.item_at(x, y).map(|i| (w.view.page, i));
                crate::ui::lit::clicked(w.pressed.take(), over).map(|(_, i)| click(w, i)).unwrap_or(Act::None)
            }
            // Return is the coloured button, Esc the other one (not while it is downloading).
            Ev::Key(k) if w.view.page != Page::Working => match k.code {
                36 | 76 => click(w, Item::Primary),
                53 => click(w, Item::Secondary),
                // (the arrows, Page Up and Down, Home and End scroll what is new)
                126 => {
                    w.scroll_by(-1);
                    Act::None
                }
                125 => {
                    w.scroll_by(1);
                    Act::None
                }
                116 => {
                    w.scroll_by(-6);
                    Act::None
                }
                121 => {
                    w.scroll_by(6);
                    Act::None
                }
                115 => {
                    w.scroll_by(-10_000);
                    Act::None
                }
                119 => {
                    w.scroll_by(10_000);
                    Act::None
                }
                _ => Act::None,
            },
            // The wheel scrolls what is new, anywhere on the window (two lines a notch; a
            // trackpad's fine movement adds up to lines). Up is positive.
            Ev::Wheel(dy, precise) => {
                w.wheel += if precise { -dy / 16.0 } else { -2.0 * dy.signum() };
                let whole = w.wheel.trunc();
                if whole != 0.0 {
                    w.wheel -= whole;
                    w.scroll_by(whole as i32);
                }
                Act::None
            }
            _ => Act::None,
        }
    });
    perform(act);
}

fn perform(act: Act) {
    match act {
        Act::None => {}
        Act::Work => start_work(),
        Act::Later => {
            if let Some(v) = WIN.with(|c| c.borrow().as_ref().map(|w| w.release.version.clone())) {
                config::update(|c| c.skipped_version = v);
            }
            close();
        }
        Act::Close => close(),
    }
}

fn close() {
    super::stop_timer(super::Timer::Update);
    crate::ui::update::closed();
    if let Some(w) = WIN.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        // (its short way out: fade.rs)
        super::fade::fade_out(w.surface);
    }
}

/// Downloads and installs on a thread of its own, while the window shows that it is working.
fn start_work() {
    let url = WIN.with(|c| {
        let mut g = c.try_borrow_mut().ok()?;
        let w = g.as_mut()?;
        w.view.page = Page::Working;
        w.view.hover = None;
        w.started = Instant::now();
        // (the bar's frames come with it: `pace`)
        w.render();
        Some(w.release.clone())
    });
    let Some(release) = url else { return };
    AUTOSTART.store(super::autostart_on(), Ordering::SeqCst);
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let ok = fetch_and_replace(&release);
        // (long enough to be seen, when the download takes a blink)
        std::thread::sleep(std::time::Duration::from_millis(900).saturating_sub(t0.elapsed()));
        super::update_done(ok);
    });
}

/// Who signed an app, as macOS writes it ("identifier … and certificate leaf = H"…"").
fn signer(app: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(app).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    let req = text.lines().find_map(|l| l.split_once("designated => ").map(|(_, r)| r.trim().to_string()))?;
    // (a signature that is only a hash of the program itself names no signer)
    (!req.starts_with("cdhash")).then_some(req)
}

/// Skyshot's own signature from 2.6.3 on: Developer ID Application, of Skyshot's Apple team,
/// for this app. A copy signed so is Skyshot's own whoever signed the copy it replaces (2.6.2
/// and before were signed with a certificate of this Mac's own, and refused 2.6.3 for it).
const SKYSHOT_DEVELOPER_ID: &str = "identifier \"com.zoranmod.skyshot\" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = \"XYYR3SWTXK\"";

/// Whether an app is signed with Skyshot's Developer ID (`SKYSHOT_DEVELOPER_ID`), whole.
fn by_skyshot_team(app: &Path) -> bool {
    Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(format!("-R={SKYSHOT_DEVELOPER_ID}"))
        .arg(app)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Whether a downloaded app (signed `theirs`) may take the place of this copy (signed `mine`):
/// the same signer, or Skyshot's Developer ID.
fn skyshots_own(mine: &str, theirs: &str, new: &Path) -> bool {
    mine == theirs || by_skyshot_team(new)
}

/// Whether this copy can be replaced by a downloaded one: it is an app bundle signed by a
/// signer (an update must come from the same one).
fn in_place() -> bool {
    super::setup::bundle().map(|me| signer(&me).is_some()).unwrap_or(false)
}

/// The SHA-256 of a file, as 64 hex digits.
fn sha256(file: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(file).output().ok().filter(|o| o.status.success())?;
    String::from_utf8_lossy(&out.stdout).split_whitespace().next().map(|h| h.to_string())
}

/// The work: download the zip, check it against the release's checksum, unpack it, check that
/// the app in it is whole and signed by the signer of this copy, and put it where this copy is.
fn fetch_and_replace(release: &Release) -> bool {
    let url = release.url.as_str();
    let Some(me) = super::setup::bundle() else { return false };
    // (a folder of its own, that only this user may enter)
    let dir = unique(&std::env::temp_dir(), "skyshot-update");
    {
        use std::os::unix::fs::DirBuilderExt;
        if std::fs::DirBuilder::new().mode(0o700).create(&dir).is_err() {
            return false;
        }
    }
    let ok = (|| -> Option<()> {
        let zip = dir.join("Skyshot-mac.zip");
        // (at most 100 MB, over https only, redirects included)
        upd::curl("/usr/bin/curl")
            .args(["-fsSL", "--max-time", "180", "--max-filesize", "100000000", "--proto", "=https", "--proto-redir", "=https", "-A", "Skyshot", "-o"])
            .arg(&zip)
            .arg(url)
            .status()
            .ok()
            .filter(|s| s.success())?;
        // The file is the one GitHub lists for the release: its checksum is the listed one.
        if !upd::digest_matches(release, sha256(&zip).as_deref()) {
            super::log("update: the download's checksum is not the release's: refused");
            return None;
        }
        // Only an app, and not too much of it, is unpacked: every entry inside Skyshot.app,
        // none climbing out, and at most 300 MB in all.
        if !zip_is_sound(&zip) {
            super::log("update: the download holds something other than the app, or too much: refused");
            return None;
        }
        Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(&zip).arg(&dir).status().ok().filter(|s| s.success())?;
        let new = dir.join("Skyshot.app");
        // Whole, and Skyshot's own: nothing else is ever put in this copy's place.
        Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&new).status().ok().filter(|s| s.success())?;
        let (mine, theirs) = (signer(&me)?, signer(&new)?);
        if !skyshots_own(&mine, &theirs, &new) {
            super::log("update: the download is signed neither by this copy's signer nor by Skyshot's Developer ID: refused");
            return None;
        }
        // And it is the version that was offered, of this app.
        let (id, version) = (plist(&new, "CFBundleIdentifier")?, plist(&new, "CFBundleShortVersionString")?);
        if id != "com.zoranmod.skyshot" || version != release.version {
            super::log(&format!("update: the download is {id} {version}, not com.zoranmod.skyshot {}: refused", release.version));
            return None;
        }
        // (checked again in its place, against its own signer)
        replace(&me, &new, &theirs, &release.version).then_some(())
    })()
    .is_some();
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

/// A value from an app's Info.plist.
fn plist(app: &Path, key: &str) -> Option<String> {
    let out = Command::new("/usr/libexec/PlistBuddy").arg("-c").arg(format!("Print :{key}")).arg(app.join("Contents/Info.plist")).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether the zip holds only Skyshot.app and not too much of it (looked at before unpacking).
fn zip_is_sound(zip: &Path) -> bool {
    let Ok(list) = Command::new("/usr/bin/zipinfo").arg("-1").arg(zip).output() else { return false };
    if !list.status.success() {
        return false;
    }
    let names = String::from_utf8_lossy(&list.stdout);
    let mut n = 0;
    for name in names.lines() {
        n += 1;
        if !name.starts_with("Skyshot.app/") || name.split('/').any(|part| part == "..") || n > 10_000 {
            return false;
        }
    }
    // (the last line of `zipinfo -t`: "N files, X bytes uncompressed, ...")
    let Ok(t) = Command::new("/usr/bin/zipinfo").arg("-t").arg(zip).output() else { return false };
    let total = String::from_utf8_lossy(&t.stdout);
    let bytes = total.split(',').find(|p| p.contains("bytes uncompressed")).and_then(|p| p.split_whitespace().next()).and_then(|v| v.parse::<u64>().ok());
    n > 0 && matches!(bytes, Some(b) if b <= 300_000_000)
}

/// A path beside `parent` that nothing else has: `base` and a random part.
pub fn unique(parent: &Path, base: &str) -> std::path::PathBuf {
    loop {
        let p = parent.join(format!("{base}-{}", crate::sync::proto::hex(&crate::sync::proto::random::<8>())));
        if !p.exists() {
            return p;
        }
    }
}

/// Where Skyshot writes down which copy stepped aside for which version (see `forget_backup`).
fn record() -> std::path::PathBuf {
    config::dir().join("replaced.txt")
}

/// Remembers the copy that stepped aside (`old`) and the version that took its place: once
/// that version has started, the old copy is thrown away, and only that one.
pub fn remember_backup(old: &Path, version: &str) {
    let _ = std::fs::create_dir_all(config::dir());
    config::write_safely(&record(), format!("{}\n{version}\n", old.display()).as_bytes());
}

fn pending() -> PathBuf {
    config::dir().join("restore.json")
}

/// Where the copy an update is making is written down (`rollback::Copied`).
fn copied() -> PathBuf {
    config::dir().join("copied.json")
}

/// The folder of the program that runs, wherever its bundle has been moved to since it started.
fn running() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    unsafe extern "C" {
        fn proc_pidpath(pid: i32, buffer: *mut u8, size: u32) -> i32;
    }
    // PROC_PIDPATHINFO_MAXSIZE, including the terminator.
    const PATH_BYTES: usize = 4096;
    let mut buf = vec![0u8; PATH_BYTES];
    let n = unsafe { proc_pidpath(std::process::id() as i32, buf.as_mut_ptr(), buf.len() as u32) };
    buf.truncate(usize::try_from(n).ok().filter(|n| *n > 0)?);
    let exe = PathBuf::from(std::ffi::OsString::from_vec(buf));
    Some(exe.parent()?.parent()?.parent()?.to_owned())
}

/// Clean up only recorded staging directories. An unresolved swap still needs both.
fn sweep(me: &Path, running: Option<&Path>) {
    if matches!(pending().try_exists(), Ok(false)) {
        let record = std::fs::read_to_string(record()).unwrap_or_default();
        let remembered = Path::new(record.lines().next().unwrap_or_default());
        Copied::sweep(&copied(), me, running, remembered, number);
    }
}

fn number(app: &Path) -> Option<crate::rollback::Id> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(app).ok()?;
    m.is_dir().then_some((m.dev(), m.ino()))
}

/// Exchange two neighbours in one step. Where the volume cannot, leave both alone.
fn swap(a: &Path, b: &Path) -> bool {
    rename(a, b, false)
}

fn rename(a: &Path, b: &Path, missing: bool) -> bool {
    use std::ffi::{c_char, CString};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
    }
    // Both names must exist. Neither disappears during the exchange.
    const RENAME_SWAP: u32 = 2;
    // An empty launch path may be filled, never over another copy.
    const RENAME_EXCL: u32 = 4;
    let (Ok(a), Ok(b)) = (CString::new(a.as_os_str().as_bytes()), CString::new(b.as_os_str().as_bytes())) else { return false };
    unsafe { renamex_np(a.as_ptr(), b.as_ptr(), if missing { RENAME_EXCL } else { RENAME_SWAP }) == 0 }
}

fn whole(app: &Path) -> bool {
    Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(app).status().is_ok_and(|s| s.success())
        && plist(app, "CFBundleIdentifier").as_deref() == Some("com.zoranmod.skyshot")
}

/// The note is read on the main thread, also when the next start has to try again.
fn say_backup(path: &Path) {
    crate::notify("Previous copy of Skyshot", &path.to_string_lossy());
}

/// Before the installer or the usual tidy-up, while both copies are still there.
pub fn restore() {
    if let Some(path) = put_back() {
        say_backup(&path);
    }
}

/// `restore`; what comes out is the copy that did not go back, to be said.
fn put_back() -> Option<PathBuf> {
    let pair = Pair::read(&pending())?;
    let me = super::setup::bundle()?;
    let ours = pair.app == me || pair.backup == me || pair.app == super::setup::installed_copy();
    // An old path may now name a file or a link. Never follow it or wait for it to change.
    let replaced = [&pair.app, &pair.backup].iter().any(|p| p.symlink_metadata().is_ok_and(|m| !m.is_dir()));
    if !ours || replaced || !named_backup(&pair.backup) || pair.app.parent() != pair.backup.parent() || pair.app == pair.backup {
        let _ = std::fs::remove_file(pending());
        return None;
    }
    let result = pair.restore(&pending(), number, |old, app| back(&me, old, app));
    // A crash may have come just after writing the success record. Never let a stale
    // success record discard a copy that was refused or put back.
    if matches!(pending().try_exists(), Ok(false)) && installed_pair().is_some_and(|p| p.backup == pair.backup) {
        let _ = std::fs::remove_file(record());
    }
    if result.is_ok() && number(&pair.app) == Some(pair.old) {
        let _ = Copied { path: pair.backup.clone(), id: Some(pair.new) }.write(&copied());
    }
    result.err()
}

/// Puts the copy set aside (`old`) back in the app's place, if it is whole and Skyshot's own
/// (`me`: the copy that runs). A damaged one is given up only where nothing is lost by it: the
/// app in its place is whole and Skyshot's own.
fn back(me: &Path, old: &Path, app: &Path) -> Result<(), crate::rollback::No> {
    use crate::rollback::No;
    let mine = signer(me).ok_or(No::Files)?;
    let own = |p: &Path| signer(p).map(|theirs| skyshots_own(&mine, &theirs, p));
    if !whole(old) {
        return Err(if whole(app) && own(app) == Some(true) { No::Never } else { No::Files });
    }
    if own(old) != Some(true) {
        return Err(No::Never);
    }
    if rename(old, app, matches!(app.try_exists(), Ok(false))) { Ok(()) } else { Err(No::Files) }
}

/// The first two lines also serve the installer. An update records the identities of both
/// directories so that a later launch never removes a replacement under a reused name.
fn installed_pair() -> Option<Pair> {
    let text = std::fs::read_to_string(record()).ok()?;
    serde_json::from_str(text.lines().nth(2)?).ok()
}

fn remember_update(pair: &Pair, version: &str) -> bool {
    let Ok(data) = serde_json::to_string(pair) else { return false };
    let Some(old) = pair.backup.to_str().filter(|s| !s.contains(['\r', '\n'])) else { return false };
    config::write_safely(&record(), format!("{old}\n{version}\n{data}\n").as_bytes())
}

/// The worker hands the verified paths to the main thread. Never launch a path read
/// from a settings file.
static INSTALLED: std::sync::Mutex<Option<Pair>> = std::sync::Mutex::new(None);

/// Verify the staged bundle and then the copy at the launch path. A refusal to swap
/// leaves the installed copy untouched. A failed check swaps the original back.
fn replace(me: &Path, new: &Path, signer_of_new: &str, version: &str) -> bool {
    let Some(parent) = me.parent() else { return false };
    if std::fs::create_dir_all(config::dir()).is_err() || !matches!(pending().try_exists(), Ok(false)) {
        return false;
    }
    let mut name = unique(parent, OLD).into_os_string();
    name.push(".app");
    let backup = PathBuf::from(name);
    let valid = |p: &Path| whole(p) && plist(p, "CFBundleShortVersionString").as_deref() == Some(version)
        && signer(p).as_deref() == Some(signer_of_new);
    let running = running();
    let mut left = Copied { path: backup.clone(), id: None };
    if !left.write(&copied()) {
        return false;
    }
    if std::fs::create_dir(&backup).is_err() {
        // Never take ownership of a folder another process created in the meantime.
        Copied::retain(&copied(), |entry| entry.path != backup);
        return false;
    }
    // Record the folder's identity before ditto can leave even a partial copy in it.
    left.id = number(&backup);
    let made = left.id.is_some() && left.write(&copied())
        && Command::new("/usr/bin/ditto").arg(new).arg(&backup).status().is_ok_and(|s| s.success());
    let (Some(old), Some(new), true) = (number(me), left.id, made && valid(&backup)) else {
        sweep(me, running.as_deref());
        return false;
    };
    let pair = Pair { app: me.to_owned(), backup, old, new };
    let Ok(done) = pair.install(&pending(), number, swap, || valid(me) && remember_update(&pair, version)) else {
        return false;
    };
    if !done && installed_pair().is_some_and(|p| p.backup == pair.backup) {
        let _ = std::fs::remove_file(record());
    }
    sweep(me, running.as_deref());
    if done {
        *INSTALLED.lock().unwrap_or_else(|e| e.into_inner()) = Some(pair);
    }
    done
}

/// The copy that an update or the installer replaced is thrown away once the version that
/// took its place has started (called when Skyshot starts): only the one written down for
/// this version, beside this copy. (An older Skyshot's fixed-name backup goes too, but only if
/// it is an older Skyshot.)
pub fn forget_backup() {
    // (the Mac App Store build has no updater: the App Store updates it. Nothing here runs
    // there, and what only this called is left out of it)
    #[cfg(feature = "appstore")]
    return;
    if !matches!(pending().try_exists(), Ok(false)) {
        return;
    }
    let Some(me) = super::setup::bundle() else { return };
    let Some(parent) = me.parent() else { return };
    let running = running();
    sweep(&me, running.as_deref());
    if let Ok(t) = std::fs::read_to_string(record()) {
        let mut lines = t.lines();
        let (old, version) = (std::path::PathBuf::from(lines.next().unwrap_or_default()), lines.next().unwrap_or_default().to_string());
        if version == upd::current() {
            let ours = if let Some(data) = lines.next() {
                serde_json::from_str::<Pair>(data).is_ok_and(|pair| {
                    pair.app == me && pair.backup == old && named_backup(&old)
                        && number(&old) == Some(pair.old) && number(&me) == Some(pair.new)
                        && running.as_deref().and_then(number) == Some(pair.new) && whole(&me)
                })
            } else {
                // The installer's older two-line note names a directory without the app suffix.
                old.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(".Skyshot.app.old-"))
                    .is_some_and(|n| n.len() == 16 && n.bytes().all(|c| c.is_ascii_hexdigit()))
            };
            if ours && old.parent() == Some(parent) && old != me && number(&old).is_some() {
                if std::fs::remove_dir_all(&old).is_err() {
                    return;
                }
                super::log("update: the replaced copy is gone now that this one runs");
            }
            if ours || matches!(old.try_exists(), Ok(false)) {
                let _ = std::fs::remove_file(record());
            }
        }
    }
    let legacy = parent.join(".Skyshot.app.old");
    if legacy.exists() && plist(&legacy, "CFBundleIdentifier").as_deref() == Some("com.zoranmod.skyshot") {
        if plist(&legacy, "CFBundleShortVersionString").map(|v| upd::newer(upd::current(), &v)).unwrap_or(false) {
            let _ = std::fs::remove_dir_all(&legacy);
            super::log("update: an older Skyshot's replaced copy is gone");
        }
    }
}

/// The download is over (on the main thread): the new version starts, or the window says
/// that it could not be done.
pub fn finished(ok: bool) {
    // (the Mac App Store build has no updater: the App Store updates it. Nothing here runs
    // there, and what only this called is left out of it)
    #[cfg(feature = "appstore")]
    return;
    super::log(&format!("update: new version in place: {ok}"));
    if !ok {
        if let Some(pair) = Pair::read(&pending()) {
            say_backup(&pair.backup);
        }
        WIN.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(w) = g.as_mut() {
                    w.view.page = Page::Failed;
                    w.render();
                }
            }
        });
        return;
    }
    close();
    restart();
}

/// Starts the copy that is now in this one's place, and leaves.
fn restart() {
    let Some(pair) = INSTALLED.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let me = &pair.app;
    // (a test only says so, unless SKYSHOT_UPDATE_RESTART asks for the real thing)
    if super::test_env("SKYSHOT_UPDATE_TEST").is_some() && super::test_env("SKYSHOT_UPDATE_RESTART").is_none() {
        super::log(&format!("update: would restart {} (start at login: {})", me.display(), AUTOSTART.load(Ordering::SeqCst)));
        super::later(0.5, super::quit);
        return;
    }
    // (as the installer starts it: the new copy signs itself up to start at login again;
    // when it did not start at login, nothing about that is touched)
    let args: &[&str] = if AUTOSTART.load(Ordering::SeqCst) { &["--after-install", "on"] } else { &[] };
    if !super::start_successor(me, args) {
        launch_refused(&pair);
    }
}

fn launch_refused(pair: &Pair) {
    // Launch Services refused to open the validated copy. The old process is still
    // running, so the exchange can be undone immediately.
    if let Ok(data) = serde_json::to_vec(pair) {
        let _ = config::write_safely(&pending(), &data);
    }
    let _ = Copied { path: pair.backup.clone(), id: Some(pair.new) }.write(&copied());
    match pair.restore(&pending(), number, |a, b| swap(a, b).then_some(()).ok_or(crate::rollback::No::Files)) {
        Ok(()) => {
            let _ = std::fs::remove_file(record());
            sweep(&pair.app, running().as_deref());
        }
        Err(path) => say_backup(&path),
    }
}

/// The timer of the travelling bar.
pub fn tick() {
    // (the Mac App Store build has no updater: the App Store updates it. Nothing here runs
    // there, and what only this called is left out of it)
    #[cfg(feature = "appstore")]
    return;
    WIN.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(w) = g.as_mut() {
                if w.view.page == Page::Working {
                    w.view.phase = (w.started.elapsed().as_millis() % 1600) as f32 / 1600.0;
                }
                w.render();
            }
        }
    });
}

/// For the tests: `SKYSHOT_UPDATE_TEST=folder` answers the window by itself (Update, or Later
/// with `SKYSHOT_UPDATE_ANSWER=later`) and saves a picture of the screen at each page.
fn test_drive() {
    // (`SKYSHOT_UPDATE_NEWS=1`: what is new, scrolled by the wheel and the keys, then closed)
    if super::test_env("SKYSHOT_UPDATE_NEWS").is_some() {
        let say = |what: &str| {
            let st = WIN.with(|c| c.borrow().as_ref().map(|w| (w.release.news.len(), w.news.len(), scroll_max(&w.news), w.scroll, w.surface.h)));
            super::log(&format!("update news test: {what}: (versions, lines, last first line, scrolled, window px) {st:?}"));
        };
        say("opened");
        let key = |code: u16| event(Ev::Key(super::surface::KeyEv { code, chars: String::new(), plain: String::new(), cmd: false, shift: false, ctrl: false, opt: false }));
        event(Ev::Wheel(-1.0, false));
        say("a notch of the wheel down");
        for _ in 0..8 {
            event(Ev::Wheel(-3.0, true));
        }
        say("a trackpad down");
        key(119);
        say("End");
        key(126);
        say("Up");
        key(115);
        say("Home");
        super::later(0.5, || {
            close();
            super::log(&format!("update news test: closed {}", WIN.with(|c| c.borrow().is_none())));
        });
        return;
    }
    let Some(dir) = super::test_env("SKYSHOT_UPDATE_TEST").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let snap = move |name: &str| {
        if let Some(s) = capture::screens().first() {
            if let Some((w, h, px)) = capture::capture_points(s.x, s.y, s.w, s.h) {
                let img = crate::output::Image { w: w as u32, h: h as u32, px };
                let _ = std::fs::write(dir.join(name), crate::output::encode_png(&img).unwrap_or_default());
            }
        }
    };
    let later_answer = super::test_env("SKYSHOT_UPDATE_ANSWER").ok_or(()).map(|a| a == "later").unwrap_or(false);
    let (a, b, c) = (snap.clone(), snap.clone(), snap);
    super::later(1.2, move || {
        a("update-1-offer.png");
        if later_answer {
            perform(Act::Later);
            super::log(&format!("update test: later; skipped version is now {:?}", config::get().skipped_version));
            super::later(0.5, super::quit);
        } else {
            perform(Act::Work);
        }
    });
    super::later(1.7, move || {
        if WIN.with(|w| w.borrow().as_ref().map(|w| w.view.page == Page::Working).unwrap_or(false)) {
            b("update-2-working.png")
        }
    });
    super::later(4.0, move || {
        if WIN.with(|w| w.borrow().as_ref().map(|w| w.view.page == Page::Failed).unwrap_or(false)) {
            c("update-3-failed.png");
            super::log("update test: failed page");
            super::quit();
        }
    });
}

#[cfg(test)]
mod signer_tests {
    use super::*;

    /// A small app bundle of this id, signed by `identity` ("-": ad hoc), in `dir`.
    fn app(dir: &Path, name: &str, identity: &str) -> PathBuf {
        let app = dir.join(format!("{name}.app"));
        let bin = app.join("Contents/MacOS");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::copy("/usr/bin/true", bin.join("Skyshot")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Skyshot</string><key>CFBundleIdentifier</key><string>com.zoranmod.skyshot</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>0.0.1</string></dict></plist>",
        )
        .unwrap();
        let ok = Command::new("/usr/bin/codesign")
            .args(["--force", "--timestamp=none", "--identifier", "com.zoranmod.skyshot", "--sign", identity])
            .arg(&app)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "{name} signed by {identity}");
        app
    }

    /// A signing identity of this Mac whose name begins with `kind` and has `also` in it.
    fn identity(kind: &str, also: &str) -> Option<String> {
        let out = Command::new("/usr/bin/security").args(["find-identity", "-p", "codesigning"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        out.lines().filter_map(|l| l.split('"').nth(1)).find(|n| n.starts_with(kind) && n.contains(also)).map(String::from)
    }

    /// The team in `SKYSHOT_DEVELOPER_ID` (its last word, in quotes or not).
    fn team() -> &'static str {
        SKYSHOT_DEVELOPER_ID.trim_end_matches('"').rsplit([' ', '"', '=']).next().unwrap()
    }

    /// Exercise the volume's real exchange primitive with two private test bundles.
    #[test]
    fn an_interrupted_exchange_keeps_both_bundles() {
        let dir = unique(&std::env::temp_dir(), "skyshot-swap");
        let app = dir.join("Skyshot.app");
        let backup = dir.join(".Skyshot.app.old-0123456789abcdef.app");
        let note = dir.join("restore.json");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir(&backup).unwrap();
        let pair = Pair { old: number(&app).unwrap(), new: number(&backup).unwrap(), app, backup };
        // The check fails and a second exchange is refused. The next launch retries it.
        let refused = pair.install(&note, number, |a, b| a == pair.app && swap(a, b), || false);
        assert_eq!(refused, Err(pair.backup.clone()));
        assert_eq!((number(&pair.app), number(&pair.backup)), (Some(pair.new), Some(pair.old)));
        let saved = Pair::read(&note).unwrap();
        saved.restore(&note, number, |a, b| swap(a, b).then_some(()).ok_or(crate::rollback::No::Files)).unwrap();
        assert!(!note.exists());
        assert_eq!(number(&pair.app), Some(pair.old));
        assert_eq!(pair.install(&note, number, swap, || true), Ok(true));
        assert_eq!(number(&pair.app), Some(pair.new));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The downloaded copy is signed and checked twice. A failed start rolls it back
    /// without touching anything outside this test's two folders and test settings.
    #[cfg(not(feature = "appstore"))]
    #[test]
    fn a_refused_launch_returns_the_previous_copy() {
        let Some(own) = identity("Skyshot Local Signing", "").or_else(|| identity("Developer ID Application: ", team())) else { return };
        let dir = unique(&std::env::temp_dir(), "skyshot-restart");
        let me = app(&dir, "Skyshot", &own);
        let new = app(&dir.join("download"), "Skyshot", &own);
        let old = number(&me);
        let signer = signer(&new).unwrap();
        assert!(!replace(&me, &new, &signer, "0.0.2"));
        assert!(number(&me) == old && !copied().exists());
        // (a list of copies that was cut short does not end all updates)
        std::fs::write(copied(), b"[{").unwrap();
        assert!(replace(&me, &new, &signer, "0.0.1"));
        std::fs::remove_file(copied().with_extension("damaged")).unwrap();
        let pair = INSTALLED.lock().unwrap().take().unwrap();
        assert_eq!((number(&me), number(&pair.backup)), (Some(pair.new), old));
        launch_refused(&pair);
        assert_eq!(number(&me), old);
        assert!(!pair.backup.exists() && !pending().exists() && !copied().exists() && !record().exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_copy_waits_only_while_the_installed_one_is_unusable() {
        use crate::rollback::No;
        let Some(own) = identity("Skyshot Local Signing", "").or_else(|| identity("Developer ID Application: ", team())) else { return };
        let dir = unique(&std::env::temp_dir(), "skyshot-damage");
        let me = app(&dir, "Skyshot", &own);
        let old = app(&dir, "old", &own);
        let unsigned = app(&dir, "other", "-");
        assert_eq!(back(&me, &unsigned, &me), Err(No::Never));
        let harm = |p: &Path| std::fs::write(p.join("Contents/MacOS/Skyshot"), b"changed").unwrap();
        harm(&old);
        assert_eq!(back(&me, &old, &me), Err(No::Never));
        assert_eq!(back(&me, &old, &dir.join("missing.app")), Err(No::Files));
        let good = app(&dir, "good", &own);
        let asks = app(&dir, "asks", &own);
        harm(&me);
        assert_eq!(back(&asks, &old, &me), Err(No::Files));
        assert_eq!(back(&asks, &good, &me), Ok(()));
        assert!(whole(&me) && !whole(&good));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The same signer, or Skyshot's Developer ID, takes the copy's place; an ad hoc signature,
    /// another kind of Apple certificate of the same team, or a changed bundle never does.
    /// (It needs the signing identities of the Mac Skyshot is built on: without them, it says so
    /// and checks what it can.)
    #[test]
    fn an_update_is_skyshots_own_by_the_same_signer_or_skyshots_developer_id() {
        let dir = std::env::temp_dir().join(format!("skyshot-signer-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // (ad hoc: no signer at all, and not Skyshot's Developer ID)
        let adhoc = app(&dir, "adhoc", "-");
        assert!(signer(&adhoc).is_none(), "an ad hoc signature names no signer");
        assert!(!by_skyshot_team(&adhoc));
        if identity("Skyshot Local Signing", "").is_some() {
            let old = app(&dir, "old", "Skyshot Local Signing");
            let old2 = app(&dir, "old2", "Skyshot Local Signing");
            let (a, b) = (signer(&old).unwrap(), signer(&old2).unwrap());
            assert!(skyshots_own(&a, &b, &old2), "the same signer");
            assert!(!by_skyshot_team(&old), "this Mac's own certificate is not the Developer ID");
        } else {
            eprintln!("(no \"Skyshot Local Signing\" here: the same-signer case is left out)");
        }
        if let Some(dev_id) = identity("Developer ID Application: ", team()) {
            let new = app(&dir, "new", &dev_id);
            assert!(by_skyshot_team(&new), "Skyshot's Developer ID");
            assert!(skyshots_own("identifier \"com.zoranmod.skyshot\" and certificate leaf = H\"00\"", &signer(&new).unwrap(), &new), "2.6.2's signer takes 2.6.3's");
            // (changed after signing: not whole, so not Skyshot's own)
            std::fs::write(new.join("Contents/MacOS/Skyshot"), b"changed").unwrap();
            assert!(!by_skyshot_team(&new), "a changed bundle is refused");
        } else {
            eprintln!("(no Developer ID here: its cases are left out)");
        }
        if let Some(apple_dev) = identity("Apple Development: ", "") {
            let other = app(&dir, "other", &apple_dev);
            assert!(!by_skyshot_team(&other), "the same team's development certificate is not the Developer ID");
            assert!(!skyshots_own("identifier \"com.zoranmod.skyshot\" and certificate leaf = H\"00\"", &signer(&other).unwrap(), &other));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
