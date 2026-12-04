//! **The secret store** (0.5.0 ticket T-05-SECRET-STORE; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §6.1, §6.2, §9): one door to store, fetch and delete a named secret — a connector account's
//! app password, a calendar's private ICS address, its OAuth tokens, a hosted server's secret
//! values. One record per connector account or server, keyed by a typed id ([`SecretKey`]); the
//! record's bytes are its owner's to shape.
//!
//! **Where the bytes live, and who can read them.**
//!
//! - **Windows**: one file per key in `<data folder>\secrets\`, holding the DPAPI blob
//!   `CryptProtectData` made of the value for the signed-in account (`CRYPTPROTECT_UI_FORBIDDEN`),
//!   with the key's own name as the optional entropy, so a blob copied under another key's name
//!   does not decrypt. DPAPI binds the blob to the account, not to the program: any process
//!   running as the same account that finds the file and calls DPAPI can decrypt it.
//! - **macOS**: one generic-password item per key in the account's keychain, under the service
//!   [`KEYCHAIN_SERVICE`] with the key as its account, made with an access list whose one trusted
//!   application is the program that made it (`SecAccessCreate` with no list: the calling
//!   program), which the Keychain matches by the program's code signature. Another program that
//!   asks for the item gets the system's own prompt, which is the person's to answer.
//! - **Elsewhere**: no store; every call is refused by name ([`SecretError::Unsupported`]).
//!
//! **What this is not.** On both systems the store protects a secret per OS user: a process of
//! the same user — an agent's included — could in principle read what Folio can read. Folio's
//! broker keeps tokens out of the agents' configuration and prompts; it is a broker, not an OS
//! boundary, and absolute isolation would need one (MCN §6.2, Q35 ruled 2026-11-30). Nothing
//! written here, nor any word built from it, says more than that.
//!
//! **What it never does**: write a value to a log, an error, a `Debug` form or a file other than
//! its own blob. Every error names the key and the step, never the value ([`SecretError`]);
//! [`SecretValue`]'s `Debug` says only its length, and its bytes are overwritten when it is
//! dropped.
//!
//! **Every call can wait**, and takes the [`WorkerCtx`] a worker body is lent: on macOS the
//! Keychain may ask the person (a locked keychain, a program the item does not name), and the
//! call returns when they answer.
//!
//! **A moved copy reads its secrets**: the blobs are the account's and the folder is the data
//! folder every copy of the account shares (Windows), and the Keychain matches the signature,
//! not the path (macOS). An unsigned build is matched by its own code hash, so a rebuilt one is
//! another program to the Keychain and gets the system's prompt.
//!
//! **Uninstall** removes every secret on every run, with `--purge` or without
//! ([`SecretStore::clear_secrets`]; `bt-app`'s uninstall inventory row "Connector secrets").

use crate::admission::WorkerCtx;
use std::{fmt, path::Path};

#[cfg(windows)]
#[path = "secret_store_windows.rs"]
mod arm;

#[cfg(target_os = "macos")]
#[path = "macos_keychain.rs"]
mod arm;

#[cfg(not(any(windows, target_os = "macos")))]
mod arm {
    //! No secret store off Windows and macOS: every call is refused by name.
    use super::{SecretError, SecretKey, SecretValue, SecretsCleared};
    use crate::admission::WorkerCtx;
    use std::path::Path;

    pub(super) struct Place;

    impl Place {
        pub(super) fn for_data_folder(_data: &Path) -> Self {
            Self
        }

        pub(super) fn store(
            &self,
            _worker: &WorkerCtx,
            _key: &SecretKey,
            _value: &SecretValue,
        ) -> Result<(), SecretError> {
            Err(SecretError::Unsupported)
        }

        pub(super) fn fetch(
            &self,
            _worker: &WorkerCtx,
            _key: &SecretKey,
        ) -> Result<Option<SecretValue>, SecretError> {
            Err(SecretError::Unsupported)
        }

        pub(super) fn delete(
            &self,
            _worker: &WorkerCtx,
            _key: &SecretKey,
        ) -> Result<bool, SecretError> {
            Err(SecretError::Unsupported)
        }

