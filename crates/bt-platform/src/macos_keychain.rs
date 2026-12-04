//! The secret store's macOS arm: one generic-password item per key in the account's keychain.
//!
//! Filed under the service [`KEYCHAIN_SERVICE`] with the key's written form as the account, and
//! made with an access list whose one trusted application is the calling program
//! (`SecAccessCreate` with no list), which the Keychain matches by its code signature's
//! designated requirement: a moved copy of the same signed program is the same program, another
//! program gets the system's prompt. The item is a file keychain's (no
//! `kSecUseDataProtectionKeychain`, no `kSecAttrSynchronizable`): it does not leave the machine
//! with iCloud. Security.framework and CoreFoundation are reached by `extern` blocks: no crate in
//! the lock file binds them.

use super::{KEYCHAIN_SERVICE, SecretError, SecretKey, SecretStep, SecretValue, SecretsCleared};
use crate::admission::WorkerCtx;
use std::{
    ffi::{c_char, c_void},
    path::Path,
    ptr::null,
};

type CfRef = *const c_void;
type OsStatus = i32;

const ERR_SUCCESS: OsStatus = 0;
const ERR_ITEM_NOT_FOUND: OsStatus = -25300;

/// `kCFStringEncodingUTF8`.
const CF_UTF8: u32 = 0x0800_0100;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: CfRef;
    static kSecClassGenericPassword: CfRef;
    static kSecAttrService: CfRef;
    static kSecAttrAccount: CfRef;
    static kSecAttrLabel: CfRef;
    static kSecAttrAccess: CfRef;
    static kSecValueData: CfRef;
    static kSecReturnData: CfRef;
    static kSecReturnAttributes: CfRef;
    static kSecMatchLimit: CfRef;
    static kSecMatchLimitOne: CfRef;
    static kSecMatchLimitAll: CfRef;
    static kSecUseKeychain: CfRef;
    static kSecMatchSearchList: CfRef;

    fn SecItemAdd(attributes: CfRef, result: *mut CfRef) -> OsStatus;
    fn SecItemCopyMatching(query: CfRef, result: *mut CfRef) -> OsStatus;
    fn SecItemUpdate(query: CfRef, changes: CfRef) -> OsStatus;
    fn SecItemDelete(query: CfRef) -> OsStatus;
    fn SecAccessCreate(descriptor: CfRef, trusted: CfRef, access: *mut CfRef) -> OsStatus;
    fn SecCopyErrorMessageString(status: OsStatus, reserved: *mut c_void) -> CfRef;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecKeychainCreate(
        path: *const c_char,
        password_length: u32,
        password: *const c_void,
        prompt_user: u8,
        initial_access: CfRef,
        keychain: *mut CfRef,
    ) -> OsStatus;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecKeychainDelete(keychain: CfRef) -> OsStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: CfRef;
    static kCFAllocatorNull: CfRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFTypeArrayCallBacks: c_void;

    fn CFRelease(object: CfRef);
    fn CFGetTypeID(object: CfRef) -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFDictionaryCreate(
        allocator: CfRef,
        keys: *const CfRef,
        values: *const CfRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CfRef;
    fn CFDictionaryGetValue(dictionary: CfRef, key: CfRef) -> CfRef;
    fn CFArrayCreate(
        allocator: CfRef,
        values: *const CfRef,
        count: isize,
        callbacks: *const c_void,
    ) -> CfRef;
    fn CFArrayGetCount(array: CfRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
    fn CFDataCreateWithBytesNoCopy(
        allocator: CfRef,
        bytes: *const u8,
        length: isize,
        deallocator: CfRef,
    ) -> CfRef;
    fn CFDataGetLength(data: CfRef) -> isize;
    fn CFDataGetBytePtr(data: CfRef) -> *const u8;
    fn CFStringCreateWithBytes(
        allocator: CfRef,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> CfRef;
    fn CFStringGetLength(string: CfRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(string: CfRef, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
}

/// A Core Foundation object this arm created or was handed a reference to; released on drop.
struct KeychainObject(CfRef);

// SAFETY: Core Foundation and Security objects are reference-counted and may be retained,
// released and handed to Security's calls from any thread.
unsafe impl Send for KeychainObject {}
// SAFETY: as above; this arm never mutates one after making it.
unsafe impl Sync for KeychainObject {}

impl Drop for KeychainObject {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: one reference, released once.
            unsafe { CFRelease(self.0) }
        }
    }
}

fn keychain_string(text: &str) -> KeychainObject {
    // SAFETY: the bytes are UTF-8 and copied.
    KeychainObject(unsafe {
        CFStringCreateWithBytes(null(), text.as_ptr(), text.len() as isize, CF_UTF8, 0)
    })
}

/// The text of a CFString this arm does not own, or `None` for anything else.
fn text_of(string: CfRef) -> Option<String> {
    // SAFETY: a type check on a live object, then a copy into a buffer as large as the encoding
    // asks for.
    unsafe {
        if string.is_null() || CFGetTypeID(string) != CFStringGetTypeID() {
            return None;
        }
        let size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(string), CF_UTF8) + 1;
        let mut buffer = vec![0u8; usize::try_from(size).ok()?];
        if CFStringGetCString(string, buffer.as_mut_ptr().cast(), size, CF_UTF8) == 0 {
            return None;
        }
        let end = buffer.iter().position(|byte| *byte == 0)?;
        buffer.truncate(end);
        String::from_utf8(buffer).ok()
    }
}

/// A dictionary of `pairs`, each key and value retained by it.
fn dictionary(pairs: &[(CfRef, CfRef)]) -> KeychainObject {
    let keys: Vec<CfRef> = pairs.iter().map(|(key, _)| *key).collect();
    let values: Vec<CfRef> = pairs.iter().map(|(_, value)| *value).collect();
    // SAFETY: two arrays of `pairs.len()` live objects; the type callbacks retain them.
    KeychainObject(unsafe {
        CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            keys.len() as isize,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        )
    })
}

