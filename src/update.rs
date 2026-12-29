//! Looking for a newer Skyshot: what GitHub says the latest release is, and whether that is
//! newer than this program. Asking GitHub, downloading and putting the new program in place are
//! each system's own (src/win/update.rs, src/mac/update.rs); the window that offers it is ui/update.rs.
//!
//! Nothing about the user is sent: the question is one plain request for a public page.

/// Put -q first so a personal curl configuration cannot add destinations,
/// output files, proxy credentials or weaker transport options to an update.
pub(crate) fn curl(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.arg("-q");
    command
}

/// Maximum size of the public release list, including the notes.
const PAGE_MAX: u64 = 2_000_000;

fn read_page(bytes: impl std::io::Read) -> Option<String> {
    use std::io::Read;
    let mut page = Vec::new();
    bytes.take(PAGE_MAX + 1).read_to_end(&mut page).ok()?;
    (page.len() as u64 <= PAGE_MAX).then(|| String::from_utf8_lossy(&page).into_owned())
}

/// Read from a pipe instead of buffering unbounded command output. A
/// missing Content-Length or an old curl must not defeat the body limit.
pub(crate) fn page(mut command: std::process::Command, options: &[&str], url: &str) -> Option<String> {
    use std::process::Stdio;
    let mut child = command.args(["-fsSL", "--max-time", "15", "--max-filesize", &PAGE_MAX.to_string(), "-A", "Skyshot", "-H", "Accept: application/vnd.github+json"])
        .args(options).arg("--").arg(url).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let body = child.stdout.take().and_then(read_page);
    if body.is_none() { let _ = child.kill(); }
    child.wait().ok()?.success().then_some(body).flatten()
}

#[test]
fn a_long_update_reply_stops_at_the_first_excess_byte() {
    assert_eq!(curl("curl").get_args().next(), Some(std::ffi::OsStr::new("-q")));
    use std::io::Read;
    let mut made = std::io::repeat(b' ').take(PAGE_MAX * 2);
    assert!(read_page(&mut made).is_none());
    assert_eq!(made.limit(), PAGE_MAX - 1);
    assert_eq!(read_page(&b"[]"[..]).as_deref(), Some("[]"));
}

/// Where GitHub says what the latest release is.
pub const LATEST: &str = "https://api.github.com/repos/zoranmod/skyshot/releases/latest";

/// Where GitHub lists the releases, newest first, with their notes: asked where the latest one is
/// different from this program (`ask`).
pub const RELEASES: &str = "https://api.github.com/repos/zoranmod/skyshot/releases?per_page=40";

/// One point of what is new, as pieces of (text, bold).
pub type Point = Vec<(String, bool)>;

/// A release found on GitHub.
#[derive(Clone)]
pub struct Release {
    /// "1.4.0"
    pub version: String,
    /// Where this system's file of it is downloaded from.
    pub url: String,
    /// The SHA-256 of that file as GitHub gives it (hexadecimal, lower case); None when the
    /// answer has none.
    pub digest: Option<String>,
    /// What is new, by version, newest first, from the notes (`news`): this release's own, or
    /// every one since this program's version (`news_since`); empty when they do not say.
    pub news: Vec<(String, Vec<Point>)>,
}

/// This system's name as the release notes write it in front of a point that is its own.
pub const SYSTEM: &str = if cfg!(target_os = "macos") { "Mac" } else { "Windows" };

/// At most this many points of what is new, each at most this long (the notes are the
/// project's own, but an answer is never trusted to be small).
const NEWS_POINTS: usize = 16;
const NEWS_CHARS: usize = 600;

/// At most this many points in all, over every version told of.
const NEWS_ALL: usize = 90;

