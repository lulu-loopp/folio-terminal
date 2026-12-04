//! The secret store's macOS arm: one generic-password item per key in the login keychain of the
//! account's home, named on every call.
//!
//! Filed under the service [`KEYCHAIN_SERVICE`] with the key's written form as the account, and
//! made with an access list whose one trusted application is the calling program
//! (`SecAccessCreate` with no list), which the Keychain matches by its code signature's
//! designated requirement (the store's documentation says what that means for a moved, a rebuilt
//! and a released copy). Every add names the keychain (`kSecUseKeychain`) and every query searches
//! it alone (`kSecMatchSearchList`): the account's default keychain and search list play no part.
//! The item is a file keychain's (no `kSecUseDataProtectionKeychain`, no
//! `kSecAttrSynchronizable`): it does not leave the machine with iCloud. Security.framework and
//! CoreFoundation are reached by `extern` blocks: no crate in the lock file binds them.

use super::{KEYCHAIN_SERVICE, SecretError, SecretKey, SecretStep, SecretValue, SecretsCleared};
use crate::admission::WorkerCtx;
use std::{
    ffi::{CString, c_char, c_void},
    path::{Path, PathBuf},
    ptr::null,
};

type CfRef = *const c_void;
type OsStatus = i32;

const ERR_SUCCESS: OsStatus = 0;
const ERR_ITEM_NOT_FOUND: OsStatus = -25300;
/// `errSecNoSuchKeychain`: the keychain file named is not there.
const ERR_NO_SUCH_KEYCHAIN: OsStatus = -25294;
/// `errSecParam`: a path the system cannot be handed (one with a NUL in it).
const ERR_PARAM: OsStatus = -50;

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
    fn SecKeychainOpen(path: *const c_char, keychain: *mut CfRef) -> OsStatus;
    fn SecKeychainGetStatus(keychain: CfRef, status: *mut u32) -> OsStatus;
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
    #[cfg(test)]
    fn SecKeychainUnlock(
        keychain: CfRef,
        password_length: u32,
        password: *const c_void,
        use_password: u8,
    ) -> OsStatus;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecKeychainGetPath(keychain: CfRef, length: *mut u32, path: *mut c_char) -> OsStatus;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecKeychainCopySearchList(list: *mut CfRef) -> OsStatus;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecKeychainSetSearchList(list: CfRef) -> OsStatus;
    #[cfg(test)]
    fn SecKeychainCopyDefault(keychain: *mut CfRef) -> OsStatus;
    #[cfg(test)]
    fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> OsStatus;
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

/// `<home>/Library/Keychains/login.keychain-db`: the login keychain of the account whose home is
/// `home` (the file's name since macOS 10.12; Folio runs on 14 and later).
pub(super) fn login_keychain(home: &Path) -> PathBuf {
    home.join("Library/Keychains/login.keychain-db")
}

/// A reference to the keychain file at `path`. Opening reads nothing: a file that is not there
/// is found missing by the first call that names it (`errSecNoSuchKeychain`).
fn open(path: &Path) -> Result<KeychainObject, OsStatus> {
    let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|_| ERR_PARAM)?;
    let mut keychain: CfRef = null();
    // SAFETY: a NUL-terminated path; the reference is owned by the holder.
    let status = unsafe { SecKeychainOpen(path.as_ptr(), &mut keychain) };
    if status == ERR_SUCCESS {
        Ok(KeychainObject(keychain))
    } else {
        Err(status)
    }
}

/// `keychain` as a search list of one: the only place a query looks.
fn search_list(keychain: &KeychainObject) -> KeychainObject {
    // SAFETY: an array of one live keychain, retained by the array.
    KeychainObject(unsafe {
        CFArrayCreate(
            null(),
            &keychain.0,
            1,
            (&raw const kCFTypeArrayCallBacks).cast(),
        )
    })
}

/// Whether `status` says the keychain file named is not there — a keychain that holds nothing.
fn no_keychain(status: OsStatus) -> bool {
    status == ERR_NO_SUCH_KEYCHAIN
}

/// **Whether the keychain file `keychain` names is there**, asked of the keychain itself
/// (`SecKeychainGetStatus`) before any item call names it. An item call that names a keychain
/// whose file is missing is not answered the same way on every Mac: on one it is refused with
/// `errSecNoSuchKeychain`, on another (a hosted CI runner, 2026-12-04) an add answered success
/// and the item went to a keychain the call did not name. So a missing keychain is never handed
/// to `SecItemAdd`, `SecItemUpdate`, `SecItemCopyMatching` or `SecItemDelete`: it holds nothing,
/// and a store into it is refused by name.
fn keychain_is_there(keychain: &KeychainObject) -> Result<bool, OsStatus> {
    let mut status_bits = 0u32;
    // SAFETY: a live keychain reference and a place for its status bits.
    match unsafe { SecKeychainGetStatus(keychain.0, &mut status_bits) } {
        ERR_SUCCESS => Ok(true),
        status if no_keychain(status) => Ok(false),
        status => Err(status),
    }
}