/// The system's words for `status`, with the status.
fn status_words(status: OsStatus) -> String {
    // SAFETY: a CFString the call made, owned by the holder.
    let message =
        KeychainObject(unsafe { SecCopyErrorMessageString(status, std::ptr::null_mut()) });
    match text_of(message.0) {
        Some(words) => format!("{words} (OSStatus {status})"),
        None => format!("OSStatus {status}"),
    }
}

/// The keychain the arm files into: the account's own (its default search list), or, in this
/// crate's tests, a throwaway keychain file that the store deletes when it is dropped.
pub(super) struct Place {
    throwaway: Option<KeychainObject>,
}

impl Place {
    pub(super) fn for_data_folder(_data: &Path) -> Self {
        Self { throwaway: None }
    }

    /// A store in a new keychain file at `path`, unlocked by a password of the test's own, so
    /// that a test never reads or writes the person's keychain.
    #[cfg(any(test, feature = "trust-harness"))]
    pub(super) fn throwaway_keychain(path: &Path) -> Self {
        let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
            .expect("a test keychain's path has no NUL");
        let password = b"folio-secret-store-test";
        let mut keychain: CfRef = null();
        // SAFETY: a NUL-terminated path, a password of the length given, no prompt, the default
        // access; the keychain reference is owned by the holder.
        let status = unsafe {
            SecKeychainCreate(
                path.as_ptr(),
                password.len() as u32,
                password.as_ptr().cast(),
                0,
                null(),
                &mut keychain,
            )
        };
        assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
        Self {
            throwaway: Some(KeychainObject(keychain)),
        }
    }