        pub(super) fn stored_keys(
            &self,
            _worker: &WorkerCtx,
        ) -> Result<Vec<SecretKey>, SecretError> {
            Err(SecretError::Unsupported)
        }

        /// Nothing was ever stored here, so nothing is left to remove.
        pub(super) fn clear(&self, _worker: &WorkerCtx) -> Result<SecretsCleared, SecretError> {
            Ok(SecretsCleared::default())
        }
    }
}

#[cfg(test)]
#[path = "secret_store_tests.rs"]
mod tests;

/// **The folder below the data folder that holds the Windows blobs**, one file per key.
pub const SECRETS_FOLDER: &str = "secrets";

/// **The Keychain service every macOS item is filed under**; the item's account is its key.
pub const KEYCHAIN_SERVICE: &str = "io.github.lulu-loopp.folio.secrets";

/// **The largest value the store keeps**, in bytes: far above an app password, an ICS address or
/// a pair of OAuth tokens, and a bound on what one call hands DPAPI or the Keychain.
pub const SECRET_VALUE_LIMIT: usize = 64 * 1024;

/// The longest id a key carries.
const KEY_ID_LIMIT: usize = 64;

/// The extension of a Windows blob's file.
#[cfg(any(windows, test))]
const BLOB_EXTENSION: &str = ".secret";

/// The kind a staging sibling of a blob is named with (`file_replace::sibling_path`).
#[cfg(any(windows, test))]
const STAGING_KIND: &str = "staging";

/// **What a secret belongs to** — the first half of its key (MCN §5, typed resource ids).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SecretKind {
    /// A mail account: its app password.
    Mail,
    /// A calendar account: its private ICS address, and its OAuth tokens when its events are
    /// written.
    Calendar,
    /// A hosted MCP server: its secret values, by name.
    Server,
}

impl SecretKind {
    /// Every kind, in the order a listing sorts them.
    pub const ALL: [Self; 3] = [Self::Mail, Self::Calendar, Self::Server];

    /// The word the key is written with: `mail`, `calendar`, `server`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Calendar => "calendar",
            Self::Server => "server",
        }
    }

    fn of_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// **A secret's key**: its kind and an id Folio minted when the account or server was added
/// (MCN §5: `mail:<uuid>`, `calendar:<uuid>`, `server:<server id>`). A label, an address, an ICS
/// URL or a password is never an id.
///
/// The id is 1 to 64 of `a`–`z`, `0`–`9`, `-` and `_`: lowercase, so two keys never share a file
/// on a disk that ignores case, and with no `.`, `:` or separator, so the file name and the
/// Keychain account spell the key back exactly.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SecretKey {
    kind: SecretKind,
    id: String,
}

impl SecretKey {
    /// The key of `kind` and `id`.
    ///
    /// # Errors
    /// [`SecretError::MalformedKey`] when `id` is not 1 to 64 of `a`–`z`, `0`–`9`, `-`, `_`. The
    /// error does not repeat the id: a caller that handed a secret where an id belongs does not
    /// get it written into a log line.
    pub fn new(kind: SecretKind, id: &str) -> Result<Self, SecretError> {
        let well_formed = (1..=KEY_ID_LIMIT).contains(&id.len())
            && id
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'));
        if well_formed {
            Ok(Self {
                kind,
                id: id.to_owned(),
            })
        } else {
            Err(SecretError::MalformedKey)
        }
    }

    /// What the secret belongs to.
    #[must_use]
    pub fn kind(&self) -> SecretKind {
        self.kind
    }

    /// The id Folio minted for it.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The key written as `<kind>:<id>`, which [`Self::parse_written`] reads back.
    ///
    /// # Errors
    /// [`SecretError::MalformedKey`] for any text that is not a key's written form.
    pub fn parse_written(text: &str) -> Result<Self, SecretError> {
        let (word, id) = text.split_once(':').ok_or(SecretError::MalformedKey)?;
        Self::new(
            SecretKind::of_word(word).ok_or(SecretError::MalformedKey)?,
            id,
        )
    }

    /// The Windows blob's file name: `<kind>.<id>.secret`.
    #[cfg(any(windows, test))]
    fn file_name(&self) -> String {
        format!("{}.{}{BLOB_EXTENSION}", self.kind.word(), self.id)
    }

