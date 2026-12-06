//! Looking for a newer Skyshot: what GitHub says the latest release is, and whether that is
//! newer than this program. Asking GitHub, downloading and putting the new program in place are
//! each system's own (src/win/update.rs, src/mac/update.rs); the window that offers it is ui/update.rs.
//!
//! Nothing about the user is sent: the question is one plain request for a public page.

/// Where GitHub says what the latest release is.
pub const LATEST: &str = "https://api.github.com/repos/zoranmod/skyshot/releases/latest";

/// Where GitHub lists the releases, newest first, with their notes: asked once a newer one was
/// found, so that one who skipped versions is told what came in each of them.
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
        let Some(version) = r.get("tag_name").and_then(|t| t.as_str()).map(|t| t.trim_start_matches('v').to_string()) else { continue };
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
            inside = t.starts_with("New in ") && t.ends_with(':');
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
    let v = version.filter(|v| newer(v, current())).unwrap_or("").to_string();
    if crate::config::get().update_available != v {
        crate::config::update(|c| c.update_available = v);
    }
}

/// The newer version the last look found, if there is one (a version this program has
/// reached since is none).
pub fn available() -> Option<String> {
    Some(crate::config::get().update_available).filter(|v| newer(v, current()))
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

/// The release notes of every version, newest first, carried in the program itself: what is
/// new is shown once after an update with no need to ask GitHub. (A new version's notes are
/// added here as they are written; a test makes sure none is missing.)
pub const NOTES: &[(&str, &str)] = &[
    ("2.2.0", include_str!("../docs/releases/2.2.0.md")),
    ("2.1.3", include_str!("../docs/releases/2.1.3.md")),
    ("2.1.2", include_str!("../docs/releases/2.1.2.md")),
    ("2.1.1", include_str!("../docs/releases/2.1.1.md")),
    ("2.1.0", include_str!("../docs/releases/2.1.0.md")),
    ("2.0.0", include_str!("../docs/releases/2.0.0.md")),
    ("1.11.0", include_str!("../docs/releases/1.11.0.md")),
    ("1.10.0", include_str!("../docs/releases/1.10.0.md")),
    ("1.9.0", include_str!("../docs/releases/1.9.0.md")),
    ("1.8.0", include_str!("../docs/releases/1.8.0.md")),
    ("1.7.0", include_str!("../docs/releases/1.7.0.md")),
    ("1.6.0", include_str!("../docs/releases/1.6.0.md")),
];

/// What is new to show once, at the first start of this version after an update: every
/// version after `seen` (the last one that started here, or whose notes the update window
/// showed) up to this one, newest first, from `NOTES`. Nothing for a fresh install, nor when
/// this version was seen already; with no version known (settings from before 2.2.0), this
/// version's own.
pub fn after_update(fresh: bool, seen: &str, system: &str) -> Vec<(String, Vec<Point>)> {
    after_update_of(current(), fresh, seen, system)
}

pub fn after_update_of(this: &str, fresh: bool, seen: &str, system: &str) -> Vec<(String, Vec<Point>)> {
    if fresh || seen == this || newer(seen, this) {
        return Vec::new();
    }
    let have = if numbers(seen).is_some() { seen.to_string() } else {
        // (the one before this: only this version's own)
        NOTES.iter().map(|n| n.0).find(|v| newer(this, v)).unwrap_or("0.0.0").to_string()
    };
    let json = serde_json::Value::Array(NOTES.iter().map(|(v, body)| serde_json::json!({ "tag_name": format!("v{v}"), "body": body })).collect()).to_string();
    news_since(&json, &have, this, system)
}

/// Reads GitHub's answer: the release's version (its tag without the "v") and the download
/// address of the file called `asset` ("Skyshot-mac.zip", "Skyshot-Setup.exe").
pub fn parse(json: &str, asset: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let version = v.get("tag_name")?.as_str()?.trim_start_matches('v').to_string();
    let file = v.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset))?;
    let url = file.get("browser_download_url")?.as_str()?.to_string();
    // ("sha256:34fa…": only that kind is understood)
    let digest = file.get("digest").and_then(|d| d.as_str()).and_then(|d| d.strip_prefix("sha256:")).map(|d| d.trim().to_lowercase()).filter(|d| d.len() == 64 && d.chars().all(|c| c.is_ascii_hexdigit()));
    // Only from the project's own releases, whatever the answer says. (A test that points
    // Skyshot at its own made-up answer with SKYSHOT_UPDATE_URL may use a file on this disk.)
    // (exactly that release's file: the tag and the file's name, nothing else on the way)
    let own = numbers(&version).is_some() && url == format!("https://github.com/zoranmod/skyshot/releases/download/v{version}/{asset}");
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
    let parts: Option<Vec<u32>> = v.trim().split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