/// The keychain the arm files into, named on every call: the login keychain of the account's
/// home ([`login_keychain`]), or, in this crate's tests, a keychain file of the test's own.
pub(super) struct Place {
    /// The keychain, or the status opening its path was refused with.
    keychain: Result<KeychainObject, OsStatus>,
    /// A test's keychain file this store made: deleted by [`Place::discard`], or, after a test
    /// that failed first, when the store is dropped.
    #[cfg(any(test, feature = "trust-harness"))]
    made: Option<PathBuf>,
}

impl Place {
    pub(super) fn for_account(_data: &Path, home: &Path) -> Self {
        Self {
            keychain: open(&login_keychain(home)),
            #[cfg(any(test, feature = "trust-harness"))]
            made: None,
        }
    }

    /// The keychain every call names when its file is there, `None` when it is not (a keychain
    /// that holds nothing, [`keychain_is_there`]), or the refusal of `step`.
    fn bound(
        &self,
        key: Option<&SecretKey>,
        step: SecretStep,
    ) -> Result<Option<&KeychainObject>, SecretError> {
        let keychain = self
            .keychain
            .as_ref()
            .map_err(|status| SecretError::refused(key, step, status_words(*status)))?;
        let there = keychain_is_there(keychain)
            .map_err(|status| SecretError::refused(key, step, status_words(status)))?;
        Ok(there.then_some(keychain))
    }

    /// The query's common pairs: the class, the service, the key's account when one is named,
    /// and the store's keychain as the one place searched.
    fn query(
        service: &KeychainObject,
        account: Option<&KeychainObject>,
        list: &KeychainObject,
    ) -> Vec<(CfRef, CfRef)> {
        // SAFETY: Security's constant keys, read once each.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecMatchSearchList, list.0),
            ]
        };
        if let Some(account) = account {
            // SAFETY: as above.
            pairs.push((unsafe { kSecAttrAccount }, account.0));
        }
        pairs
    }

    pub(super) fn store(
        &self,
        _worker: &WorkerCtx,
        key: &SecretKey,
        value: &SecretValue,
    ) -> Result<(), SecretError> {
        let refused =
            |status| SecretError::refused(Some(key), SecretStep::Store, status_words(status));
        // A keychain that is not there is never made here: the store is refused by the
        // system's own words for a missing keychain.
        let Some(keychain) = self.bound(Some(key), SecretStep::Store)? else {
            return Err(SecretError::refused(
                Some(key),
                SecretStep::Store,
                status_words(ERR_NO_SUCH_KEYCHAIN),
            ));
        };
        let service = keychain_string(KEYCHAIN_SERVICE);
        let account = keychain_string(&key.to_string());
        let list = search_list(keychain);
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
        let query = dictionary(&Self::query(&service, Some(&account), &list));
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
        let attributes = dictionary(&unsafe {
            [
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
                (kSecAttrLabel, label.0),
                (kSecAttrAccess, access.0),
                (kSecValueData, data.0),
                (kSecUseKeychain, keychain.0),
            ]
        });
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
        let refused =
            |status| SecretError::refused(Some(key), SecretStep::Fetch, status_words(status));
        let Some(keychain) = self.bound(Some(key), SecretStep::Fetch)? else {
            return Ok(None);
        };
        let service = keychain_string(KEYCHAIN_SERVICE);
        let account = keychain_string(&key.to_string());
        let list = search_list(keychain);
        let mut pairs = Self::query(&service, Some(&account), &list);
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
            status if no_keychain(status) => return Ok(None),
            status => return Err(refused(status)),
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
        let Some(keychain) = self.bound(Some(key), SecretStep::Delete)? else {
            return Ok(false);
        };
        Self::delete_account(keychain, &key.to_string()).map_err(|status| {
            SecretError::refused(Some(key), SecretStep::Delete, status_words(status))
        })
    }

    /// Delete the item filed under `account`: `true` when there was one.
    fn delete_account(keychain: &KeychainObject, account: &str) -> Result<bool, OsStatus> {
        let service = keychain_string(KEYCHAIN_SERVICE);
        let account = keychain_string(account);
        let list = search_list(keychain);
        let query = dictionary(&Self::query(&service, Some(&account), &list));
        // SAFETY: a live dictionary.
        match unsafe { SecItemDelete(query.0) } {
            ERR_SUCCESS => Ok(true),
            ERR_ITEM_NOT_FOUND => Ok(false),
            status if no_keychain(status) => Ok(false),
            status => Err(status),
        }
    }

    /// The account of every item filed under the service.
    fn accounts(keychain: &KeychainObject, step: SecretStep) -> Result<Vec<String>, SecretError> {
        let service = keychain_string(KEYCHAIN_SERVICE);
        let list = search_list(keychain);
        let mut pairs = Self::query(&service, None, &list);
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
            status if no_keychain(status) => return Ok(Vec::new()),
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
        let Some(keychain) = self.bound(None, SecretStep::List)? else {
            return Ok(Vec::new());
        };
        Ok(Self::accounts(keychain, SecretStep::List)?
            .iter()
            .filter_map(|account| SecretKey::parse_written(account).ok())
            .collect())
    }

    /// Every item under the service, whatever its account: the service is Folio's alone.
    pub(super) fn clear(&self, _worker: &WorkerCtx) -> Result<SecretsCleared, SecretError> {
        let Some(keychain) = self.bound(None, SecretStep::Clear)? else {
            return Ok(SecretsCleared::default());
        };
        let mut cleared = SecretsCleared::default();
        let mut accounts = Self::accounts(keychain, SecretStep::Clear)?;
        accounts.sort();
        accounts.dedup();
        for account in accounts {
            let key = SecretKey::parse_written(&account).ok();
            let removed = Self::delete_account(keychain, &account)
                .map(drop)
                .map_err(|status| {
                    SecretError::refused(key.as_ref(), SecretStep::Clear, status_words(status))
                });
            cleared.items.push((account, removed));
        }
        Ok(cleared)
    }
}

