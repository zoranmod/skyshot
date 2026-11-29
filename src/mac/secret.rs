//! Keeping the group's key on a Mac (see src/sync): in `group.key` beside the settings, a file
//! only this user may read (0600, like `history.json`).
//!
//! It was a Keychain item before (owner's choice, 29 Nov 2026, to leave that): an app signed
//! without an Apple team is told apart by the hash of its code, so every new build and every
//! update looked like a stranger to the Keychain and macOS asked for the login password again.
//! A key still in the Keychain is moved into the file the first time it is needed (macOS asks
//! once more then) and taken out of the Keychain.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

fn file() -> PathBuf {
    crate::config::dir().join("group.key")
}

pub fn store(key: &[u8]) -> bool {
    let p = file();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = p.with_extension("key.tmp");
    let _ = std::fs::remove_file(&tmp);
    let ok = (|| -> std::io::Result<()> {
        // (made readable by this user only before anything is written into it)
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(key)?;
        f.sync_all()
    })()
    .is_ok();
    if ok && std::fs::rename(&tmp, &p).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

pub fn load() -> Option<Vec<u8>> {
    let p = file();
    if let Ok(b) = std::fs::read(&p) {
        // (a file someone else could read is made private again)
        if let Ok(m) = std::fs::metadata(&p) {
            if m.permissions().mode() & 0o077 != 0 {
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
            }
        }
        return Some(b);
    }
    // A key from an earlier Skyshot, still in the Keychain: moved into the file. (Never for a
    // test instance with its own folder: the Keychain is the user's real one.)
    if !real() {
        return None;
    }
    let old = keychain::load()?;
    if store(&old) {
        keychain::forget();
        super::log("sharing: the group's key moved from the Keychain into group.key");
    }
    Some(old)
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
    if real() {
        keychain::forget();
    }
}

/// Whether this is the user's own Skyshot (its settings where they always are), not a test
/// instance with a folder of its own.
fn real() -> bool {
    std::env::var_os("SKYSHOT_CONFIG_DIR").is_none()
}

/// The Keychain item earlier versions kept the key in.
mod keychain {
    use super::*;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        static kSecClass: *const AnyObject;
        static kSecClassGenericPassword: *const AnyObject;
        static kSecAttrService: *const AnyObject;
        static kSecAttrAccount: *const AnyObject;
        static kSecReturnData: *const AnyObject;
        static kSecMatchLimit: *const AnyObject;
        static kSecMatchLimitOne: *const AnyObject;
        fn SecItemCopyMatching(query: *const c_void, result: *mut *const c_void) -> i32;
        fn SecItemDelete(query: *const c_void) -> i32;
    }

    /// The question that names Skyshot's one item: the class, the service and the account.
    unsafe fn query() -> Retained<AnyObject> {
        let q: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
        let set = |k: *const AnyObject, v: *const AnyObject| {
            let _: () = msg_send![&*q, setObject: v, forKey: k];
        };
        set(kSecClass, kSecClassGenericPassword);
        set(kSecAttrService, Retained::as_ptr(&NSString::from_str("Skyshot sharing")) as *const AnyObject);
        set(kSecAttrAccount, Retained::as_ptr(&NSString::from_str("group key")) as *const AnyObject);
        q
    }

    pub fn load() -> Option<Vec<u8>> {
        unsafe {
            let q = query();
            let yes: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithBool: true];
            let _: () = msg_send![&*q, setObject: &*yes, forKey: kSecReturnData];
            let _: () = msg_send![&*q, setObject: kSecMatchLimitOne, forKey: kSecMatchLimit];
            let mut out: *const c_void = std::ptr::null();
            if SecItemCopyMatching(Retained::as_ptr(&q) as *const c_void, &mut out) != 0 || out.is_null() {
                return None;
            }
            let len = crate::mac::ffi::CFDataGetLength(out) as usize;
            let bytes = std::slice::from_raw_parts(crate::mac::ffi::CFDataGetBytePtr(out), len).to_vec();
            crate::mac::ffi::CFRelease(out);
            Some(bytes)
        }
    }

    pub fn forget() {
        unsafe {
            let q = query();
            SecItemDelete(Retained::as_ptr(&q) as *const c_void);
        }
    }
}
