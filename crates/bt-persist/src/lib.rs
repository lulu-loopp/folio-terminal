//! Versioned persistence for `settings.json`/`session.json`, based on
//! `docs/M2-persistence-schema-v1.md` (the authority for every field, file,
//! and failure path here — this crate does not reinterpret it) and, for the
//! restart-time consumers of `session.json`'s `term`/`files` leaves,
//! `docs/M2-restart-shell-contract.md`.
//!
//! This is a pure library: it knows how to read/write the two JSON files
//! given explicit paths, and how to degrade gracefully when either is
//! missing, corrupt, from a future version, or internally inconsistent. It
//! does **not** know where `%APPDATA%\Folio\` is, does not spawn
//! any timer or background thread, and is not wired into `bt-app` — per the
//! implementation brief that wiring (actual storage paths, the ~1-2s
//! debounce duration, alert UI, actually calling `probe_sentinel` at
//! startup) belongs to the chrome slice that consumes this crate.
//!
//! ## Layout
//! - [`settings`] / [`SettingsV1`] — `settings.json` (§2).
//! - [`session`] / [`SessionV1`] and [`layout`] / [`LayoutNodeV1`] —
//!   `session.json` and the `split{dir,ratio}|leaf` tree it embeds (§3).
//! - [`migrate`] — the read fallback chain (§1.3/§5.4) and forward-migration
//!   scaffold.
//! - [`atomic`] — same-dir-temp-then-rename atomic writes (§5.2).
//! - [`debounce`] — a timer-free debounce state machine (§5.1); the actual
//!   1-2s duration is a caller-supplied `Duration`, not a constant here.
//! - [`write_tracker`] — the write-failure alert cadence (§5.3): one alert
//!   per failure streak, not per attempt.
//! - [`sentinel`] — the crash-vs-clean-exit sentinel file primitives (§5.5).
//! - [`profiles`] / [`ProfilesV1`] — `profiles.json`, the profile table's
//!   departures from the shipped five plus the user's own profiles.
//! - [`pins`] / [`PinsV1`] — `pins.json`, the one table of folders, files and
//!   URLs the user said to keep.
//! - [`update`] / [`UpdateCheckV1`] — `update-check.json`, when the releases
//!   page was last asked and what it said.
//! - [`release_keys`] / [`ReleaseKeysV1`] — `release-keys.json`, the release keys a verified
//!   release statement has retired.
//! - [`grants`] / [`GrantsV1`] — `grants.json`, the *Always allow* answers the person gave an
//!   agent program for a resource (0.5.0 T-05-CARD).
//! - [`export`] — the one-file settings export (`folio_export`), whose parts
//!   are read back through the same chain their own files are.
//! - [`scheme`] — one Windows Terminal colour-scheme object, parsed. The one
//!   reader here that is not versioned by this crate, because the format is
//!   somebody else's; where scheme files live and which of them exist is
//!   `bt-app`'s question, and deliberately not this crate's.

#![cfg_attr(test, allow(clippy::disallowed_methods))]
// Every `stderr` line goes to the writer that owns where `stderr` points, never written by the
// thread that said it (T-TRACE-SINK-OFF-THE-CALLING-THREAD): `bt-app`'s `diagnostics::stderr_line`, or
// the road `fn main` installs in a crate below it. `stdout` is the same file in a Log run, so no
// product line goes there either. Tests: `clippy.toml`'s `allow-print-in-tests`.
#![deny(clippy::print_stderr)]
#![deny(clippy::print_stdout)]

mod atomic;
mod debounce;
mod error;
mod export;
mod grants;
mod keybindings;
mod layout;
mod migrate;
mod pins;
mod profiles;
mod release_keys;
mod scheme;
mod sentinel;
mod session;
mod settings;
mod update;
mod write_tracker;

