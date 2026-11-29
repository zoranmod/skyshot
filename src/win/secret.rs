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
        std::fs::write(file(), sealed).is_ok()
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
