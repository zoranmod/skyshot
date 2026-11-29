//! Looking for a newer Skyshot: what GitHub says the latest release is, and whether that is
//! newer than this program. Asking GitHub, downloading and putting the new program in place are
//! each system's own (src/mac/update.rs); the window that offers it is ui/update.rs.
//!
//! Nothing about the user is sent: the question is one plain request for a public page.
// (Windows does not look for updates yet)
#![cfg_attr(windows, allow(dead_code))]

/// Where GitHub says what the latest release is.
pub const LATEST: &str = "https://api.github.com/repos/zoranmod/skyshot/releases/latest";

/// A release found on GitHub.
#[derive(Clone)]
pub struct Release {
    /// "1.4.0"
    pub version: String,
    /// Where this system's file of it is downloaded from.
    pub url: String,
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
    let url = v.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset))?.get("browser_download_url")?.as_str()?.to_string();
    // Only from the project's own releases, whatever the answer says. (A test that points
    // Skyshot at its own made-up answer with SKYSHOT_UPDATE_URL may use a file on this disk.)
    let own = url.starts_with("https://github.com/zoranmod/skyshot/releases/download/");
    let test = std::env::var_os("SKYSHOT_UPDATE_URL").is_some() && url.starts_with("file://");
    (own || test).then_some(Release { version, url })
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