    /// The query's common pairs: the class, the service, the key's account when one is named,
    /// and the throwaway keychain as the one place searched.
    fn query(
        &self,
        service: &KeychainObject,
        account: Option<&KeychainObject>,
        list: Option<&KeychainObject>,
    ) -> Vec<(CfRef, CfRef)> {
        // SAFETY: Security's constant keys, read once each.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
            ]
        };
        if let Some(account) = account {
            // SAFETY: as above.
            pairs.push((unsafe { kSecAttrAccount }, account.0));
        }
        if let Some(list) = list {
            // SAFETY: as above.
            pairs.push((unsafe { kSecMatchSearchList }, list.0));
        }
        pairs
    }

    /// The throwaway keychain as a one-element search list, when there is one.
    fn search_list(&self) -> Option<KeychainObject> {
        self.throwaway.as_ref().map(|keychain| {
            // SAFETY: an array of one live keychain, retained by the array.
            KeychainObject(unsafe {
                CFArrayCreate(
                    null(),
                    &keychain.0,
                    1,
                    (&raw const kCFTypeArrayCallBacks).cast(),
                )
            })
        })
    }

    pub(super) fn store(
        &self,
        _worker: &WorkerCtx,
        key: &SecretKey,
        value: &SecretValue,
    ) -> Result<(), SecretError> {
        let refused =
            |status| SecretError::refused(Some(key), SecretStep::Store, status_words(status));
        let service = keychain_string(KEYCHAIN_SERVICE);
        let account = keychain_string(&key.to_string());
        let list = self.search_list();
        let bytes = value.bytes();
        // SAFETY: the value's bytes, borrowed for the life of this object (released below, before
        // `value` can be dropped), with the null deallocator: Core Foundation neither copies nor
        // frees them.
        let data = KeychainObject(unsafe {
            CFDataCreateWithBytesNoCopy(
                null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                kCFAllocatorNull,
            )
        });
        let query = dictionary(&self.query(&service, Some(&account), list.as_ref()));
        // SAFETY: as above.
        let changes = dictionary(&[(unsafe { kSecValueData }, data.0)]);
        // SAFETY: two live dictionaries.
        let status = unsafe { SecItemUpdate(query.0, changes.0) };
        if status == ERR_SUCCESS {
            return Ok(());
        }
        if status != ERR_ITEM_NOT_FOUND {
            return Err(refused(status));
        }
        let label = keychain_string(&format!("Folio: {key}"));
        let mut access: CfRef = null();
        // SAFETY: a live descriptor and no trusted list — the calling program alone.
        let status = unsafe { SecAccessCreate(label.0, null(), &mut access) };
        if status != ERR_SUCCESS {
            return Err(refused(status));
        }
        let access = KeychainObject(access);
        // SAFETY: Security's constant keys, read once each.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
                (kSecAttrLabel, label.0),
                (kSecAttrAccess, access.0),
                (kSecValueData, data.0),
            ]
        };
        if let Some(keychain) = &self.throwaway {
            // SAFETY: as above.
            pairs.push((unsafe { kSecUseKeychain }, keychain.0));
        }
        let attributes = dictionary(&pairs);
        // SAFETY: a live dictionary; no result asked for.
        let status = unsafe { SecItemAdd(attributes.0, std::ptr::null_mut()) };
        if status == ERR_SUCCESS {
            Ok(())
        } else {
            Err(refused(status))
        }
    }

    pub(super) fn fetch(
        &self,
        _worker: &WorkerCtx,
        key: &SecretKey,
    ) -> Result<Option<SecretValue>, SecretError> {
        let service = keychain_string(KEYCHAIN_SERVICE);
        let account = keychain_string(&key.to_string());
        let list = self.search_list();
        let mut pairs = self.query(&service, Some(&account), list.as_ref());
        // SAFETY: Security's and Core Foundation's constants, read once each.
        unsafe {
            pairs.push((kSecReturnData, kCFBooleanTrue));
            pairs.push((kSecMatchLimit, kSecMatchLimitOne));
        }
        let query = dictionary(&pairs);
        let mut answer: CfRef = null();
        // SAFETY: a live dictionary; the answer is a copy this arm owns.
        let status = unsafe { SecItemCopyMatching(query.0, &mut answer) };
        let answer = KeychainObject(answer);
        match status {
            ERR_SUCCESS => {}
            ERR_ITEM_NOT_FOUND => return Ok(None),
            status => {
                return Err(SecretError::refused(
                    Some(key),
                    SecretStep::Fetch,
                    status_words(status),
                ));
            }
        }
        // SAFETY: a type check, then the data's own bytes, copied out while the answer lives.
        unsafe {
            if answer.0.is_null() || CFGetTypeID(answer.0) != CFDataGetTypeID() {
                return Err(SecretError::refused(
                    Some(key),
                    SecretStep::Fetch,
                    "the keychain answered with something other than data",
                ));
            }
            let length = usize::try_from(CFDataGetLength(answer.0)).unwrap_or(0);
            let start = CFDataGetBytePtr(answer.0);
            let bytes = if start.is_null() || length == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(start, length).to_vec()
            };
            Ok(Some(SecretValue::new(bytes)))
        }
    }

    pub(super) fn delete(&self, _worker: &WorkerCtx, key: &SecretKey) -> Result<bool, SecretError> {
        self.delete_account(&key.to_string()).map_err(|status| {
            SecretError::refused(Some(key), SecretStep::Delete, status_words(status))
        })
    }

    /// Delete the item filed under `account`: `true` when there was one.
    fn delete_account(&self, account: &str) -> Result<bool, OsStatus> {
        let service = keychain_string(KEYCHAIN_SERVICE);
        let account = keychain_string(account);
        let list = self.search_list();
        let query = dictionary(&self.query(&service, Some(&account), list.as_ref()));
        // SAFETY: a live dictionary.
        match unsafe { SecItemDelete(query.0) } {
            ERR_SUCCESS => Ok(true),
            ERR_ITEM_NOT_FOUND => Ok(false),
            status => Err(status),
        }
    }

    /// The account of every item filed under the service.
    fn accounts(&self, step: SecretStep) -> Result<Vec<String>, SecretError> {
        let service = keychain_string(KEYCHAIN_SERVICE);
        let list = self.search_list();
        let mut pairs = self.query(&service, None, list.as_ref());
        // SAFETY: Security's and Core Foundation's constants, read once each.
        unsafe {
            pairs.push((kSecReturnAttributes, kCFBooleanTrue));
            pairs.push((kSecMatchLimit, kSecMatchLimitAll));
        }
        let query = dictionary(&pairs);
        let mut answer: CfRef = null();
        // SAFETY: a live dictionary; the answer is a copy this arm owns.
        let status = unsafe { SecItemCopyMatching(query.0, &mut answer) };
        let answer = KeychainObject(answer);
        match status {
            ERR_SUCCESS => {}
            ERR_ITEM_NOT_FOUND => return Ok(Vec::new()),
            status => return Err(SecretError::refused(None, step, status_words(status))),
        }
        let mut accounts = Vec::new();
        // SAFETY: type checks before each read; every object read is the answer's, which lives
        // to the end of this function.
        unsafe {
            if answer.0.is_null() || CFGetTypeID(answer.0) != CFArrayGetTypeID() {
                return Err(SecretError::refused(
                    None,
                    step,
                    "the keychain answered with something other than a list",
                ));
            }
            for index in 0..CFArrayGetCount(answer.0) {
                let item = CFArrayGetValueAtIndex(answer.0, index);
                if item.is_null() || CFGetTypeID(item) != CFDictionaryGetTypeID() {
                    continue;
                }
                if let Some(account) = text_of(CFDictionaryGetValue(item, kSecAttrAccount)) {
                    accounts.push(account);
                }
            }
        }
        Ok(accounts)
    }

    pub(super) fn stored_keys(&self, _worker: &WorkerCtx) -> Result<Vec<SecretKey>, SecretError> {
        Ok(self
            .accounts(SecretStep::List)?
            .iter()
            .filter_map(|account| SecretKey::parse_written(account).ok())
            .collect())
    }

    /// Every item under the service, whatever its account: the service is Folio's alone.
    pub(super) fn clear(&self, _worker: &WorkerCtx) -> Result<SecretsCleared, SecretError> {
        let mut cleared = SecretsCleared::default();
        let mut accounts = self.accounts(SecretStep::Clear)?;
        accounts.sort();
        accounts.dedup();
        for account in accounts {
            let key = SecretKey::parse_written(&account).ok();
            let removed = self.delete_account(&account).map(drop).map_err(|status| {
                SecretError::refused(key.as_ref(), SecretStep::Clear, status_words(status))
            });
            cleared.items.push((account, removed));
        }
        Ok(cleared)
    }
}

#[cfg(any(test, feature = "trust-harness"))]
impl Drop for Place {
    fn drop(&mut self) {
        if let Some(keychain) = &self.throwaway {
            // SAFETY: the keychain this store made; deleting it removes its file and its items.
            let _ = unsafe { SecKeychainDelete(keychain.0) };
        }
    }
}