pub use atomic::{
    Staging, atomic_replace_keeping_metadata, atomic_replace_preserving, atomic_write,
    atomic_write_carrying_from, commit_staged, stage_beside,
};
pub use debounce::Debouncer;
pub use error::WriteError;
pub use export::{
    EXPORT_FILE_NAME, ExportParts, ExportRefusal, FOLIO_EXPORT_VERSION, ImportedParts,
    parse_export, read_export, serialize_export,
};
pub use grants::{
    GRANTS_SCHEMA_VERSION, GrantOperationV1, GrantRecordV1, GrantResourceKindV1, GrantResourceV1,
    GrantsV1,
};
pub use keybindings::{
    BindingOverrideV1, KEYBINDINGS_SCHEMA_VERSION, KeybindingsPlatformV1, KeybindingsV1,
};
pub use layout::{
    AgentLaunchV1, AgentRecordV1, FilesLeafV1, FilesViewV1, LayoutNodeV1, LeafNodeV1,
    MAX_LAST_COMMAND_CHARS, PreviewLeafV1, RATIO_PPM_MAX, SplitDirV1, SplitNodeV1, TermLeafV1,
    resume_id_is_well_formed, session_id_is_well_formed,
};
pub use migrate::{
    DocumentBytes, FallbackReason, GRANTS_MIGRATIONS, KEYBINDINGS_MIGRATIONS, Keeping,
    MAX_DOCUMENT_BYTES, MigrationStep, PINS_MIGRATIONS, PROFILES_MIGRATIONS,
    RELEASE_KEYS_MIGRATIONS, ReadReport, RejectedStamp, SESSION_MIGRATIONS, SETTINGS_MIGRATIONS,
    StableRead, UPDATE_CHECK_MIGRATIONS, keep_beside_as_rejected, read_kept_copy, read_stable,
    read_stable_between, rejected_stamp_of, schema_version_of,
};
pub use pins::{PINS_SCHEMA_VERSION, PinEntryV1, PinKind, PinsV1};
pub use profiles::{
    CandidateV1, MarkV1, NamedStartAtV1, NamedStartingDirV1, PROFILES_SCHEMA_VERSION,
    ProfileEntryV1, ProfilesV1, ProgramV1, ResolutionV1, StartAtV1, StartingDirV1,
};
pub use release_keys::{RELEASE_KEYS_SCHEMA_VERSION, ReleaseKeysV1};
pub use scheme::{SchemeFileV1, SchemeParseError, parse_scheme, write_scheme};
pub use sentinel::{ExitState, create_sentinel, probe_sentinel, remove_sentinel};
pub use session::{
    DegradationReport, GraphFilterV1, MAX_RESTORED_PANES, MAX_RESTORED_TABS_PER_WINDOW,
    MAX_RESTORED_WINDOWS, PreviewPaneV1, PreviewPoolEntryV1, PreviewSourceV1, QuakePlacementV1,
    RecentEntryV1, RecentFolderV1, RecentPreviewV1, RecentSeedV1, SESSION_SCHEMA_VERSION,
    SessionCursorStyleV1, SessionSidebarModeV1, SessionTabLayoutV1, SessionThemeV1, SessionV1,
    SessionWindowV1, TabPreviewV1, TabV1, WindowBoundsV1, WindowStateV1,
};
pub use settings::{
    BROWSER_PROFILE_NAME_MAX, BROWSER_RETIRED_STORES_KEPT, BackgroundFitV1, BrowserProfileStateV1,
    BrowserProfileV1, BrowserV1, CALENDAR_REFRESH_RANGE, CalendarAccountV1, ConnectorsV1,
    DEFAULT_BACKGROUND_IMAGE, DEFAULT_BACKGROUND_IMAGE_OPACITY, DEFAULT_BACKGROUND_OPACITY,
    DEFAULT_BLOCK_MAX_HEIGHT, DEFAULT_CALENDAR_REFRESH_MINUTES, DEFAULT_DARK_SCHEME,
    DEFAULT_FOCUS_CARD_HEIGHT, DEFAULT_LIGHT_SCHEME, DEFAULT_PROFILE_UNSET,
    DEFAULT_QUAKE_DISMISS_ON_BLUR, DEFAULT_QUAKE_HEIGHT, DEFAULT_QUAKE_RESTORE,
    DEFAULT_QUAKE_TOP_GAP, DEFAULT_QUAKE_WIDTH, DEFAULT_SCROLLBACK_LINES,
    DEFAULT_TERMINAL_FONT_FAMILY, DEFAULT_TERMINAL_FONT_SIZE, FirstHideToastV1, FirstRunCardV1,
    LanguageV1, LaunchOpensV1, MAXIMUM_QUAKE_TOP_GAP, MINIMUM_BACKGROUND_OPACITY,
    MINIMUM_QUAKE_HEIGHT, MINIMUM_QUAKE_WIDTH, MailAccountStateV1, MailAccountV1, MailSecurityV1,
    MailServerV1, MinimumContrastV1, QuakeRestoreV1, SETTINGS_SCHEMA_VERSION, SOCIAL_SITES_SEED,
    SearchEngineV1, SettingsV1, SplitDirectionV1, ThemeModeV1, WebColorSchemeV1, WebPagesUsedV1,
    browser_profile_number, calendar_account_number, is_browser_profile_name, is_browser_store,
    is_mail_address, is_mail_host, is_social_site_entry, mail_account_number, social_sites_seed,
};
pub use update::{UPDATE_CHECK_SCHEMA_VERSION, UpdateCheckV1};
pub use write_tracker::{WriteAlertAction, WriteFailureTracker};

