//! Keeping the group's key on a Mac (see src/sync).
//!
//! TODO (Mac): a generic password in the login Keychain (docs/SYNC.md, "Identity and the
//! group"). Until then the key is a file beside the settings that only this user may read,
//! so that the shared code can be built and tried.

use std::path::PathBuf;

fn file() -> PathBuf {
    crate::config::dir().join("group.key")
}

pub fn store(key: &[u8]) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::create_dir_all(crate::config::dir());
    std::fs::write(file(), key).is_ok() && std::fs::set_permissions(file(), std::fs::Permissions::from_mode(0o600)).is_ok()
}

pub fn load() -> Option<Vec<u8>> {
    std::fs::read(file()).ok()
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
}