/// What is new in every release after version `have` up to version `upto`, newest first, from
/// GitHub's list of releases (`RELEASES`): drafts and pre-releases left out, and versions
/// whose notes say nothing new.
pub fn news_since(json: &str, have: &str, upto: &str, system: &str) -> Vec<(String, Vec<Point>)> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let mut found: Vec<(Vec<u32>, String, Vec<Point>)> = Vec::new();
    for r in &list {
        let flag = |k: &str| r.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        if flag("draft") || flag("prerelease") {
            continue;
        }
        let Some(version) = version_of(r) else { continue };
        let Some(n) = numbers(&version) else { continue };
        if !newer(&version, have) || newer(&version, upto) || found.iter().any(|f| f.1 == version) {
            continue;
        }
        let points = r.get("body").and_then(|b| b.as_str()).map(|b| news(b, system)).unwrap_or_default();
        if !points.is_empty() {
            found.push((n, version, points));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut left = NEWS_ALL;
    let mut out = Vec::new();
    for (_, v, mut points) in found {
        if left == 0 {
            break;
        }
        points.truncate(left);
        left -= points.len();
        out.push((v, points));
    }
    out
}

/// A point without the asides only a Mac needs, for the other system: "Ctrl+H (Cmd+H on a
/// Mac)" says "Ctrl+H", "(on a Mac, the page setup)" goes. An aside that also says something
/// for this system ("(**Ctrl+…**, **Option+…** on a Mac)") stays.
fn without_mac_asides(point: &str) -> String {
    let mut out = String::new();
    let mut rest = point;
    while let Some(open) = rest.find(" (") {
        let Some(len) = rest[open + 2..].find(')') else { break };
        let inner = &rest[open + 2..open + 2 + len];
        let mac_only = !inner.contains('(') && !inner.contains("Ctrl") && ((inner.ends_with(" on a Mac") && !inner.contains(',')) || inner.starts_with("on a Mac,"));
        out.push_str(&rest[..open]);
        if !mac_only {
            out.push_str(&rest[open..open + 3 + len]);
        }
        rest = &rest[open + 3 + len..];
    }
    out.push_str(rest);
    out
}

/// What is new in a release, from its notes (Markdown, as `docs/releases/*.md`): the points
/// under the line "New in …", each as pieces of (text, bold). A point for the other system
/// ("**Mac:** …" on Windows) is left out; this system's name in front of its own is taken away.
pub fn news(body: &str, system: &str) -> Vec<Point> {
    let mut points: Vec<String> = Vec::new();
    let mut inside = false;
    for line in body.lines() {
        let t = line.trim();
        if !inside {
            // ("New in 2.5.0:", or as a Markdown heading, "## New in 2.6.0", as 2.6.0's notes
            // were first written: its points were then never shown)
            let h = t.trim_start_matches('#').trim();
            inside = h.starts_with("New in ") && (h.ends_with(':') || h.len() < t.len());
            continue;
        }
        if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            points.push(rest.trim().to_string());
        } else if t.is_empty() {
            // (empty lines may stand between the points; the first other line ends them)
            continue;
        } else if line.starts_with(' ') && !points.is_empty() {
            // (a point written on more than one line)
            let last = points.last_mut().unwrap();
            last.push(' ');
            last.push_str(t);
        } else if !points.is_empty() {
            break;
        }
    }
    let mut out = Vec::new();
    for point in points {
        let mut p: String = point.replace('`', "");
        if system != "Mac" {
            p = without_mac_asides(&p);
        }
        for other in ["Windows", "Mac"] {
            let tag = format!("**{other}:**");
            if let Some(rest) = p.strip_prefix(&tag) {
                if other != system {
                    p.clear();
                } else {
                    let rest = rest.trim_start();
                    let mut c = rest.chars();
                    p = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
                }
            }
        }
        if p.is_empty() {
            continue;
        }
        let p: String = p.chars().take(NEWS_CHARS).collect();
        // ("**bold** plain **bold**": every other piece between the stars is bold)
        let pieces: Vec<(String, bool)> = p.split("**").enumerate().filter(|(_, t)| !t.is_empty()).map(|(i, t)| (t.to_string(), i % 2 == 1)).collect();
        if !pieces.is_empty() {
            out.push(pieces);
        }
        if out.len() == NEWS_POINTS {
            break;
        }
    }
    out
}