use std::path::Path;
use std::sync::Arc;

/// Reads `settings.json` from `path`, applying the full §5.4 fallback chain.
/// Never panics and never returns an `Err` — a failure to load is
/// represented entirely by the returned [`ReadReport`], with `SettingsV1`
/// always a usable value (defaults on any failure).
pub fn read_settings(path: &Path) -> (SettingsV1, ReadReport) {
    read_settings_keeping(path, Keeping::Now)
}

/// [`read_settings`], with the keeping of a refused file the caller's to
/// choose ([`Keeping`]).
pub fn read_settings_keeping(path: &Path, keeping: Keeping) -> (SettingsV1, ReadReport) {
    migrate::read_with_fallback(path, SETTINGS_SCHEMA_VERSION, SETTINGS_MIGRATIONS, keeping)
}

/// [`read_settings_keeping`], also returning the bytes the read had in hand
/// ([`DocumentBytes`]) — what a store's revision is made of.
pub fn read_settings_keeping_bytes(
    path: &Path,
    keeping: Keeping,
) -> (SettingsV1, ReadReport, DocumentBytes) {
    migrate::read_with_fallback_bytes(path, SETTINGS_SCHEMA_VERSION, SETTINGS_MIGRATIONS, keeping)
}

/// Reads `session.json` from `path`, applying the §5.4 fallback chain and
/// then the §5.4-case-3 per-leaf degradation pass (ratio clamping; unknown
/// leaf kinds are already placeholders by the time this returns — see
/// [`LeafNodeV1::Unknown`]). The [`DegradationReport`] is empty whenever the
/// file didn't load at all (there is nothing to degrade in `T::default()`)
/// and otherwise records what had to be fixed, for the caller to decide
/// whether to surface a banner.
pub fn read_session(path: &Path) -> (SessionV1, ReadReport, DegradationReport) {
    read_session_keeping(path, Keeping::Now)
}

/// [`read_session`], with the keeping of a refused file the caller's to choose
/// ([`Keeping`]).
pub fn read_session_keeping(
    path: &Path,
    keeping: Keeping,
) -> (SessionV1, ReadReport, DegradationReport) {
    let (session, report, degradation, _bytes) = read_session_keeping_bytes(path, keeping);
    (session, report, degradation)
}

/// [`read_session_keeping`], also returning the bytes the read had in hand
/// ([`DocumentBytes`]). A loaded document's bytes precede migration and
/// degradation, so a sibling copy can preserve fields and leaves this build
/// does not understand.
pub fn read_session_keeping_bytes(
    path: &Path,
    keeping: Keeping,
) -> (SessionV1, ReadReport, DegradationReport, DocumentBytes) {
    let (mut session, report, loaded_bytes) = migrate::read_with_fallback_bytes::<SessionV1>(
        path,
        SESSION_SCHEMA_VERSION,
        SESSION_MIGRATIONS,
        keeping,
    );
    let degradation = session.degrade_in_place();
    (session, report, degradation, loaded_bytes)
}

