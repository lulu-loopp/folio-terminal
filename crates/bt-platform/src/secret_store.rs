//! **The secret store** (0.5.0 ticket T-05-SECRET-STORE; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §6.1, §6.2, §9): one door to store, fetch and delete a named secret — a connector account's
//! app password, a calendar's private ICS address, its OAuth tokens, a hosted server's secret
//! values. One record per connector account or server, keyed by a typed id ([`SecretKey`]) Folio
//! mints (an opaque account id, never a mail address); the record's bytes are its owner's to shape.
//!
//! **Where the bytes live, and who can read them.**
//!
//! - **Windows**: one file per key in `<data folder>\secrets\`, holding the DPAPI blob
//!   `CryptProtectData` made of the value for the signed-in account (`CRYPTPROTECT_UI_FORBIDDEN`),
//!   with the key's own name as the optional entropy, so a blob copied under another key's name
//!   does not decrypt. The entropy is no secret: DPAPI binds the blob to the account, not to the
//!   program, and any process running as the same account that finds the file and calls DPAPI
//!   can decrypt it. The folder and its files take the data folder's inherited permissions (no
//!   access list of their own), and follow the data folder wherever it is synchronised; a blob
//!   carried to another machine does not decrypt there (a fetch is refused, not `None`), except
//!   under a roaming profile, which carries the account's DPAPI keys with it. A `secrets` that
//!   is a link or not a folder is refused by every call; the folders above it are not examined.
//! - **macOS**: one generic-password item per key in the **login keychain** of the account whose
//!   home the store is given (`<home>/Library/Keychains/login.keychain-db`), named on every call
//!   — added there (`kSecUseKeychain`) and searched there alone (`kSecMatchSearchList`) — so the
//!   account's default keychain and search list, which the person or another program may change,
//!   do not move it. Filed under the service [`KEYCHAIN_SERVICE`] with the key as its account and
//!   `Folio: <key>` as its label: these attributes are readable without the value by any program
//!   of the account, so they carry nothing but the key. A new item is made with an access list
//!   whose one trusted application is the program that made it (`SecAccessCreate` with no list);
//!   that is the item's first policy, not a fixed one — a replacement keeps the item's list as it
//!   is, with whatever the person has since allowed. The Keychain matches a trusted program by
//!   its code signature's designated requirement (see "A moved copy" below). A program not on the
//!   list that asks for the value gets the system's prompt, which is the person's to answer, or,
//!   where nobody can answer, a refusal.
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
//! [`SecretValue`]'s `Debug` says only its length. **What it wipes** is what Folio's own code
//! holds: a [`SecretValue`]'s bytes when it is dropped, and on Windows every block DPAPI hands
//! back (the plaintext from `CryptUnprotectData`, the blob from `CryptProtectData`), before it is
//! freed on every path — both with volatile writes the compiler may not remove ([`wipe`]). The
//! `Vec` a block is copied into is the caller's: a fetched value goes on as a [`SecretValue`]. Copies the system keeps (DPAPI's and the Keychain's own buffers,
//! the `CFData` a fetch is answered with, which is released unwiped) are the system's.
//!
//! **Every call can wait**, and takes the [`WorkerCtx`] a worker body is lent: on macOS the
//! Keychain may ask the person (a locked keychain, a program the item does not name), and the
//! call returns when they answer.
//!
//! **A moved copy**, by what the systems document and what was observed (the ticket's report,
//! §"Fix round"):
//!
//! - **Windows**: the blobs are the account's and the folder is the data folder every copy of
//!   the account shares, so any copy reads them (documented by DPAPI; observed by the tests,
//!   which decrypt in another process than the one that stored).
//! - **macOS**: the item trusts the program by its designated requirement, not its path. A
//!   build that is only ad-hoc signed (a development build, or `scripts/release/macos/sign.sh`
//!   without an identity) is matched by its code hash: a copy of the same binary moved elsewhere
//!   is the same program, and a rebuilt one is another program, which gets the prompt (or, with
//!   nobody to answer, a refusal). Observed by the tests: a copy of the test binary in another
//!   folder reads the secret; a copy re-signed ad hoc under another identifier — another code
//!   hash — is refused, with prompts forbidden. That a rebuilt binary fares as the re-signed copy
//!   does follows from its code hash; no real rebuild was tried. A release signed with a
//!   Developer ID keeps its access across moves and upgrades while its designated requirement
//!   (the identifier and the team's certificate) still matches — Apple's documented behaviour,
//!   not observed here.
//!
//! **Uninstall** removes every secret on every run, with `--purge` or without
//! ([`SecretStore::clear_secrets`]; `bt-app`'s uninstall inventory row "Connector secrets"), on
//! each road that runs Folio's cleanup: `uninstall.cmd` and `--uninstall` (which keep the program
//! when any row refuses), Scoop's `pre_uninstall` hook (`--uninstall-cleanup`), and Homebrew's
//! `zap` (`--uninstall-cleanup` with `must_succeed: true`, so a running Folio or a refused row
//! stops the zap with Homebrew's error, the cask still installed: from Homebrew 7.0.10 before
//! the app and the data are removed, earlier before the data are — observed with a probe cask
//! on Homebrew 7.0.16). **Two roads run no code of Folio's** and so remove
//! no secret: a plain `brew uninstall` (no zap: Homebrew runs a cask's `uninstall` steps on
//! upgrades too) and an app dragged to the Trash. The Keychain items stay in the login keychain
//! after them; they are removed by running the cleanup before the app goes
//! (`Folio.app/Contents/MacOS/folio --uninstall-cleanup`, or `brew uninstall --zap folio`), or
//! afterwards by
//! `security delete-generic-password -s io.github.lulu-loopp.folio.secrets "$HOME/Library/Keychains/login.keychain-db"`
//! — the login keychain named, as the store names it, since without it `security` searches only
//! the account's search list, which may leave the login keychain out and then reports no item
//! while every one remains. Run it again while it answers 0 (one item deleted each time) until it
//! answers 44 (`The specified item could not be found in the keychain.`); any other answer — a
//! locked keychain, a refused authorization — is an error, and the items may remain. (The test
//! runs this shape against a test keychain: unlocked, it deleted each item with no prompt; a
//! locked login keychain asks for its password first.) Or in Keychain Access, the items labelled
//! `Folio: `.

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
        pub(super) fn for_account(_data: &Path, _home: &Path) -> Self {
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

/// **The login keychain of the account whose home is `home`**, where the macOS store files
/// every item ([`SecretStore::for_account`]): `<home>/Library/Keychains/login.keychain-db`.
#[cfg(target_os = "macos")]
#[must_use]
pub fn login_keychain(home: &Path) -> std::path::PathBuf {
    arm::login_keychain(home)
}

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

/// **The largest blob a fetch reads**: DPAPI's blob of a value of [`SECRET_VALUE_LIMIT`] is the
/// value padded to its cipher's block, after a header and before a signature of a few hundred
/// bytes (a test stores a value of the limit and holds its blob under this); a file larger than
/// this is not one the store wrote, and is refused without being read past it.
#[cfg(windows)]
const BLOB_LIMIT: usize = SECRET_VALUE_LIMIT + 4096;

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
        wipe(&mut self.0);
    }
}