/// A look is under way (the panel shows a turning mark).
static CHECKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A look begins (each system calls it when it asks GitHub).
pub fn begin() {
    CHECKING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// A look is over (on the main thread): `ok` when GitHub answered.
pub fn done(ok: bool) {
    CHECKING.store(false, std::sync::atomic::Ordering::SeqCst);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    crate::config::update(|c| {
        c.update_checked_at = now;
        c.update_check_ok = ok;
    });
}

pub fn checking() -> bool {
    CHECKING.load(std::sync::atomic::Ordering::SeqCst)
}

/// Each system tells what its look found: the release's version, or None when GitHub gave
/// no answer or no release. A newer one is remembered in the settings (put off or skipped, it
/// is still there, also after Skyshot was closed and opened again: the line under "Check for
/// updates" says so instead of "Up to date").
pub fn note_found(version: Option<&str>) {
    let v = version.filter(|v| update_for(v, current())).unwrap_or("").to_string();
    if crate::config::get().update_available != v {
        crate::config::update(|c| c.update_available = v);
    }
}

/// The newer version the last look found, if there is one (a version this program has
/// reached since is none).
pub fn available() -> Option<String> {
    Some(crate::config::get().update_available).filter(|v| update_for(v, current()))
}

/// What the panel says under "Check for updates".
pub fn status() -> String {
    if checking() {
        return "Asking GitHub…".into();
    }
    let c = crate::config::get();
    let available = available();
    match (c.update_checked_at, c.update_check_ok) {
        (0, _) => "Not checked yet".into(),
        (at, true) => match available {
            Some(v) => format!("Version {v} is available · {}", ago(at)),
            None => format!("Up to date · {}", ago(at)),
        },
        (at, false) => format!("No answer · {}", ago(at)),
    }
}

/// "just now", "5 min ago", "3 h ago", "2 d ago".
fn ago(at: u64) -> String {
    match crate::history::age(at).as_str() {
        "now" => "just now".into(),
        a => format!("{a} ago"),
    }
}

/// The version of this program.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// No newer one than this.
pub fn nothing() -> Release {
    Release {
        version: current().into(),
        url: String::new(),
        digest: None,
        news: Vec::new(),
    }
}

/// Asks GitHub for the newest release this program can go to (`asset`: this system's file of it).
/// None: no answer. `get` fetches one address as text: a plain request for a public page, and
/// nothing about the user or this computer goes with it.
///
/// The latest release alone, when that is this version. Else also the list of releases, for what
/// is new in each since this one, and because the latest may be of another major version: the
/// newest of its own is still offered then. (`SKYSHOT_UPDATE_URL` points a test at a made-up answer,
/// `SKYSHOT_RELEASES_URL` at a made-up list.)
pub fn ask(get: impl Fn(&str) -> Option<String>, asset: &str) -> Option<Release> {
    let read = |test: &str, usual: &str| {
        let text = get(&crate::test_env(test).unwrap_or_else(|| usual.to_string()))?;
        serde_json::from_str::<serde_json::Value>(&text).ok().map(|v| (v, text))
    };
    pick(read("SKYSHOT_UPDATE_URL", LATEST)?.0, || read("SKYSHOT_RELEASES_URL", RELEASES), asset, current())
}

/// (`ask`, for a program of version `have`)
fn pick(latest: serde_json::Value, list: impl Fn() -> Option<(serde_json::Value, String)>, asset: &str, have: &str) -> Option<Release> {
    let version = version_of(&latest)?;
    if version == have {
        return Some(nothing());
    }
    // A release published last may have a lower number.
    let latest = release(&latest, asset).filter(|_| update_for(&version, have));
    let Some((list, text)) = list() else { return latest };
    let flag = |r: &serde_json::Value, k: &str| r.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let Some(entries) = list.as_array() else { return latest };
    let others = entries.iter().filter(|r| !flag(r, "draft") && !flag(r, "prerelease"));
    let others = others.filter_map(|r| release(r, asset)).filter(|r| update_for(&r.version, have));
    let Some(mut best) = latest.into_iter().chain(others).max_by_key(|r| numbers(&r.version)) else { return Some(nothing()) };
    let news = news_since(&text, have, &best.version, SYSTEM);
    if !news.is_empty() {
        best.news = news;
    }
    Some(best)
}

/// A release's version: its tag without the "v".
fn version_of(v: &serde_json::Value) -> Option<String> {
    let tag = v.get("tag_name")?.as_str()?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    numbers(version).map(|_| version.to_owned())
}

/// Reads one release as GitHub describes it: its version and the download address of the file
/// called `asset` ("Skyshot-mac.zip", "Skyshot-Setup.exe").
fn release(v: &serde_json::Value, asset: &str) -> Option<Release> {
    let version = version_of(v)?;
    let file = v.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset))?;
    let url = file.get("browser_download_url")?.as_str()?.to_string();
    // ("sha256:34fa…": only that kind is understood)
    let digest = file.get("digest").and_then(|d| d.as_str()).and_then(|d| d.strip_prefix("sha256:")).map(|d| d.trim().to_lowercase()).filter(|d| d.len() == 64 && d.chars().all(|c| c.is_ascii_hexdigit()));
    // Only from the project's own releases, whatever the answer says. (A test that points
    // Skyshot at its own made-up answer with SKYSHOT_UPDATE_URL may use a file on this disk.)
    // (exactly that release's file: the tag and the file's name, nothing else on the way)
    let own = url == format!("https://github.com/zoranmod/skyshot/releases/download/v{version}/{asset}");
    let test = crate::test_env("SKYSHOT_UPDATE_URL").is_some() && url.starts_with("file://");
    let points = v.get("body").and_then(|b| b.as_str()).map(|b| news(b, SYSTEM)).unwrap_or_default();
    let news = if points.is_empty() { Vec::new() } else { vec![(version.clone(), points)] };
    (own || test).then_some(Release { version, url, digest, news })
}