#[cfg(test)]
pub(super) use fixture::{default_path, forbid_prompts, search_list_paths};

#[cfg(any(test, feature = "trust-harness"))]
impl Place {
    /// A store in a new keychain file at `path` ([`fixture::make`]), so that a test never reads
    /// or writes the person's keychain.
    pub(super) fn throwaway_keychain(path: &Path) -> Self {
        let keychain = fixture::make(path);
        let made = fixture::path_of(keychain.0);
        Self {
            keychain: Ok(keychain),
            made,
        }
    }

    /// A store in the keychain file at `path`, which another process of the test made.
    #[cfg(test)]
    pub(super) fn made_elsewhere(path: &Path) -> Self {
        Self {
            keychain: Ok(fixture::open_made(path)),
            made: None,
        }
    }

    /// The file of the keychain this store names.
    #[cfg(test)]
    pub(super) fn keychain_path(&self) -> Option<PathBuf> {
        self.keychain
            .as_ref()
            .ok()
            .and_then(|keychain| fixture::path_of(keychain.0))
    }

    /// Delete the keychain this store made, and check that the deletion said yes and that its
    /// file is gone and out of the search list.
    pub(super) fn discard(mut self) -> Result<(), String> {
        let Some(path) = self.made.take() else {
            return Ok(());
        };
        let keychain = self
            .keychain
            .as_ref()
            .map_err(|status| status_words(*status))?;
        let status = fixture::delete(keychain);
        if status != ERR_SUCCESS {
            return Err(format!(
                "deleting {}: {}",
                path.display(),
                status_words(status)
            ));
        }
        if path.exists() {
            return Err(format!("{} is still there", path.display()));
        }
        if fixture::search_list_paths().contains(&path) {
            return Err(format!("{} is still in the search list", path.display()));
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "trust-harness"))]
impl Drop for Place {
    fn drop(&mut self) {
        if self.made.is_some()
            && let Ok(keychain) = &self.keychain
        {
            // A test that failed before its discard: its keychain still goes.
            let _ = fixture::delete(keychain);
        }
    }
}

/// **The tests' keychains**: made, read, unlocked and deleted without the person's — this crate's
/// tests', and through the `trust-harness` feature a dependent's (`bt-app`'s mail connector,
/// T-05-MAIL-CLIENTS), which makes and deletes them and nothing else.
#[cfg(any(test, feature = "trust-harness"))]
mod fixture {
    use super::*;

    /// One test at a time edits the account's search list: a keychain the system adds when it
    /// is made is taken out again before another is made.
    static SEARCH_LIST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    const PASSWORD: &[u8] = b"folio-secret-store-test";

