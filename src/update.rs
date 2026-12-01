//! Looking for a newer Skyshot: what GitHub says the latest release is, and whether that is
//! newer than this program. Asking GitHub, downloading and putting the new program in place are
//! each system's own (src/win/update.rs, src/mac/update.rs); the window that offers it is ui/update.rs.
//!
//! Nothing about the user is sent: the question is one plain request for a public page.

/// Where GitHub says what the latest release is.
pub const LATEST: &str = "https://api.github.com/repos/zoranmod/skyshot/releases/latest";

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
    (own || test).then_some(Release { version, url, digest })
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