    /// The key a Windows blob's file name spells, if it is one.
    #[cfg(any(windows, test))]
    fn of_file_name(name: &str) -> Option<Self> {
        let (word, id) = name.strip_suffix(BLOB_EXTENSION)?.split_once('.')?;
        Self::new(SecretKind::of_word(word)?, id).ok()
    }

    /// Whether `name` is a staging sibling of a blob this store writes: a blob's file name, then
    /// `.staging-` (`file_replace::sibling_path`). An unfinished write leaves one.
    #[cfg(any(windows, test))]
    fn is_staging_name(name: &str) -> bool {
        name.split_once(&format!("{BLOB_EXTENSION}.{STAGING_KIND}-"))
            .is_some_and(|(stem, _)| {
                Self::of_file_name(&format!("{stem}{BLOB_EXTENSION}")).is_some()
            })
    }
}

impl fmt::Display for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.word(), self.id)
    }
}

/// **A secret's bytes.** Never printed: `Debug` says its length, there is no `Display`, and the
/// bytes are overwritten with zeros when the value is dropped.
pub struct SecretValue(Vec<u8>);

impl SecretValue {
    /// The value of `bytes`.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// The value's bytes, for the one call that hands them to the service that asked.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// How many bytes it holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretValue({} bytes)", self.0.len())
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: a valid, aligned, exclusively borrowed byte of this vector; the volatile
            // write is one the compiler may not drop as a dead store.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

/// **The step a refusal happened at**, which its words name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretStep {
    /// Writing a value.
    Store,
    /// Reading a value back.
    Fetch,
    /// Deleting one key's value.
    Delete,
    /// Listing the keys.
    List,
    /// Removing every value (the uninstall's).
    Clear,
}

impl SecretStep {
    const fn words(self) -> &'static str {
        match self {
            Self::Store => "storing",
            Self::Fetch => "reading",
            Self::Delete => "deleting",
            Self::List => "listing",
            Self::Clear => "removing",
        }
    }
}

/// **Why the store refused.** Every form names the key and the step and never the value: a
/// refusal's words are the system's reason (a DPAPI error, an `OSStatus` and its message, an I/O
/// error with its path), none of which carries the bytes being stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretError {
    /// The key is not one this store files ([`SecretKey::new`]).
    MalformedKey,
    /// The value is larger than [`SECRET_VALUE_LIMIT`].
    TooLarge {
        /// The key it was to be stored under.
        key: SecretKey,
        /// Its length.
        bytes: usize,
    },
    /// This system has no store Folio uses (neither Windows nor macOS).
    Unsupported,
    /// The system, or the disk, refused a step.
    Refused {
        /// The key the step was for; none for a listing or the whole store's removal.
        key: Option<SecretKey>,
        /// The step.
        step: SecretStep,
        /// The system's reason.
        reason: String,
    },
}

impl SecretError {
    fn refused(key: Option<&SecretKey>, step: SecretStep, reason: impl fmt::Display) -> Self {
        Self::Refused {
            key: key.cloned(),
            step,
            reason: reason.to_string(),
        }
    }
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedKey => write!(
                f,
                "a secret's key is mail:, calendar: or server: and 1 to {KEY_ID_LIMIT} of a-z, \
                 0-9, '-' and '_'"
            ),
            Self::TooLarge { key, bytes } => write!(
                f,
                "the secret {key} is {bytes} bytes, and the store keeps at most \
                 {SECRET_VALUE_LIMIT}"
            ),
            Self::Unsupported => f.write_str("this system has no secret store Folio uses"),
            Self::Refused {
                key: Some(key),
                step,
                reason,
            } => write!(f, "{} the secret {key} was refused: {reason}", step.words()),
            Self::Refused {
                key: None,
                step,
                reason,
            } => write!(f, "{} the secrets was refused: {reason}", step.words()),
        }
    }
}

impl std::error::Error for SecretError {}

/// **What [`SecretStore::clear_secrets`] did**: one entry per secret it found, named by its key
/// (or, for an unfinished write's staging file, by that file's name), with what came of its
/// removal; and what it found in the store's folder that is not the store's and left (Windows).
#[derive(Debug, Default)]
pub struct SecretsCleared {
    /// Every secret found, and whether its removal succeeded.
    pub items: Vec<(String, Result<(), SecretError>)>,
    /// What stood in the store's folder and is not the store's: left, with the folder.
    pub left: Vec<std::path::PathBuf>,
}