/// Whether version `found` is newer than version `have`.
pub fn newer(found: &str, have: &str) -> bool {
    match (numbers(found), numbers(have)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Whether to offer a release: it is newer than this program and, when Skyshot looked by
/// itself, it is not the one the user put off with "Later" (asked by hand, it is offered again).
pub fn worth_offering(found: &str, manual: bool) -> bool {
    newer(found, current()) && (manual || crate::config::get().skipped_version != found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (the tests here change the same settings: one at a time)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_found_version_is_still_known_after_a_restart() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        note_found(Some("999.0.0"));
        done(true);
        // (a restart keeps nothing but the settings: the answer is read from them)
        assert_eq!(crate::config::get().update_available, "999.0.0");
        assert!(status().starts_with("Version 999.0.0 is available"), "{}", status());
        note_found(None);
        assert!(status().starts_with("Up to date"), "{}", status());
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
        let r = parse(&json.to_string(), "Skyshot-Setup.exe").unwrap();
        assert_eq!(r.news.len(), 1);
        assert_eq!(r.news[0].0, "2.1.2");
        assert_eq!(r.news[0].1.len(), 2);
        assert_eq!(r.news[0].1[0][0].0, "Swipe the card in the corner away.");
        // notes with no such list, or none at all: nothing is said
        assert!(news("Just a fix.", "Windows").is_empty());
        let json = serde_json::json!({"tag_name": "v2.1.2", "assets": [{"name": "Skyshot-Setup.exe", "browser_download_url": "https://github.com/zoranmod/skyshot/releases/download/v2.1.2/Skyshot-Setup.exe"}]});
        assert!(parse(&json.to_string(), "Skyshot-Setup.exe").unwrap().news.is_empty());
        // 2.2.0's notes: every point shows; the Mac's own only on a Mac, the asides gone on Windows
        let notes = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/releases/2.2.0.md")).unwrap();
        let (win, mac) = (news(&notes, "Windows"), news(&notes, "Mac"));
        assert_eq!((win.len(), mac.len()), (12, 13));
        let text = |v: &Vec<Point>| v.iter().map(|p| p.iter().map(|t| t.0.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n");
        assert!(!text(&win).contains("on a Mac") && text(&mac).contains("Option+Shift+F"), "{}", text(&win));
        assert!(text(&win).starts_with("Freeform area.") && text(&win).contains("Ctrl+Alt+Print Screen"));
        // a list that goes on and on is cut
        let long = format!("New in 9.0:\n\n{}", "- **A.** b\n".repeat(100));
        assert_eq!(news(&long, "Windows").len(), NEWS_POINTS);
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

    #[test]
    fn what_is_new_is_shown_once_after_an_update_from_the_notes_in_the_program() {
        // every version's notes are in the program, newest first
        let mut files: Vec<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/releases")).unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".md").map(String::from)).collect();
        files.sort_by(|a, b| numbers(b).cmp(&numbers(a)));
        assert_eq!(NOTES.iter().map(|n| n.0.to_string()).collect::<Vec<_>>(), files, "a release's notes are missing from NOTES");
        assert_eq!(NOTES[0].0, current(), "this version's notes come first");
        // from 2.1.1 to 2.2.0: the three since, newest first
        let got = after_update_of("2.2.0", false, "2.1.1", "Windows");
        assert_eq!(got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["2.2.0", "2.1.3", "2.1.2"]);
        // the Mac's own point only on a Mac
        assert_eq!(got[0].1.len() + 1, after_update_of("2.2.0", false, "2.1.1", "Mac")[0].1.len());
        // nothing on a fresh install, once seen, or when a newer one was seen (its notes were
        // shown by the update window before it failed)
        assert!(after_update_of("2.2.0", true, "", "Windows").is_empty());
        assert!(after_update_of("2.2.0", false, "2.2.0", "Windows").is_empty());
        assert!(after_update_of("2.2.0", false, "2.3.0", "Windows").is_empty());
        // settings from before 2.2.0 know no version: this one's own
        let own = after_update_of("2.2.0", false, "", "Windows");
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].0, "2.2.0");
    }
}