/// `bytes` read as `session.json` is read — the version envelope, the migrations, the typed
/// parse — without a disk ([`parse_settings`]'s rule). The per-leaf degradation pass of
/// [`read_session`] is not run: what is asked is whether this build reads the document at all
/// (0.4.10 plan row 68f).
pub fn parse_session(bytes: &[u8]) -> Result<SessionV1, FallbackReason> {
    migrate::parse_document(bytes, SESSION_SCHEMA_VERSION, SESSION_MIGRATIONS)
}

/// Serializes `settings` and writes it to `path` via [`atomic_write`], and
/// answers the bytes that landed — what a store's revision becomes.
/// Pretty-printed (§1.1: "人可读可 diff" is one of the reasons `settings.json`
/// is JSON at all).
pub fn write_settings_atomic(path: &Path, settings: &SettingsV1) -> Result<Arc<[u8]>, WriteError> {
    let bytes = serialize_settings(settings)?;
    atomic_write(path, &bytes)?;
    Ok(bytes.into())
}

/// `settings` as the bytes [`write_settings_atomic`] writes, without touching a disk — what the
/// storage worker is handed ([`serialize_session`]'s split, one file over).
pub fn serialize_settings(settings: &SettingsV1) -> Result<Vec<u8>, WriteError> {
    serde_json::to_vec_pretty(settings).map_err(|source| WriteError::Serialize {
        what: "SettingsV1",
        source,
    })
}

/// `bytes` read as `settings.json` is read — the version envelope, the migrations, the typed
/// parse — without a disk: the chain [`read_settings`] applies to what it read.
pub fn parse_settings(bytes: &[u8]) -> Result<SettingsV1, FallbackReason> {
    migrate::parse_document(bytes, SETTINGS_SCHEMA_VERSION, SETTINGS_MIGRATIONS)
}

/// Reads `keybindings.json` from `path`, applying the same §5.4 fallback chain
/// the other two files get. A missing file is [`ReadReport::NotFound`] and is
/// the ordinary case — most machines never customise a chord — while a damaged
/// one falls back to *no overrides at all*, which leaves the caller's table at
/// this build's defaults. Never returns an `Err`: a shortcut file that cannot be
/// read must not be a terminal that will not start.
pub fn read_keybindings(path: &Path) -> (KeybindingsV1, ReadReport) {
    read_keybindings_keeping(path, Keeping::Now)
}

/// [`read_keybindings`], with the keeping of a refused file the caller's to
/// choose ([`Keeping`]).
pub fn read_keybindings_keeping(path: &Path, keeping: Keeping) -> (KeybindingsV1, ReadReport) {
    migrate::read_with_fallback(
        path,
        KEYBINDINGS_SCHEMA_VERSION,
        KEYBINDINGS_MIGRATIONS,
        keeping,
    )
}

/// [`read_keybindings_keeping`], also returning the bytes the read had in hand
/// ([`DocumentBytes`]).
pub fn read_keybindings_keeping_bytes(
    path: &Path,
    keeping: Keeping,
) -> (KeybindingsV1, ReadReport, DocumentBytes) {
    migrate::read_with_fallback_bytes(
        path,
        KEYBINDINGS_SCHEMA_VERSION,
        KEYBINDINGS_MIGRATIONS,
        keeping,
    )
}

/// Serializes `keybindings` and writes it to `path` via [`atomic_write`], and
/// answers the bytes that landed. Pretty-printed for [`write_settings_atomic`]'s reason, and rather more so:
/// this is the one file of the three a user is actively invited to hand-edit.
pub fn write_keybindings_atomic(
    path: &Path,
    keybindings: &KeybindingsV1,
) -> Result<Arc<[u8]>, WriteError> {
    let bytes = serialize_keybindings(keybindings)?;
    atomic_write(path, &bytes)?;
    Ok(bytes.into())
}

