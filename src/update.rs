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
    let test = std::env::var_os("SKYSHOT_UPDATE_URL").is_some() && url.starts_with("file://");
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
