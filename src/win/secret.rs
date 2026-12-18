//! Keeping the group's key on Windows (see src/sync): in a file beside the settings, sealed
//! with DPAPI, so that only this Windows user on this PC can read it.

use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

fn file() -> PathBuf {
    crate::config::dir().join("group.key")
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}

/// Takes the bytes out of a blob that Windows made, and gives its memory back.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
    LocalFree(out.pbData as HLOCAL);
    v
}

pub fn store(key: &[u8]) -> bool {
    unsafe {
        let input = blob(key);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        if CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out) == 0 {
            return false;
        }
        let sealed = take(out);
        let _ = std::fs::create_dir_all(crate::config::dir());
        // (whole or not at all: a key cut short by a crash or a full disk could not be
        // unsealed, and the group was gone)
        crate::config::write_safely(&file(), &sealed)
    }
}

pub fn load() -> Option<Vec<u8>> {
    let sealed = std::fs::read(file()).ok()?;
    unsafe {
        let input = blob(&sealed);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        if CryptUnprotectData(&input, null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out) == 0 {
            return None;
        }
        Some(take(out))
    }
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key is sealed into its file and read back as it was, written beside and put in
    /// place: nothing of the write is left in the folder. (In the tests' own settings folder.)
    #[test]
    fn the_key_is_stored_whole_and_read_back() {
        let key: [u8; 32] = crate::sync::proto::random();
        assert!(store(&key));
        assert_eq!(load().as_deref(), Some(&key[..]));
        // (stored again over the first: still one file, and the new key)
        let other: [u8; 32] = crate::sync::proto::random();
        assert!(store(&other));
        assert_eq!(load().as_deref(), Some(&other[..]));
        let left: Vec<String> = std::fs::read_dir(crate::config::dir()).unwrap().flatten().map(|f| f.file_name().to_string_lossy().to_string()).filter(|n| n.contains("group.key") && n != "group.key").collect();
        assert!(left.is_empty(), "{left:?}");
        forget();
        assert_eq!(load(), None);
    }
}