/// `keybindings` as the bytes [`write_keybindings_atomic`] writes, without touching a disk.
pub fn serialize_keybindings(keybindings: &KeybindingsV1) -> Result<Vec<u8>, WriteError> {
    serde_json::to_vec_pretty(keybindings).map_err(|source| WriteError::Serialize {
        what: "KeybindingsV1",
        source,
    })
}

/// `bytes` read as `keybindings.json` is read, without a disk ([`parse_settings`]'s rule).
pub fn parse_keybindings(bytes: &[u8]) -> Result<KeybindingsV1, FallbackReason> {
    migrate::parse_document(bytes, KEYBINDINGS_SCHEMA_VERSION, KEYBINDINGS_MIGRATIONS)
}

/// Reads `profiles.json` from `path`, applying the same §5.4 fallback chain the
/// other three files get. A missing file is [`ReadReport::NotFound`] and is the
/// ordinary case — most machines never touch a profile — while a damaged one
/// falls back to *no departures at all*, which leaves the caller's table at this
/// build's shipped five. Never returns an `Err`: a profile file that cannot be
/// read must not be a terminal that will not start.
pub fn read_profiles(path: &Path) -> (ProfilesV1, ReadReport) {
    read_profiles_keeping(path, Keeping::Now)
}

/// [`read_profiles`], with the keeping of a refused file the caller's to
/// choose ([`Keeping`]).
pub fn read_profiles_keeping(path: &Path, keeping: Keeping) -> (ProfilesV1, ReadReport) {
    migrate::read_with_fallback(path, PROFILES_SCHEMA_VERSION, PROFILES_MIGRATIONS, keeping)
}

/// [`read_profiles_keeping`], also returning the bytes the read had in hand
/// ([`DocumentBytes`]).
pub fn read_profiles_keeping_bytes(
    path: &Path,
    keeping: Keeping,
) -> (ProfilesV1, ReadReport, DocumentBytes) {
    migrate::read_with_fallback_bytes(path, PROFILES_SCHEMA_VERSION, PROFILES_MIGRATIONS, keeping)
}

/// Serializes `profiles` and writes it to `path` via [`atomic_write`], and
/// answers the bytes that landed. Pretty-printed for [`write_settings_atomic`]'s reason, and as much as
/// [`write_keybindings_atomic`] is: this is the other file a user is invited to
/// open and read top to bottom.
pub fn write_profiles_atomic(path: &Path, profiles: &ProfilesV1) -> Result<Arc<[u8]>, WriteError> {
    let bytes = serialize_profiles(profiles)?;
    atomic_write(path, &bytes)?;
    Ok(bytes.into())
}

/// `profiles` as the bytes [`write_profiles_atomic`] writes, without touching a disk.
pub fn serialize_profiles(profiles: &ProfilesV1) -> Result<Vec<u8>, WriteError> {
    serde_json::to_vec_pretty(profiles).map_err(|source| WriteError::Serialize {
        what: "ProfilesV1",
        source,
    })
}

/// `bytes` read as `profiles.json` is read, without a disk ([`parse_settings`]'s rule).
pub fn parse_profiles(bytes: &[u8]) -> Result<ProfilesV1, FallbackReason> {
    migrate::parse_document(bytes, PROFILES_SCHEMA_VERSION, PROFILES_MIGRATIONS)
}

/// Reads `pins.json` from `path`, applying the same §5.4 fallback chain the
/// other four files get. A missing file is [`ReadReport::NotFound`] and is the
/// ordinary case — a machine where nobody has pinned anything yet — while a
/// damaged one falls back to *an empty table*, which is a menu with no PINNED
/// section rather than a window that will not start. The caller is expected to
/// say so out loud and to leave the damaged file alone until the user acts.
pub fn read_pins(path: &Path) -> (PinsV1, ReadReport) {
    read_pins_keeping(path, Keeping::Now)
}

/// [`read_pins`], with the keeping of a refused file the caller's to choose
/// ([`Keeping`]).
pub fn read_pins_keeping(path: &Path, keeping: Keeping) -> (PinsV1, ReadReport) {
    migrate::read_with_fallback(path, PINS_SCHEMA_VERSION, PINS_MIGRATIONS, keeping)
}