/// **Overwrite `bytes` with zeros, in writes the compiler may not remove**: each a volatile
/// write, then a fence no later access can be moved above — the guarantee `SecureZeroMemory`
/// gives, written in Rust, for every buffer of plaintext this crate owns.
pub(crate) fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: a valid, aligned, exclusively borrowed byte; a volatile write is never removed
        // as a dead store.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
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
    /// [`SECRETS_FOLDER`], on macOS a new keychain file in `folder`, taken out of the account's
    /// search list as soon as it is made ([`Self::discard`] deletes it), elsewhere the refusing
    /// store.
    #[doc(hidden)]
    #[must_use]
    pub fn throwaway(folder: &Path) -> Self {
        std::fs::create_dir_all(folder).expect("a test's folder is made");
        #[cfg(target_os = "macos")]
        let place = arm::Place::throwaway_keychain(&folder.join("secret-store-test.keychain-db"));
        #[cfg(not(target_os = "macos"))]
        let place = arm::Place::for_account(folder, folder);
        Self { place }
    }

    /// **The end of a throwaway store, checked**: on macOS its keychain deleted, with the
    /// deletion's own answer, and its file gone; nothing to do elsewhere.
    ///
    /// # Errors
    ///
    /// What the deletion said, or what is still there after it.
    #[doc(hidden)]
    pub fn discard(self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        return self.place.discard();
        #[cfg(not(target_os = "macos"))]
        Ok(())
    }
}

impl SecretStore {
    /// **The store of the account whose data folder is `data` and whose home is `home`**: on
    /// Windows its blobs are in `data`'s [`SECRETS_FOLDER`]; on macOS the login keychain in
    /// `home`'s `Library/Keychains` holds them, named on every call. A keychain that is not
    /// there holds nothing: a fetch finds `None`, a clear nothing, a store is refused.
    #[must_use]
    pub fn for_account(data: &Path, home: &Path) -> Self {
        Self {
            place: arm::Place::for_account(data, home),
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