/// Whether a downloaded file is the one GitHub described: `sha256` is the file's SHA-256 as
/// each system worked it out (hexadecimal; None when it could not). A release whose answer
/// carries no checksum is not taken (every release since 1.3.0 has one).
pub fn digest_matches(release: &Release, sha256: Option<&str>) -> bool {
    match (&release.digest, sha256) {
        (Some(want), Some(got)) => got.trim().eq_ignore_ascii_case(want),
        _ => false,
    }
}

/// "1.4.0" as numbers, for comparing; None when it is not a version.
fn numbers(v: &str) -> Option<Vec<u32>> {
    // At most four decimal components, as in the version resource.
    const PARTS: usize = 4;
    const DIGITS: usize = 10;
    if v.len() > PARTS * (DIGITS + 1) { return None; }
    let parts: Option<Vec<u32>> = v.split('.').map(|p| {
        if p.len() > DIGITS || !p.bytes().all(|b| b.is_ascii_digit()) { return None; }
        p.parse().ok()
    }).collect();
    parts.filter(|p| p.len() <= PARTS)
}

/// Whether version `found` is newer than version `have`.
pub fn newer(found: &str, have: &str) -> bool {
    match (numbers(found), numbers(have)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Whether version `found` is an update for this program: newer, and of the same major
/// version (a 2.x copy is offered 2.x releases only, never a 3.x as an ordinary update).
fn update_for(found: &str, have: &str) -> bool {
    newer(found, have) && numbers(found).map(|v| v[0]) == numbers(have).map(|v| v[0])
}

/// Whether to offer a release: it is an update for this program and, when Skyshot looked by
/// itself, it is not the one the user put off with "Later" (asked by hand, it is offered again).
pub fn worth_offering(found: &str, manual: bool) -> bool {
    update_for(found, current()) && (manual || crate::config::get().skipped_version != found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (the tests here change the same settings: one at a time)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_found_version_is_still_known_after_a_restart() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let same = format!("{}.999.0", current().split('.').next().unwrap());
        note_found(Some(&same));
        done(true);
        // (a restart keeps nothing but the settings: the answer is read from them)
        assert_eq!(crate::config::get().update_available, same);
        assert!(status().starts_with(&format!("Version {same} is available")), "{}", status());
        note_found(None);
        assert!(status().starts_with("Up to date"), "{}", status());
    }

    /// A 2.x copy is offered only 2.x releases: a release of another major version, if one
    /// ever were the latest, is not offered as an ordinary update, nor said to be available.
    #[test]
    fn only_releases_of_this_major_version_are_offered() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let major = current().split('.').next().unwrap().parse::<u32>().unwrap();
        let next = format!("{}.0.0", major + 1);
        let same = format!("{major}.999.0");
        assert!(!worth_offering(&next, true));
        assert!(!worth_offering(&next, false));
        assert!(worth_offering(&same, true));
        note_found(Some(&next));
        assert_eq!(available(), None);
        note_found(Some(&same));
        assert_eq!(available(), Some(same.clone()));
        note_found(None);
    }

    /// Of all the releases the newest one of this major version is found, whichever GitHub calls
    /// the latest: with 2.1.0 there, a 1.6.3 is still offered 1.6.5. And no more is asked than it
    /// takes.
    #[test]
    fn the_newest_release_of_its_own_series_is_found() {
        const FILE: &str = "Skyshot-Setup.exe";
        let rel = |v: &str| serde_json::json!({"tag_name": format!("v{v}"), "body": format!("New in {v}:\n\n- **What {v} brings.** So."), "assets": [{"name": FILE, "browser_download_url": format!("https://github.com/zoranmod/skyshot/releases/download/v{v}/{FILE}")}]});
        let with = |mut r: serde_json::Value, k: &str, v: serde_json::Value| {
            r[k] = v;
            r
        };
        let asked = std::cell::Cell::new(0);
        let look = |latest: serde_json::Value, list: Option<Vec<serde_json::Value>>, have: &str| {
            asked.set(1);
            let list = || {
                asked.set(asked.get() + 1);
                list.clone().map(|l| (serde_json::json!(l), serde_json::json!(l).to_string()))
            };
            let found = pick(latest, list, FILE, have).map(|r| (r.version, r.news.into_iter().map(|n| n.0).collect::<Vec<_>>()));
            (found, asked.get())
        };
        let said = |v: &str, news: &[&str]| Some((v.to_string(), news.iter().map(|n| n.to_string()).collect::<Vec<_>>()));
        let none = said(current(), &[]);
        let all = || Some(vec![rel("2.1.0"), rel("1.6.5"), with(rel("1.6.9"), "draft", true.into()), with(rel("1.6.8"), "prerelease", true.into()), rel("2.0.0"), with(rel("1.6.7"), "assets", serde_json::json!([])), rel("1.6.4"), rel("1.6.10x"), rel("1.6.3")]);
        // (the latest is this one: one question, as ever)
        assert_eq!(look(rel("1.6.3"), all(), "1.6.3"), (none.clone(), 1));
        // A backfilled release can have an older number than the installed one.
        assert_eq!(look(rel("1.6.2"), all(), "1.6.3"), (said("1.6.5", &["1.6.5", "1.6.4"]), 2), "a lower release hid a newer update");
        assert_eq!(look(rel("1.6.2"), None, "1.6.3"), (None, 2));
        // (the latest is newer, of its own series)
        assert_eq!(look(rel("1.6.5"), all(), "1.6.3"), (said("1.6.5", &["1.6.5", "1.6.4"]), 2));
        assert_eq!(look(rel("1.6.5"), None, "1.6.3"), (said("1.6.5", &["1.6.5"]), 2));
        // (another series has the latest, the newer one or the older one)
        assert_eq!(look(rel("2.1.0"), all(), "1.6.3"), (said("1.6.5", &["1.6.5", "1.6.4"]), 2));
        assert_eq!(look(rel("1.6.5"), all(), "2.0.0"), (said("2.1.0", &["2.1.0"]), 2));
        assert_eq!(look(rel("2.1.0"), all(), "1.6.5"), (none.clone(), 2), "nothing newer in its own series");
        // (the latest has no file for this system yet: the newest that has one)
        assert_eq!(look(with(rel("1.6.6"), "assets", serde_json::json!([])), all(), "1.6.3"), (said("1.6.5", &["1.6.5", "1.6.4"]), 2));
        // (what is not known is not called up to date)
        assert_eq!(look(rel("2.1.0"), None, "1.6.3"), (None, 2));
        assert_eq!(look(serde_json::json!({"message": "rate limit"}), all(), "1.6.3"), (None, 1));
        let missing = || Some((serde_json::json!({"message":"try later"}), String::new()));
        assert!(pick(rel("2.1.0"), missing, FILE, "1.6.3").is_none(), "an invalid list is not proof that the program is up to date");
        assert_eq!(pick(rel("1.6.5"), missing, FILE, "1.6.3").unwrap().version, "1.6.5");
    }

    #[test]
    fn a_version_this_program_has_reached_is_not_offered() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        note_found(Some(current()));
        assert_eq!(available(), None);
        note_found(Some("0.0.1"));
        assert_eq!(available(), None);
        crate::config::update(|c| c.update_available = current().to_string());
        done(true);
        assert!(status().starts_with("Up to date"), "{}", status());
        crate::config::update(|c| c.update_available = String::new());
    }

    #[test]
    fn what_is_new_is_read_from_the_release_notes() {
        let notes = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/releases/2.1.1.md")).unwrap();
        let win = news(&notes, "Windows");
        let mac = news(&notes, "Mac");
        // the nine points of 2.1.1, less the one for the other system
        assert_eq!(win.len(), 8);
        assert_eq!(mac.len(), 8);
        assert_eq!(win[0][0], ("Hide private details.".to_string(), true));
        assert!(win[0][1].0.starts_with(" One button") && !win[0][1].1);
        // (bold in the middle of a point stays bold)
        assert!(win[0].iter().any(|(t, b)| *b && t == "Ctrl+H"));
        // this system's name is taken away from its own point, which starts with a capital
        assert!(win[7][0].0.starts_with("If a Skyshot that is already running"), "{:?}", win[7]);
        assert!(mac[7][0].0.starts_with("The first start of a new version"), "{:?}", mac[7]);
        assert!(!win.iter().flatten().any(|(t, _)| t.contains("login item")));
        // the asides only a Mac needs are left out on Windows, and kept on a Mac
        let hide: String = win[0].iter().map(|p| p.0.as_str()).collect();
        assert!(hide.contains("Ctrl+H") && !hide.contains("on a Mac"), "{hide}");
        let hide_mac: String = mac[0].iter().map(|p| p.0.as_str()).collect();
        assert!(hide_mac.contains("(Cmd+H on a Mac)"), "{hide_mac}");
        assert_eq!(without_mac_asides("Settings (on a Mac, the page setup) and quality"), "Settings and quality");
        assert_eq!(without_mac_asides("its own shortcut (**Ctrl+Shift+Print Screen**, **Option+Shift+T** on a Mac)."), "its own shortcut (**Ctrl+Shift+Print Screen**, **Option+Shift+T** on a Mac).");
        assert_eq!(without_mac_asides("the screen (in points on a Mac, as macOS's own tools say it)"), "the screen (in points on a Mac, as macOS's own tools say it)");
        assert_eq!(without_mac_asides("hold Ctrl (Cmd on a Mac) or (unclosed"), "hold Ctrl or (unclosed");
        // nothing from before the list or after it
        assert!(!win.iter().flatten().any(|(t, _)| t.contains("Run anyway") || t.contains("Setup.exe")));
        // 2.1.2's notes, written the same way, and through GitHub's answer (with CR LF)
        let notes = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/releases/2.1.2.md")).unwrap();
        let json = serde_json::json!({"tag_name": "v2.1.2", "body": notes.replace("\r\n", "\n").replace('\n', "\r\n"), "assets": [{"name": "Skyshot-Setup.exe", "browser_download_url": "https://github.com/zoranmod/skyshot/releases/download/v2.1.2/Skyshot-Setup.exe"}]});
        let r = release(&json, "Skyshot-Setup.exe").unwrap();
        assert_eq!(r.news.len(), 1);
        assert_eq!(r.news[0].0, "2.1.2");
        assert_eq!(r.news[0].1.len(), 2);
        assert_eq!(r.news[0].1[0][0].0, "Swipe the card in the corner away.");
        // notes with no such list, or none at all: nothing is said
        assert!(news("Just a fix.", "Windows").is_empty());
        let json = serde_json::json!({"tag_name": "v2.1.2", "assets": [{"name": "Skyshot-Setup.exe", "browser_download_url": "https://github.com/zoranmod/skyshot/releases/download/v2.1.2/Skyshot-Setup.exe"}]});
        assert!(release(&json, "Skyshot-Setup.exe").unwrap().news.is_empty());
        // 2.2.0's notes: every point shows; the Mac's own only on a Mac, the asides gone on Windows
        let notes = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/releases/2.2.0.md")).unwrap();
        let (win, mac) = (news(&notes, "Windows"), news(&notes, "Mac"));
        assert_eq!((win.len(), mac.len()), (11, 12));
        let text = |v: &Vec<Point>| v.iter().map(|p| p.iter().map(|t| t.0.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n");
        assert!(!text(&win).contains("on a Mac") && text(&mac).contains("Option+Shift+F"), "{}", text(&win));
        assert!(text(&win).starts_with("Freeform area.") && text(&win).contains("Ctrl+Alt+Print Screen"));
        // a list that goes on and on is cut
        let long = format!("New in 9.0:\n\n{}", "- **A.** b\n".repeat(100));
        assert_eq!(news(&long, "Windows").len(), NEWS_POINTS);
    }

    /// The points under "New in" are found also when it is a Markdown heading without the colon.
    #[test]
    fn news_under_a_markdown_heading_are_found_too() {
        let body = "Intro line.\n\n## New in 2.6.0\n\n- **Sound** in recordings.\n- Redact.\n\nThanks.";
        assert_eq!(news(body, "Windows").len(), 2);
        assert!(news("## Something else\n- not this", "Windows").is_empty());
    }

    #[test]
    fn one_who_skipped_versions_is_told_what_came_in_each() {
        let rel = |v: &str, body: &str| serde_json::json!({"tag_name": format!("v{v}"), "draft": false, "prerelease": false, "body": body});
        let notes = |v: &str| std::fs::read_to_string(format!("{}/docs/releases/{v}.md", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut draft = rel("2.2.0", "New in 2.2.0:\n\n- **Not yet.**\n");
        draft["draft"] = serde_json::json!(true);
        let list = serde_json::json!([draft, rel("2.1.2", &notes("2.1.2")), rel("2.1.1", &notes("2.1.1")), rel("2.1.0", &notes("2.1.0")), rel("2.0.0", &notes("2.0.0")), rel("1.9.0", "Fixes only.")]).to_string();
        // from 2.0.0 to 2.1.2: the three after it, newest first; the draft and older ones not
        let got = news_since(&list, "2.0.0", "2.1.2", "Windows");
        let versions: Vec<&str> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(versions, ["2.1.2", "2.1.1", "2.1.0"]);
        assert_eq!(got[0].1[0][0].0, "Swipe the card in the corner away.");
        assert_eq!(got[1].1.len(), 8);
        // from the one before the latest: only the latest
        assert_eq!(news_since(&list, "2.1.1", "2.1.2", "Mac").len(), 1);
        // notes with nothing new are left out; nothing is said for a broken answer
        assert!(news_since(&list, "1.8.0", "1.9.0", "Windows").is_empty());
        assert!(news_since("{}", "1.0.0", "9.0.0", "Windows").is_empty());
        // every release's notes so far say what is new on both systems
        for v in ["1.6.0", "1.7.0", "1.8.0", "1.9.0", "1.10.0", "1.11.0", "2.0.0", "2.1.0", "2.1.1", "2.1.2"] {
            assert!(!news(&notes(v), "Windows").is_empty() && !news(&notes(v), "Mac").is_empty(), "{v}");
        }
        // many versions at once are cut at the limit
        let many: Vec<serde_json::Value> = (0..40).map(|i| rel(&format!("3.{i}.0"), &format!("New in 3.{i}.0:\n\n{}", "- **A.** b\n".repeat(5)))).collect();
        let got = news_since(&serde_json::Value::Array(many).to_string(), "2.0.0", "9.0.0", "Windows");
        assert_eq!(got.iter().map(|g| g.1.len()).sum::<usize>(), NEWS_ALL);
        assert_eq!(got[0].0, "3.39.0");
    }

    #[test]
    fn a_release_tag_has_only_one_prefix_and_decimal_parts() {
        for bad in ["vv2.6.4", "v2.6.4\n", "v+2.6.4", "v 2.6.4", "v2.6.4.0.0"] {
            assert!(version_of(&serde_json::json!({"tag_name":bad})).is_none(), "{bad}");
        }
        assert_eq!(version_of(&serde_json::json!({"tag_name":"v2.6.4"})).as_deref(), Some("2.6.4"));
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0", "1.99.99"));
        // (1.11.0 offers 2.0.0, and 2.0.0 is not offered 1.11.0)
        assert!(newer("2.0.0", "1.11.0"));
        assert!(!newer("1.11.0", "2.0.0"));
        assert!(!newer("1.10.0", "1.10.0"));
        assert!(!newer("latest", "1.0.0"));
        assert!(!newer("", "1.0.0"));
    }
}