/// [`read_pins_keeping`], also returning the bytes the read had in hand
/// ([`DocumentBytes`]).
pub fn read_pins_keeping_bytes(
    path: &Path,
    keeping: Keeping,
) -> (PinsV1, ReadReport, DocumentBytes) {
    migrate::read_with_fallback_bytes(path, PINS_SCHEMA_VERSION, PINS_MIGRATIONS, keeping)
}

/// Serializes `pins` and writes it to `path` via [`atomic_write`], and answers
/// the bytes that landed. Pretty-printed for [`write_settings_atomic`]'s reason: this is a short file
/// of paths, and the shortest one there is any point opening by hand.
pub fn write_pins_atomic(path: &Path, pins: &PinsV1) -> Result<Arc<[u8]>, WriteError> {
    let bytes = serialize_pins(pins)?;
    atomic_write(path, &bytes)?;
    Ok(bytes.into())
}

/// `pins` as the bytes [`write_pins_atomic`] writes, without touching a disk.
pub fn serialize_pins(pins: &PinsV1) -> Result<Vec<u8>, WriteError> {
    serde_json::to_vec_pretty(pins).map_err(|source| WriteError::Serialize {
        what: "PinsV1",
        source,
    })
}

/// `bytes` read as `pins.json` is read, without a disk ([`parse_settings`]'s rule).
pub fn parse_pins(bytes: &[u8]) -> Result<PinsV1, FallbackReason> {
    migrate::parse_document(bytes, PINS_SCHEMA_VERSION, PINS_MIGRATIONS)
}

/// Reads `update-check.json` from `path`, on the same §5.4 fallback chain as the
/// rest. A missing file is [`ReadReport::NotFound`] and is what every machine
/// reads before the first check; a damaged one falls back to the default, whose
/// `checked_at_ms` of zero means *ask now*. Both are the same outcome — one
/// question to the releases page — which is why neither is worth telling anybody
/// about.
pub fn read_update_check(path: &Path) -> (UpdateCheckV1, ReadReport) {
    read_update_check_keeping(path, Keeping::Now)
}

/// [`read_update_check`], with the keeping of a refused file the caller's to
/// choose ([`Keeping`]).
pub fn read_update_check_keeping(path: &Path, keeping: Keeping) -> (UpdateCheckV1, ReadReport) {
    migrate::read_with_fallback(
        path,
        UPDATE_CHECK_SCHEMA_VERSION,
        UPDATE_CHECK_MIGRATIONS,
        keeping,
    )
}

/// Serializes `state` and writes it to `path` via [`atomic_write`].
///
/// Atomic for the reason every other document here is: two windows can reach
/// this at once, and a half-written stamp read by the second one is a check that
/// either never happens again or happens every launch.
pub fn write_update_check_atomic(path: &Path, state: &UpdateCheckV1) -> Result<(), WriteError> {
    let bytes = serde_json::to_vec_pretty(state).map_err(|source| WriteError::Serialize {
        what: "UpdateCheckV1",
        source,
    })?;
    atomic_write(path, &bytes)
}

/// Reads `release-keys.json` from `path`, on the same §5.4 fallback chain as the rest (0.4.10
/// plan row 102). A missing file is [`ReadReport::NotFound`] and is what every machine reads until
/// a release retires a key; a damaged one falls back to the default, which remembers nothing
/// retired, and is kept beside itself.
pub fn read_release_keys(path: &Path) -> (ReleaseKeysV1, ReadReport) {
    read_release_keys_keeping(path, Keeping::Now)
}

/// [`read_release_keys`], with the keeping of a refused file the caller's to choose ([`Keeping`]).
///
/// **A refused file still names what it retired** (0.4.10 plan row 102 part 1b; 1a review P2-3):
/// the `retired` array is frozen across the document's versions, so when the read is refused —
/// a newer build's version above all, which a downgrade finds — the returned default carries the
/// ids the refused bytes list there (`release_keys::retired_in`) rather than forgetting them.
/// Every other field is the default, as for any refused read.
pub fn read_release_keys_keeping(path: &Path, keeping: Keeping) -> (ReleaseKeysV1, ReadReport) {
    let (mut keys, report, bytes): (ReleaseKeysV1, _, _) = migrate::read_with_fallback_bytes(
        path,
        RELEASE_KEYS_SCHEMA_VERSION,
        RELEASE_KEYS_MIGRATIONS,
        keeping,
    );
    if let DocumentBytes::Refused { bytes } = bytes {
        keys.retired = release_keys::retired_in(&bytes);
    }
    (keys, report)
}

