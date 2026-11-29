//! Keeping the group's key on a Mac (see src/sync): a generic password in the login Keychain,
//! which only this user can read, and which macOS hands to Skyshot without asking because the
//! app that made it, signed by the same signer, is the one asking.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::ffi::c_void;

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: *const AnyObject;
    static kSecClassGenericPassword: *const AnyObject;
    static kSecAttrService: *const AnyObject;
    static kSecAttrAccount: *const AnyObject;
    static kSecValueData: *const AnyObject;
    static kSecReturnData: *const AnyObject;
    static kSecMatchLimit: *const AnyObject;
    static kSecMatchLimitOne: *const AnyObject;
    fn SecItemAdd(query: *const c_void, result: *mut *const c_void) -> i32;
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

pub fn store(key: &[u8]) -> bool {
    unsafe {
        forget();
        let q = query();
        let data: Retained<AnyObject> = msg_send![class!(NSData), dataWithBytes: key.as_ptr() as *const c_void, length: key.len()];
        let _: () = msg_send![&*q, setObject: &*data, forKey: kSecValueData];
        SecItemAdd(Retained::as_ptr(&q) as *const c_void, std::ptr::null_mut()) == 0
    }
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
        let len = super::ffi::CFDataGetLength(out) as usize;
        let bytes = std::slice::from_raw_parts(super::ffi::CFDataGetBytePtr(out), len).to_vec();
        super::ffi::CFRelease(out);
        Some(bytes)
    }
}

pub fn forget() {
    unsafe {
        let q = query();
        SecItemDelete(Retained::as_ptr(&q) as *const c_void);
    }
}