    /// The file of `keychain`.
    pub(in super::super) fn path_of(keychain: CfRef) -> Option<PathBuf> {
        let mut buffer = vec![0u8; 4096];
        let mut length = buffer.len() as u32;
        // SAFETY: a live keychain and a buffer of `length` bytes.
        let status =
            unsafe { SecKeychainGetPath(keychain, &mut length, buffer.as_mut_ptr().cast()) };
        if status != ERR_SUCCESS {
            return None;
        }
        buffer.truncate(length as usize);
        if let Some(end) = buffer.iter().position(|byte| *byte == 0) {
            buffer.truncate(end);
        }
        Some(PathBuf::from(String::from_utf8(buffer).ok()?))
    }

    /// The files of the account's keychain search list.
    pub(in super::super) fn search_list_paths() -> Vec<PathBuf> {
        let mut list: CfRef = null();
        // SAFETY: the list is a copy the holder owns.
        let status = unsafe { SecKeychainCopySearchList(&mut list) };
        let list = KeychainObject(list);
        assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
        // SAFETY: an array of keychains, read while it lives.
        unsafe {
            (0..CFArrayGetCount(list.0))
                .filter_map(|index| path_of(CFArrayGetValueAtIndex(list.0, index)))
                .collect()
        }
    }

    /// The file of the account's default keychain.
    #[cfg(test)]
    pub(in super::super) fn default_path() -> Option<PathBuf> {
        let mut keychain: CfRef = null();
        // SAFETY: the keychain is a reference the holder owns.
        let status = unsafe { SecKeychainCopyDefault(&mut keychain) };
        let keychain = KeychainObject(keychain);
        (status == ERR_SUCCESS)
            .then(|| path_of(keychain.0))
            .flatten()
    }

    /// Take the keychain at `path` out of the account's search list, every other entry kept in
    /// its order.
    fn leave_the_search_list(path: &Path) {
        let mut list: CfRef = null();
        // SAFETY: the list is a copy the holder owns.
        let status = unsafe { SecKeychainCopySearchList(&mut list) };
        let list = KeychainObject(list);
        assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
        // SAFETY: the list's keychains, read while it lives; the new array retains those kept.
        unsafe {
            let kept: Vec<CfRef> = (0..CFArrayGetCount(list.0))
                .map(|index| CFArrayGetValueAtIndex(list.0, index))
                .filter(|keychain| path_of(*keychain).as_deref() != Some(path))
                .collect();
            if kept.len() as isize == CFArrayGetCount(list.0) {
                return;
            }
            let kept = KeychainObject(CFArrayCreate(
                null(),
                kept.as_ptr(),
                kept.len() as isize,
                (&raw const kCFTypeArrayCallBacks).cast(),
            ));
            let status = SecKeychainSetSearchList(kept.0);
            assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
        }
    }

    /// A new keychain file at `path`, unlocked by the tests' password and out of the account's
    /// search list (the system puts a new keychain in it).
    pub(in super::super) fn make(path: &Path) -> KeychainObject {
        let _turn = SEARCH_LIST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let c_path = CString::new(path.as_os_str().as_encoded_bytes())
            .expect("a test keychain's path has no NUL");
        let mut keychain: CfRef = null();
        // SAFETY: a NUL-terminated path, a password of the length given, no prompt, the default
        // access; the keychain reference is owned by the holder.
        let status = unsafe {
            SecKeychainCreate(
                c_path.as_ptr(),
                PASSWORD.len() as u32,
                PASSWORD.as_ptr().cast(),
                0,
                null(),
                &mut keychain,
            )
        };
        assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
        let keychain = KeychainObject(keychain);
        let made = path_of(keychain.0).expect("a made keychain has a file");
        leave_the_search_list(&made);
        keychain
    }

    /// The keychain file at `path`, made by another process of this test, unlocked.
    #[cfg(test)]
    pub(in super::super) fn open_made(path: &Path) -> KeychainObject {
        let keychain = open(path).expect("a keychain file's path opens");
        // SAFETY: a live keychain and the tests' password.
        let status = unsafe {
            SecKeychainUnlock(
                keychain.0,
                PASSWORD.len() as u32,
                PASSWORD.as_ptr().cast(),
                1,
            )
        };
        assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
        keychain
    }

    /// No prompt from this process: a call that would ask the person is refused instead.
    #[cfg(test)]
    pub(in super::super) fn forbid_prompts() {
        // SAFETY: a process-wide switch, set before any call it governs.
        let status = unsafe { SecKeychainSetUserInteractionAllowed(0) };
        assert_eq!(status, ERR_SUCCESS, "{}", status_words(status));
    }

    /// Delete `keychain`: its file and its items.
    pub(in super::super) fn delete(keychain: &KeychainObject) -> OsStatus {
        // SAFETY: a live keychain this test made.
        unsafe { SecKeychainDelete(keychain.0) }
    }
}