/// Serializes `keys` and writes it to `path` via [`atomic_write`]: a half-written list read by
/// the next start would forget a retire.
pub fn write_release_keys_atomic(path: &Path, keys: &ReleaseKeysV1) -> Result<(), WriteError> {
    let bytes = serde_json::to_vec_pretty(keys).map_err(|source| WriteError::Serialize {
        what: "ReleaseKeysV1",
        source,
    })?;
    atomic_write(path, &bytes)
}

/// Reads `grants.json` from `path`, on the same §5.4 fallback chain as the rest (0.5.0
/// T-05-CARD). A missing file is [`ReadReport::NotFound`] and is what every machine reads until a
/// person first answers *Always allow*; a refused one — damaged, from a newer build, or holding a
/// row of a kind this build does not know — falls back to no grant at all, so every card is asked
/// again, and is kept beside itself.
pub fn read_grants(path: &Path) -> (GrantsV1, ReadReport) {
    let (grants, report, _) = read_grants_keeping_bytes(path, Keeping::Now);
    (grants, report)
}

/// [`read_grants`], with the keeping of a refused file the caller's to choose ([`Keeping`]), also
/// returning the bytes the read had in hand ([`DocumentBytes`]).
pub fn read_grants_keeping_bytes(
    path: &Path,
    keeping: Keeping,
) -> (GrantsV1, ReadReport, DocumentBytes) {
    migrate::read_with_fallback_bytes(path, GRANTS_SCHEMA_VERSION, GRANTS_MIGRATIONS, keeping)
}

/// Serializes `grants` and writes it to `path` via [`atomic_write`], and answers the bytes that
/// landed: a half-written file read by the next start would lose every grant in it.
pub fn write_grants_atomic(path: &Path, grants: &GrantsV1) -> Result<Arc<[u8]>, WriteError> {
    let bytes = serialize_grants(grants)?;
    atomic_write(path, &bytes)?;
    Ok(bytes.into())
}

/// `grants` as the bytes [`write_grants_atomic`] writes, without touching a disk.
pub fn serialize_grants(grants: &GrantsV1) -> Result<Vec<u8>, WriteError> {
    serde_json::to_vec_pretty(grants).map_err(|source| WriteError::Serialize {
        what: "GrantsV1",
        source,
    })
}

/// `bytes` read as `grants.json` is read, without a disk ([`parse_settings`]'s rule).
pub fn parse_grants(bytes: &[u8]) -> Result<GrantsV1, FallbackReason> {
    migrate::parse_document(bytes, GRANTS_SCHEMA_VERSION, GRANTS_MIGRATIONS)
}

/// The document as bytes, without touching a disk.
///
/// **Split out of [`write_session_atomic`] because the two halves belong to two threads.**
/// Deciding what the session *is* reads the whole window tree and has to happen where that tree
/// lives; putting the bytes on a disk is an `fsync` under a `%APPDATA%` that may be redirected
/// onto a network share or a cloud-sync folder, and has no business on the thread a message pump
/// runs on. `bt-app`'s `SessionStore` calls this one on the window thread and hands the result to
/// its writer.
///
/// Pretty-printed, same rationale as [`write_settings_atomic`].
pub fn serialize_session(session: &SessionV1) -> Result<Vec<u8>, WriteError> {
    serde_json::to_vec_pretty(session).map_err(|source| WriteError::Serialize {
        what: "SessionV1",
        source,
    })
}

/// Serializes `session` and writes it to `path` via [`atomic_write`].
pub fn write_session_atomic(path: &Path, session: &SessionV1) -> Result<(), WriteError> {
    atomic_write(path, &serialize_session(session)?)
}