/// **The account's secret store** — see the module's documentation for where the bytes live.
pub struct SecretStore {
    place: arm::Place,
}

/// Tests only, as [`crate::loopback_server`] is: this crate's own and, through the
/// `trust-harness` feature, a dependent's (`bt-app`'s mail connector, T-05-MAIL-CLIENTS).
#[cfg(any(test, feature = "trust-harness"))]
impl SecretStore {
    /// **A store no test shares with the person**: on Windows the blobs in `folder`'s
    /// [`SECRETS_FOLDER`], on macOS a new keychain file in `folder` (deleted with the store),
    /// elsewhere the refusing store.
    #[doc(hidden)]
    #[must_use]
    pub fn throwaway(folder: &Path) -> Self {
        #[cfg(target_os = "macos")]
        let place = arm::Place::throwaway_keychain(&folder.join("secret-store-test.keychain"));
        #[cfg(not(target_os = "macos"))]
        let place = arm::Place::for_data_folder(folder);
        Self { place }
    }
}

impl SecretStore {
    /// The store of the account whose data folder is `data`: on Windows its blobs are in
    /// `data`'s [`SECRETS_FOLDER`]; on macOS the account's keychain holds them, which `data`
    /// does not name.
    #[must_use]
    pub fn for_data_folder(data: &Path) -> Self {
        Self {
            place: arm::Place::for_data_folder(data),
        }
    }

    /// Store `value` under `key`, replacing what was there.
    ///
    /// # Errors
    /// [`SecretError::TooLarge`] past [`SECRET_VALUE_LIMIT`]; [`SecretError::Unsupported`] off
    /// Windows and macOS; [`SecretError::Refused`] with the system's reason.
    pub fn store_secret(
        &self,
        worker: &WorkerCtx,
        key: &SecretKey,
        value: &SecretValue,
    ) -> Result<(), SecretError> {
        if value.len() > SECRET_VALUE_LIMIT {
            return Err(SecretError::TooLarge {
                key: key.clone(),
                bytes: value.len(),
            });
        }
        self.place.store(worker, key, value)
    }

    /// The value stored under `key`, or `None` when there is none.
    ///
    /// # Errors
    /// [`SecretError::Unsupported`] off Windows and macOS; [`SecretError::Refused`] with the
    /// system's reason — on Windows a blob that does not decrypt for this account under this
    /// key, on macOS a person who declined the system's prompt.
    pub fn fetch_secret(
        &self,
        worker: &WorkerCtx,
        key: &SecretKey,
    ) -> Result<Option<SecretValue>, SecretError> {
        self.place.fetch(worker, key)
    }

    /// Delete the value stored under `key`: `true` when there was one.
    ///
    /// # Errors
    /// As [`Self::fetch_secret`].
    pub fn delete_secret(&self, worker: &WorkerCtx, key: &SecretKey) -> Result<bool, SecretError> {
        self.place.delete(worker, key)
    }

    /// Every key a value is stored under, sorted.
    ///
    /// # Errors
    /// As [`Self::fetch_secret`].
    pub fn secret_keys(&self, worker: &WorkerCtx) -> Result<Vec<SecretKey>, SecretError> {
        let mut keys = self.place.stored_keys(worker)?;
        keys.sort();
        Ok(keys)
    }

    /// **Remove every secret** — the uninstall's step, on every uninstall: every value the
    /// store holds, an unfinished write's staging file with them, and on Windows the folder
    /// itself when nothing else stands in it. Off Windows and macOS nothing was ever stored, and
    /// the answer is empty.
    ///
    /// # Errors
    /// [`SecretError::Refused`] when the store cannot be listed (on Windows, a `secrets` that is
    /// a link or not a folder is refused rather than followed); each value's own refusal is its
    /// entry's.
    pub fn clear_secrets(&self, worker: &WorkerCtx) -> Result<SecretsCleared, SecretError> {
        self.place.clear(worker)
    }
}
