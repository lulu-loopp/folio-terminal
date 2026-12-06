//! **One web environment per open browser profile** (0.5.0 ticket 6, contract C4;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md`, BMI, §2, §3, §9).
//!
//! Until 0.5.0 the process had one WebView2 environment, held in one slot. A
//! *browser profile* — its own cookies, cache, storage and sign-ins — is now the
//! unit of isolation, and each open profile has an environment of its own over a
//! folder of its own, each its own browser process tree: one environment per
//! profile, never WebView2's several profiles inside one environment, because a
//! debugging port belongs to the browser process and would reach every profile
//! that process holds (BMI §2).
//!
//! This module is the portable half: the rules, written once and testable on
//! every platform with stand-ins for the engine. The Windows arm keeps one
//! [`EnvironmentMap`] on the window thread for `ICoreWebView2Environment`; the
//! other arms keep none, and refuse a profile that is not Folio's own until their
//! own ticket (macOS: ticket 14).
//!
//! What lives here:
//!
//! - [`BrowserProfile`] and [`EnvironmentRequest`]: which profile, over which
//!   folder, with or without a debugging endpoint — the options fixed per folder;
//! - [`EnvironmentMap`]: the map from profile to [`EnvironmentSlot`], with **one
//!   current, adoptable request per key** and no two native calls overlapping
//!   (the slot's own rule), each entry's lifetime so that a late callback of an
//!   earlier entry is never adopted by a later one, a crash or a runtime update
//!   invalidating an environment **once per lifetime** however many panes report
//!   it, the panes on each environment, the folder no two keys share, and the cap
//!   on Blank environments, by count, refusing at admission (BMI §2);
//! - the overrides from outside Folio (BMI §3): the seven environment variables
//!   Folio removes once at its process entry, and the registry's policy values it
//!   reads and does not change, with the refusals the owner's packet Q4 assumes;
//! - the Blank pane's cleanup record and the next start's sweep through those
//!   records only (BMI §3, *After Folio's own crash*).
//!
//! The debugging endpoint's own rules — the port file, the check, the download
//! rule of Folio's own CDP connection — are [`crate::devtools_endpoint`]'s.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::{EnvironmentAnswer, EnvironmentAsk, EnvironmentSlot};

// ── The unit ────────────────────────────────────────────────────────────────

/// **A browser profile**: the unit a web environment is made for (BMI §2).
///
/// The word is "browser profile" everywhere, because Folio already has
/// *profiles* — the shells of `profiles.json`.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum BrowserProfile {
    /// Folio's own: today's folder, the previews and the person's own web panes.
    Own,
    /// A Blank profile: a folder of its own per pane, deleted when its pane
    /// closes. The id names the pane's folder.
    Blank(String),
    /// A named profile the person signed into, kept until the person deletes it.
    Named(String),
}

impl BrowserProfile {
    /// Whether this is a Blank profile.
    #[must_use]
    pub const fn is_blank(&self) -> bool {
        matches!(self, Self::Blank(_))
    }
}

impl fmt::Display for BrowserProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Own => f.write_str("Folio's own browser profile"),
            Self::Blank(id) => write!(f, "the Blank browser profile {id}"),
            Self::Named(id) => write!(f, "the browser profile {id}"),
        }
    }
}

/// **The one browser argument an environment with an endpoint is created with,
/// and nothing else is added** (BMI §3, *The options are fixed per folder*).
///
/// Port `0` asks Chromium for a free port of its own (spike S-1). Folio never
/// passes `--remote-allow-origins`, which is what keeps a WebSocket that carries
/// an `Origin` refused (BMI §7).
pub const ENDPOINT_BROWSER_ARGUMENT: &str = "--remote-debugging-port=0";

/// **At most this many Blank environments exist at once**, counted across every
/// window and every agent (BMI §2; the owner's packet Q5's default, measured
/// before release; `2` if that measurement fails). One being created and one
/// closing whose browser has not exited both count.
pub const BLANK_ENVIRONMENT_CAP: usize = 4;

// ── A folder's identity ────────────────────────────────────────────────────

/// **A folder, named so that two spellings of one folder are one key** (Codex
/// review of the branch, item 4): absolute, its separators one kind, its verbatim
/// prefix (`\\?\`, `\\?\UNC\`) dropped, `.` and `..` resolved, each
/// component's trailing dots and spaces dropped and its case folded — as Windows
/// resolves a path before it reaches a file system that ignores case. Two keys
/// **overlap** when they are equal or one is inside the other: a profile's folder
/// is its own only when no other profile's is the same, inside it, or around it.
///
/// It reads nothing from the disk: a junction or a short (8.3) name of another
/// folder is not seen through here. That is why a Blank folder is **reserved
/// fresh** by its keeper (created where nothing was, before its environment is
/// asked for; see `blank_keeper`): a folder that did not exist cannot already be
/// another environment's under any name.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FolderKey(Vec<String>);

impl FolderKey {
    /// The key of `folder`.
    ///
    /// # Errors
    ///
    /// A folder that is not Unicode, not absolute, or climbs above its root.
    pub fn of(folder: &Path) -> Result<Self, String> {
        let text = folder
            .to_str()
            .ok_or_else(|| format!("{} is not a Unicode path", folder.display()))?
            .replace('/', "\\");
        let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            rest.to_owned()
        } else {
            text
        };
        let bytes = text.as_bytes();
        let (root, rest) = if let Some(unc) = text.strip_prefix(r"\\") {
            let mut parts = unc.splitn(3, '\\');
            match (parts.next(), parts.next()) {
                (Some(server), Some(share)) if !server.is_empty() && !share.is_empty() => (
                    format!(r"\\{server}\{share}"),
                    parts.next().unwrap_or_default(),
                ),
                _ => return Err(format!("{} names no share", folder.display())),
            }
        } else if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            (text[..2].to_owned(), &text[3..])
        } else if let (Some(rest), false) = (text.strip_prefix('\\'), cfg!(windows)) {
            // Rooted where a root is a slash; on Windows a slash with no drive is
            // relative to the current drive, so it is not absolute there.
            (String::new(), rest)
        } else {
            return Err(format!("{} is not an absolute folder", folder.display()));
        };
        let mut parts = vec![root.to_lowercase()];
        for part in rest.split('\\') {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.len() == 1 {
                        return Err(format!("{} climbs above its root", folder.display()));
                    }
                    parts.pop();
                }
                part => {
                    let trimmed = part.trim_end_matches(['.', ' ']);
                    if trimmed.is_empty() {
                        return Err(format!("{} has a name of dots", folder.display()));
                    }
                    parts.push(trimmed.to_lowercase());
                }
            }
        }
        Ok(Self(parts))
    }

    /// Whether the two keys are one folder, or one is inside the other.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0) || other.0.starts_with(&self.0)
    }
}

/// **Whether `id` may name a Blank profile**: one plain name of ASCII letters,
/// digits, `-` and `_`, at most 64 — so its folder and its record are always
/// exactly `<root>\<id>` and `<root>\<id>.record`, and no id names another's.
#[must_use]
pub fn is_blank_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// **What a page asks an environment for**: the profile, its folder, whether it
/// carries a debugging endpoint, and — for a Blank profile — where its cleanup
/// record is written before anything is created.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnvironmentRequest {
    profile: BrowserProfile,
    folder: PathBuf,
    endpoint: bool,
    record: Option<PathBuf>,
    store: Option<String>,
}

impl EnvironmentRequest {
    /// Folio's own profile over `folder`: no endpoint, no record — as every page
    /// was before 0.5.0.
    #[must_use]
    pub const fn own(folder: PathBuf) -> Self {
        Self {
            profile: BrowserProfile::Own,
            folder,
            endpoint: false,
            record: None,
            store: None,
        }
    }

    /// A Blank profile `id` under the Blank `root`, with a debugging endpoint when
    /// `endpoint` (an agent opened the pane; Q34). Its folder is `<root>\<id>` and
    /// its cleanup record `<root>\<id>.record`, always (Codex review of the branch,
    /// item 4): a caller names the root and the id, never the folder or the record.
    ///
    /// # Errors
    ///
    /// An id that is not a plain name ([`is_blank_id`]) or a root that is not an
    /// absolute folder.
    pub fn blank(root: &Path, id: &str, endpoint: bool) -> Result<Self, String> {
        if !is_blank_id(id) {
            return Err(format!("{id:?} cannot name a Blank browser profile"));
        }
        FolderKey::of(root)?;
        Ok(Self {
            profile: BrowserProfile::Blank(id.to_owned()),
            folder: root.join(id),
            endpoint,
            record: Some(blank_record_path(root, id)),
            store: None,
        })
    }

    /// A named profile `id` over `folder`. A named profile has no endpoint in
    /// 0.5.0 (Q34), so none can be asked for.
    #[must_use]
    pub const fn named(id: String, folder: PathBuf) -> Self {
        Self {
            profile: BrowserProfile::Named(id),
            folder,
            endpoint: false,
            record: None,
            store: None,
        }
    }

    /// **A named profile `id` on the WebKit store `store`** (macOS, 0.5.0
    /// T-05-BROWSER-PROFILES-MACOS): the store is the profile's, its identifier kept in the
    /// profile's record; `rules` is the folder the page's compiled resource rules are cached
    /// in — Folio's own web folder, since a rule list is not browsing data. No endpoint (Q34).
    #[must_use]
    pub const fn named_store(id: String, store: String, rules: PathBuf) -> Self {
        Self {
            profile: BrowserProfile::Named(id),
            folder: rules,
            endpoint: false,
            record: None,
            store: Some(store),
        }
    }

    /// **A Blank profile `id` on a fresh WebKit store `store`** (macOS): its cleanup record is
    /// `<root>/<id>.record`, written before the store is first made; `rules` as
    /// [`Self::named_store`]. No endpoint on this platform (Q34).
    ///
    /// # Errors
    ///
    /// An id that is not a plain name ([`is_blank_id`]).
    pub fn blank_store(
        root: &Path,
        id: &str,
        store: String,
        rules: PathBuf,
    ) -> Result<Self, String> {
        if !is_blank_id(id) {
            return Err(format!("{id:?} cannot name a Blank browser profile"));
        }
        Ok(Self {
            profile: BrowserProfile::Blank(id.to_owned()),
            folder: rules,
            endpoint: false,
            record: Some(blank_record_path(root, id)),
            store: Some(store),
        })
    }

    /// The WebKit store the profile's pages open on (macOS), if this request names one.
    #[must_use]
    pub fn store(&self) -> Option<&str> {
        self.store.as_deref()
    }

    /// The profile.
    #[must_use]
    pub const fn profile(&self) -> &BrowserProfile {
        &self.profile
    }

    /// The user data folder Folio passes.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Whether the environment is created with [`ENDPOINT_BROWSER_ARGUMENT`].
    #[must_use]
    pub const fn endpoint(&self) -> bool {
        self.endpoint
    }

    /// Where a Blank profile's cleanup record lives.
    #[must_use]
    pub fn record(&self) -> Option<&Path> {
        self.record.as_deref()
    }

    /// The browser arguments this request's environment is created with: exactly
    /// [`ENDPOINT_BROWSER_ARGUMENT`] with an endpoint, none without.
    #[must_use]
    pub const fn browser_arguments(&self) -> Option<&'static str> {
        if self.endpoint {
            Some(ENDPOINT_BROWSER_ARGUMENT)
        } else {
            None
        }
    }
}

// ── Refusals ────────────────────────────────────────────────────────────────

/// **Why an environment was not created** — each with its reason, said to the
/// asker rather than dropped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnvironmentRefusal {
    /// The same profile asked for with other options or another folder: two
    /// environments over one folder must have equal options (`0x8007139F`).
    OptionsDiffer(BrowserProfile),
    /// The folder cannot be named as one folder: not absolute, not Unicode, or
    /// climbing above its root.
    FolderUnnamed(String),
    /// Another profile's environment already uses this folder, one inside it or one
    /// around it, under whatever spelling ([`FolderKey`]): each profile has a folder
    /// of its own, and a Blank folder is deleted with its pane.
    FolderInUse {
        /// The profile that holds it.
        holder: BrowserProfile,
    },
    /// The cap on Blank environments is reached (BMI §2): nobody else's pane is
    /// closed for this one.
    CapReached {
        /// How many Blank environments exist (being created and closing ones
        /// included).
        count: usize,
        /// The cap.
        limit: usize,
    },
    /// The profile's environment is closing: its browser has not exited yet.
    Closing(BrowserProfile),
    /// A policy on this machine defeats what this profile depends on (Q4).
    Policy(PolicyRefusal),
    /// Folio's process entry did not remove the WebView2 override variables, so
    /// no environment may be created ([`WEBVIEW2_OVERRIDE_VARIABLES`]).
    OverridesNotCleared,
    /// This platform's arm does not host this profile yet.
    NotOnThisPlatform(BrowserProfile),
    /// **The profile's store was removed by this process** (macOS, 0.5.0
    /// T-05-BROWSER-PROFILES-MACOS): WebKit would make a new, empty store under the
    /// same identifier, so a removed one is never opened again.
    StoreRemoved(BrowserProfile),
}

impl fmt::Display for EnvironmentRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OptionsDiffer(profile) => write!(
                f,
                "{profile} is already open with other options or another folder"
            ),
            Self::FolderUnnamed(why) => write!(f, "the browser's data folder: {why}"),
            Self::FolderInUse { holder } => write!(
                f,
                "this folder, or one inside or around it, is already the user data folder of \
                 {holder}"
            ),
            Self::CapReached { count, limit } => write!(
                f,
                "{count} Blank browsers are open and the limit is {limit}: close one of your own \
                 Blank browser panes to open another"
            ),
            Self::Closing(profile) => {
                write!(f, "{profile} is closing and its browser has not exited yet")
            }
            Self::Policy(refusal) => refusal.fmt(f),
            Self::OverridesNotCleared => f.write_str(
                "the WebView2 override variables were not removed at Folio's start, so no \
                 browser environment is created",
            ),
            Self::NotOnThisPlatform(profile) => {
                write!(f, "{profile} is not available on this platform yet")
            }
            Self::StoreRemoved(profile) => {
                write!(
                    f,
                    "{profile}'s data store was removed and is not opened again"
                )
            }
        }
    }
}

/// **Why an environment may not be removed** (BMI §4, the named profile's
/// removal; the rule is the same on both platforms).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemovalRefusal {
    /// A pane still uses it.
    InUse {
        /// How many panes.
        panes: usize,
    },
    /// Its browser has not exited yet, or a controller asked for on it may still
    /// start one.
    BrowserRunning,
    /// Folio's own profile is never removed.
    FolioOwn,
}

impl fmt::Display for RemovalRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse { panes } => write!(f, "the profile is in use by {panes} pane(s)"),
            Self::BrowserRunning => f.write_str("the profile's browser has not exited yet"),
            Self::FolioOwn => f.write_str("Folio's own browser profile is not removed"),
        }
    }
}

// ── The map ─────────────────────────────────────────────────────────────────

/// **Where one profile's environment is in its life** (BMI §3, *One owner per
/// environment*).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvironmentLife {
    /// Asked for; no environment yet.
    Creating,
    /// The environment exists.
    Live,
    /// Closing: no tool reply names its endpoint, and its browser is being ended.
    Closing,
    /// Its browser has exited (or a creation failed and left no browser).
    Exited,
}

/// **One native creation call**: the profile, the entry's lifetime it was made
/// under, and the slot's ticket. A completion is adopted only when both the entry
/// and the ticket are still current (Codex finding 1: a fresh entry restarts its
/// slot's tickets, so the ticket alone could match).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnvironmentTicket {
    /// The profile asked for.
    pub profile: BrowserProfile,
    /// The entry's lifetime: a new one for every entry inserted.
    pub entry: u64,
    /// The slot's ticket inside that entry.
    pub ticket: u64,
}

/// What [`EnvironmentMap::ask`] and [`EnvironmentMap::warm`] tell their caller to
/// do — outside the map's borrow, as the slot's own answers are.
pub enum MapAsk {
    /// The environment is here: answer now, with `None`.
    Answer(EnvironmentAnswer),
    /// Joined the request in flight.
    Joined,
    /// Waits for the creation owed once an earlier call completes.
    AfterOutstanding,
    /// Make the native creation call for this ticket.
    Create(EnvironmentTicket),
    /// The warm-up's only: somebody asked already.
    AlreadyAsked,
}

/// What a completion did, for the caller to carry out outside the borrow.
pub struct MapArrival {
    /// Everybody who waited, to be answered with `error`.
    pub waiting: Vec<EnvironmentAnswer>,
    /// `None` when the environment came up.
    pub error: Option<String>,
    /// The environment's lifetime, when this completion made one.
    pub lifetime: Option<u64>,
    /// A creation now owed to answers carried past an earlier call.
    pub retry: Option<EnvironmentTicket>,
}

/// What [`EnvironmentMap::invalidate`] did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Invalidated {
    /// This report was the first for that lifetime: the environment is forgotten
    /// and the next ask makes a new one.
    Forgotten,
    /// This report was the first, and the profile is Blank: it is not made again
    /// in place, it closes (its browser and folder go, BMI §2).
    Closing,
    /// Another pane already reported it, or the lifetime was replaced: nothing.
    Already,
}

/// What a pane leaving an environment leaves behind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PaneLeft {
    /// Other panes are still on it.
    Others(usize),
    /// It was the last pane on a Blank environment: the environment's own close
    /// starts (BMI §3).
    LastOfBlank,
    /// It was the last pane on Folio's own or a named environment, which stays.
    LastOfKept,
    /// The environment was not this lifetime any more.
    Stale,
}

struct Entry<E> {
    /// This entry's lifetime: erased and inserted again is a new one.
    id: u64,
    request: EnvironmentRequest,
    /// Its folder's key, which no other entry's may overlap.
    key: FolderKey,
    slot: EnvironmentSlot<E>,
    /// The current environment's lifetime, once it exists.
    lifetime: Option<u64>,
    /// The runtime-update generation the current environment was made in.
    made_in: u64,
    life: EnvironmentLife,
    panes: usize,
    /// Controller creations asked for on this entry and not answered yet: each may
    /// still start a browser.
    controllers: usize,
    /// A controller was made on this entry, so a browser was started.
    browser_started: bool,
    /// **The environment lifetimes whose browser runs**: a controller was made on
    /// that environment, and the owner has not heard its `BrowserProcessExited`
    /// (Codex second review of the branch, item 7) — an environment invalidated
    /// while its browser runs stays here until that browser's own exit.
    running: std::collections::BTreeSet<u64>,
    /// An environment was adopted on this entry: what the entry's close may have
    /// to wait for is told by its controllers from then on, whether or not the
    /// environment is still the current one (Codex second review, item 6).
    adopted: bool,
}

/// **The process's environments, one per open browser profile** — the map the
/// Windows arm keeps on the window thread (BMI §3, *The slot becomes a map*).
pub struct EnvironmentMap<E> {
    entries: BTreeMap<BrowserProfile, Entry<E>>,
    /// The next entry and environment lifetime: one counter, so neither is ever
    /// reused.
    next: u64,
    cap: usize,
    /// What erased entries' epochs came to, per profile, and how many times
    /// everything was let go of: so a profile's epoch never comes back to a value it
    /// had, through an entry made again after one was erased.
    retired: BTreeMap<BrowserProfile, u64>,
    released: u64,
    /// How many runtime updates have been taken up: an environment made before the
    /// last one is on the runtime it replaced.
    update_generation: u64,
}

impl<E: Clone> Default for EnvironmentMap<E> {
    fn default() -> Self {
        Self::new(BLANK_ENVIRONMENT_CAP)
    }
}

impl<E: Clone> EnvironmentMap<E> {
    /// An empty map whose Blank environments are capped at `cap`.
    #[must_use]
    pub const fn new(cap: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            next: 1,
            cap,
            retired: BTreeMap::new(),
            released: 0,
            update_generation: 0,
        }
    }

    /// An entry leaves: its epoch, and one more for its leaving, is kept.
    fn retire(&mut self, profile: &BrowserProfile, entry: &Entry<E>) {
        *self.retired.entry(profile.clone()).or_default() += entry.slot.epoch() + 1;
    }

    fn mint(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// **Whether `request` may have an environment**: the admission every ask
    /// passes, before anything is asked of the slot.
    ///
    /// # Errors
    ///
    /// The refusal, with its reason.
    pub fn admit(&self, request: &EnvironmentRequest) -> Result<(), EnvironmentRefusal> {
        self.admitted_key(request).map(|_| ())
    }

    /// The admission, answering the folder's key.
    fn admitted_key(&self, request: &EnvironmentRequest) -> Result<FolderKey, EnvironmentRefusal> {
        let profile = request.profile();
        let key = FolderKey::of(request.folder()).map_err(EnvironmentRefusal::FolderUnnamed)?;
        if let Some(entry) = self.entries.get(profile) {
            if entry.request != *request {
                return Err(EnvironmentRefusal::OptionsDiffer(profile.clone()));
            }
            if matches!(
                entry.life,
                EnvironmentLife::Closing | EnvironmentLife::Exited
            ) {
                return Err(EnvironmentRefusal::Closing(profile.clone()));
            }
            return Ok(key);
        }
        if let Some((holder, _)) = self
            .entries
            .iter()
            .find(|(_, entry)| entry.key.overlaps(&key))
        {
            return Err(EnvironmentRefusal::FolderInUse {
                holder: holder.clone(),
            });
        }
        let count = self.blank_count();
        if profile.is_blank() && count >= self.cap {
            return Err(EnvironmentRefusal::CapReached {
                count,
                limit: self.cap,
            });
        }
        Ok(key)
    }

    fn entry_for(&mut self, request: &EnvironmentRequest, key: FolderKey) -> &mut Entry<E> {
        if !self.entries.contains_key(request.profile()) {
            let id = self.mint();
            self.entries.insert(
                request.profile().clone(),
                Entry {
                    id,
                    request: request.clone(),
                    key,
                    slot: EnvironmentSlot::new(),
                    lifetime: None,
                    made_in: 0,
                    life: EnvironmentLife::Creating,
                    panes: 0,
                    controllers: 0,
                    browser_started: false,
                    running: std::collections::BTreeSet::new(),
                    adopted: false,
                },
            );
        }
        self.entries
            .get_mut(request.profile())
            .expect("inserted above")
    }

    fn mapped(profile: &BrowserProfile, entry: u64, asked: EnvironmentAsk) -> MapAsk {
        match asked {
            EnvironmentAsk::Answer(answer) => MapAsk::Answer(answer),
            EnvironmentAsk::Joined => MapAsk::Joined,
            EnvironmentAsk::AfterOutstanding => MapAsk::AfterOutstanding,
            EnvironmentAsk::AlreadyAsked => MapAsk::AlreadyAsked,
            EnvironmentAsk::Create(ticket) => MapAsk::Create(EnvironmentTicket {
                profile: profile.clone(),
                entry,
                ticket,
            }),
        }
    }

    /// **A page's ask** for `request`'s environment: admitted, then answered on
    /// the spot, joined to the request in flight, held behind an outstanding
    /// call, or a new call.
    ///
    /// # Errors
    ///
    /// The admission's refusal; `answer` is dropped unanswered, because the caller
    /// reports the refusal through its own return.
    pub fn ask(
        &mut self,
        request: &EnvironmentRequest,
        answer: EnvironmentAnswer,
    ) -> Result<MapAsk, EnvironmentRefusal> {
        let key = self.admitted_key(request)?;
        let entry = self.entry_for(request, key);
        let id = entry.id;
        let asked = entry.slot.ask(answer);
        Ok(Self::mapped(request.profile(), id, asked))
    }

    /// **The warm-up's ask** — Folio's own profile only, and only when nobody has
    /// asked (the slot's rule).
    ///
    /// # Errors
    ///
    /// As [`Self::ask`].
    pub fn warm(
        &mut self,
        request: &EnvironmentRequest,
        answer: EnvironmentAnswer,
    ) -> Result<MapAsk, EnvironmentRefusal> {
        let key = self.admitted_key(request)?;
        let entry = self.entry_for(request, key);
        let id = entry.id;
        let asked = entry.slot.warm(answer);
        Ok(Self::mapped(request.profile(), id, asked))
    }

    /// **A creation call completed.** A completion for an entry that was erased
    /// and inserted again, or for a ticket the slot forgot, answers nobody and is
    /// not adopted.
    pub fn arrived(&mut self, ticket: &EnvironmentTicket, result: Result<E, String>) -> MapArrival {
        let fresh = self.next;
        let generation = self.update_generation;
        let Some(entry) = self
            .entries
            .get_mut(&ticket.profile)
            .filter(|entry| entry.id == ticket.entry)
        else {
            return MapArrival {
                waiting: Vec::new(),
                error: None,
                lifetime: None,
                retry: None,
            };
        };
        let succeeded = result.is_ok();
        let before = entry.slot.epoch();
        let (waiting, error) = entry.slot.arrived(ticket.ticket, result);
        let adopted = succeeded && entry.slot.epoch() != before;
        let retry = entry.slot.take_retry().map(|next| EnvironmentTicket {
            profile: ticket.profile.clone(),
            entry: entry.id,
            ticket: next,
        });
        if adopted && entry.request.profile().is_blank() && entry.life == EnvironmentLife::Closing {
            // **Closed before it arrived** — its asker went before any pane was on it. The
            // environment alone started no browser (spike S-1), so there is nothing to wait
            // for: it is let go of, the entry owes only its folder's cleanup, and whoever
            // still waited hears that it closed.
            entry.slot.forget();
            entry.life = EnvironmentLife::Exited;
            return MapArrival {
                waiting,
                error: Some(EnvironmentRefusal::Closing(ticket.profile.clone()).to_string()),
                lifetime: None,
                retry: None,
            };
        }
        let lifetime = if adopted {
            entry.lifetime = Some(fresh);
            entry.made_in = generation;
            entry.life = EnvironmentLife::Live;
            entry.adopted = true;
            Some(fresh)
        } else {
            if error.is_some() && entry.request.profile().is_blank() {
                // A failed creation leaves no browser: the environment alone starts none
                // (spike S-1). The entry stays, owing its folder's cleanup, until erased.
                entry.life = EnvironmentLife::Exited;
            }
            None
        };
        if adopted {
            self.next += 1;
        }
        MapArrival {
            waiting,
            error,
            lifetime,
            retry,
        }
    }

    /// **The creation call failed where it stood** — the slot's rule, per key.
    pub fn refused(&mut self, ticket: &EnvironmentTicket) -> bool {
        let Some(entry) = self
            .entries
            .get_mut(&ticket.profile)
            .filter(|entry| entry.id == ticket.entry)
        else {
            return false;
        };
        let reported = entry.slot.refused(ticket.ticket);
        if reported && entry.request.profile().is_blank() && entry.lifetime.is_none() {
            entry.life = EnvironmentLife::Exited;
        }
        reported
    }

    /// The environment of `profile` and its lifetime, when it is here.
    #[must_use]
    pub fn environment(&self, profile: &BrowserProfile) -> Option<(E, u64)> {
        let entry = self.entries.get(profile)?;
        Some((entry.slot.environment()?, entry.lifetime?))
    }

    /// The request `profile`'s entry was made for.
    #[must_use]
    pub fn request(&self, profile: &BrowserProfile) -> Option<&EnvironmentRequest> {
        self.entries.get(profile).map(|entry| &entry.request)
    }

    /// The entry's lifetime of `profile`, if it has an entry.
    #[must_use]
    pub fn entry_id(&self, profile: &BrowserProfile) -> Option<u64> {
        self.entries.get(profile).map(|entry| entry.id)
    }

    /// Where `profile`'s environment is in its life.
    #[must_use]
    pub fn life(&self, profile: &BrowserProfile) -> Option<EnvironmentLife> {
        self.entries.get(profile).map(|entry| entry.life)
    }

    /// **Which environment `profile` has** (0.4.5 ticket 60): it moves with every
    /// environment that arrives and every one let go of — forgotten, invalidated,
    /// erased with its entry or released with everything — and never comes back to
    /// a value it had, so a holder that recorded it can tell whether the
    /// environment it was made under is still the one the profile has.
    #[must_use]
    pub fn epoch(&self, profile: &BrowserProfile) -> u64 {
        self.released
            + self.retired.get(profile).copied().unwrap_or(0)
            + self
                .entries
                .get(profile)
                .map_or(0, |entry| entry.slot.epoch())
    }

    /// **A crash of one environment, reported by a pane on `lifetime`**: the
    /// environment is invalidated once, whichever pane reports it first; the
    /// others' reports find it already invalidated (BMI §3; Codex finding 2).
    pub fn invalidate(&mut self, profile: &BrowserProfile, lifetime: u64) -> Invalidated {
        let Some(entry) = self.entries.get_mut(profile) else {
            return Invalidated::Already;
        };
        if entry.lifetime != Some(lifetime) {
            return Invalidated::Already;
        }
        entry.lifetime = None;
        entry.slot.forget();
        if profile.is_blank() {
            entry.life = EnvironmentLife::Closing;
            Invalidated::Closing
        } else {
            entry.life = EnvironmentLife::Creating;
            Invalidated::Forgotten
        }
    }

    /// **A runtime update, reported by a pane on `profile`'s environment of
    /// `lifetime`** (Codex review of the branch, item 7): the first report from an
    /// environment made since the last update taken up starts a new update
    /// generation, and **every** environment made before it is invalidated, each
    /// once — whichever was made first, and whichever reported it. A report from an
    /// environment that update already replaced, or one no longer current, does
    /// nothing; an environment made after it, on the new runtime, is left alone.
    pub fn invalidate_for_update(
        &mut self,
        profile: &BrowserProfile,
        lifetime: u64,
    ) -> Vec<(BrowserProfile, Invalidated)> {
        let fresh = self.entries.get(profile).is_some_and(|entry| {
            entry.lifetime == Some(lifetime) && entry.made_in == self.update_generation
        });
        if !fresh {
            return Vec::new();
        }
        self.update_generation += 1;
        let generation = self.update_generation;
        let due: Vec<(BrowserProfile, u64)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.made_in < generation)
            .filter_map(|(profile, entry)| entry.lifetime.map(|current| (profile.clone(), current)))
            .collect();
        due.into_iter()
            .map(|(profile, current)| {
                let invalidated = self.invalidate(&profile, current);
                (profile, invalidated)
            })
            .collect()
    }

    /// **A pane is on `profile`'s environment of `lifetime`.**
    pub fn attach_pane(&mut self, profile: &BrowserProfile, lifetime: u64) -> bool {
        match self.entries.get_mut(profile) {
            Some(entry) if entry.lifetime == Some(lifetime) => {
                entry.panes += 1;
                true
            }
            _ => false,
        }
    }

    /// **A controller creation was asked for on `profile`'s entry `entry_id`**: until
    /// it answers, a browser may still start (Codex review of the branch, item 6).
    pub fn controller_asked(&mut self, profile: &BrowserProfile, entry_id: u64) {
        if let Some(entry) = self
            .entries
            .get_mut(profile)
            .filter(|entry| entry.id == entry_id)
        {
            entry.controllers += 1;
        }
    }

    /// **A controller creation on `profile`'s entry `entry_id` answered**, with a
    /// controller when `made` is the lifetime of the environment it was made on —
    /// which started (or found) that environment's browser. Answers whether the
    /// entry is closing and **no browser can start on it any more**: no controller
    /// was ever made and none is still asked for, so no `BrowserProcessExited`
    /// will ever come, and the caller treats it as exited.
    pub fn controller_answered(
        &mut self,
        profile: &BrowserProfile,
        entry_id: u64,
        made: Option<u64>,
    ) -> bool {
        let Some(entry) = self
            .entries
            .get_mut(profile)
            .filter(|entry| entry.id == entry_id)
        else {
            return false;
        };
        entry.controllers = entry.controllers.saturating_sub(1);
        if let Some(lifetime) = made {
            entry.browser_started = true;
            entry.running.insert(lifetime);
        }
        entry.life == EnvironmentLife::Closing && !Self::may_start_a_browser(entry)
    }

    fn may_start_a_browser(entry: &Entry<E>) -> bool {
        entry.browser_started || entry.controllers > 0
    }

    /// **Whether `profile`'s entry `entry_id` has, or may still get, a browser** —
    /// a controller was made on it, or one is still asked for. A Blank closed while
    /// this is `false` has nothing to wait for (Codex review of the branch, item 6).
    #[must_use]
    pub fn awaits_a_browser(&self, profile: &BrowserProfile, entry_id: u64) -> bool {
        self.entries
            .get(profile)
            .filter(|entry| entry.id == entry_id)
            .is_some_and(Self::may_start_a_browser)
    }

    /// **Whether `profile`'s entry `entry_id`, closed now, has nothing to wait
    /// for**: an environment was adopted on it — so its creation is done and no
    /// arrival will settle it — and no browser started or can still start on it.
    /// Told by the adoption, not by the environment still being cached: one a
    /// runtime update let go of before any controller was asked for is settled the
    /// same (Codex second review of the branch, item 6).
    #[must_use]
    pub fn settled_without_a_browser(&self, profile: &BrowserProfile, entry_id: u64) -> bool {
        self.entries
            .get(profile)
            .filter(|entry| entry.id == entry_id)
            .is_some_and(|entry| entry.adopted && !Self::may_start_a_browser(entry))
    }

    /// **Whether the browser of `profile`'s environment of `lifetime` (entry
    /// `entry_id`) may still run**: a controller made on it and that browser's exit
    /// not heard, or a controller still asked for on the entry, which may start it
    /// yet. While this holds, the owner's exit watch on that environment stays on —
    /// even once the environment is invalidated (Codex second review, item 7).
    #[must_use]
    pub fn may_have_a_browser(
        &self,
        profile: &BrowserProfile,
        entry_id: u64,
        lifetime: u64,
    ) -> bool {
        self.entries
            .get(profile)
            .filter(|entry| entry.id == entry_id)
            .is_some_and(|entry| entry.controllers > 0 || entry.running.contains(&lifetime))
    }

    /// **A pane on `profile`'s environment of `lifetime` has gone.** The last pane
    /// on a Blank environment starts its close; the environment of Folio's own
    /// or a named profile stays for the next page (BMI §3).
    pub fn detach_pane(&mut self, profile: &BrowserProfile, entry_id: u64) -> PaneLeft {
        let Some(entry) = self
            .entries
            .get_mut(profile)
            .filter(|entry| entry.id == entry_id)
        else {
            return PaneLeft::Stale;
        };
        entry.panes = entry.panes.saturating_sub(1);
        if entry.panes > 0 {
            return PaneLeft::Others(entry.panes);
        }
        if profile.is_blank() {
            entry.life = match entry.life {
                EnvironmentLife::Exited => EnvironmentLife::Exited,
                _ => EnvironmentLife::Closing,
            };
            PaneLeft::LastOfBlank
        } else {
            PaneLeft::LastOfKept
        }
    }

    /// **`profile`'s environment starts its close** for a reason other than its
    /// last pane leaving — Folio's own connection to its browser was lost, so the
    /// download rule no longer holds (BMI revision (m)). Answers whether this call
    /// started it: an environment already closing or exited is left as it is.
    pub fn close(&mut self, profile: &BrowserProfile, entry_id: u64) -> bool {
        match self
            .entries
            .get_mut(profile)
            .filter(|entry| entry.id == entry_id)
        {
            Some(entry)
                if !matches!(
                    entry.life,
                    EnvironmentLife::Closing | EnvironmentLife::Exited
                ) =>
            {
                entry.life = EnvironmentLife::Closing;
                true
            }
            _ => false,
        }
    }

    /// **A request in flight for `profile`, let go of** — the creation call that
    /// may never call back while an old browser still holds the folder
    /// (`w0p-evidence.md` §3.4). Only a request: an environment that exists is
    /// invalidated by its lifetime ([`Self::invalidate`]), once. Its waiters are
    /// carried to the next creation, which is made once the forgotten call has
    /// completed (the slot's rule). Answers whether there was one.
    pub fn forget_request(&mut self, profile: &BrowserProfile) -> bool {
        match self.entries.get_mut(profile) {
            Some(entry) if entry.slot.phase() == crate::WebEnvironmentPhase::Requested => {
                entry.slot.forget();
                true
            }
            _ => false,
        }
    }

    /// How many panes are on `profile`'s environment.
    #[must_use]
    pub fn panes(&self, profile: &BrowserProfile) -> usize {
        self.entries.get(profile).map_or(0, |entry| entry.panes)
    }

    /// **`profile`'s browser has exited** — `BrowserProcessExited` on the owner's
    /// own subscription on the environment of `lifetime`, heard for every profile
    /// (Codex review of the branch, item 7), or — with no lifetime — a Blank on
    /// which no browser can start. A Blank environment is done: the event is the
    /// only one that authorises its folder's deletion (BMI §3). Folio's own and a
    /// named profile's environment stays for the next page, that environment's
    /// browser no longer running — which, once none runs, is what lets a named
    /// profile be removed ([`Self::may_remove`]).
    pub fn exited(&mut self, profile: &BrowserProfile, entry_id: u64, lifetime: Option<u64>) {
        if let Some(entry) = self
            .entries
            .get_mut(profile)
            .filter(|entry| entry.id == entry_id)
        {
            match lifetime {
                Some(lifetime) => {
                    entry.running.remove(&lifetime);
                }
                None => entry.running.clear(),
            }
            if profile.is_blank() {
                entry.life = EnvironmentLife::Exited;
                entry.lifetime = None;
                entry.slot.forget();
            }
        }
    }

    /// **`profile`'s entry is gone** — cleaned, or let go of — and its place under
    /// the cap is free. Only the entry of `entry_id`: a later entry of the same
    /// profile is not erased by an earlier one's cleanup.
    pub fn erase(&mut self, profile: &BrowserProfile, entry_id: u64) -> bool {
        match self.entries.remove(profile) {
            Some(entry) if entry.id == entry_id => {
                self.retire(profile, &entry);
                true
            }
            Some(entry) => {
                self.entries.insert(profile.clone(), entry);
                false
            }
            None => false,
        }
    }

    /// **Whether `profile` may be removed now** (BMI §4; the rule both platforms
    /// keep): never while a pane uses it, a browser of it runs — on its current
    /// environment or on one invalidated before that browser exited — or a
    /// controller asked for on it may still start one (Codex second review of the
    /// branch, item 7).
    ///
    /// # Errors
    ///
    /// The refusal, with its reason.
    pub fn may_remove(&self, profile: &BrowserProfile) -> Result<(), RemovalRefusal> {
        if *profile == BrowserProfile::Own {
            return Err(RemovalRefusal::FolioOwn);
        }
        match self.entries.get(profile) {
            None => Ok(()),
            Some(entry) if entry.panes > 0 => Err(RemovalRefusal::InUse { panes: entry.panes }),
            Some(entry) if entry.life == EnvironmentLife::Exited => Ok(()),
            Some(entry)
                if !profile.is_blank() && entry.running.is_empty() && entry.controllers == 0 =>
            {
                Ok(())
            }
            Some(_) => Err(RemovalRefusal::BrowserRunning),
        }
    }

    /// **Retire `profile`'s environment for the profile's removal** (Codex review of
    /// T-05-BROWSER-PROFILES, P1): refused as [`Self::may_remove`] refuses, and otherwise
    /// its entry, if it has one, erased in the same step — its environment let go of and
    /// its place under the cap free — so nothing is left holding the folder that is
    /// about to go. Answers the erased entry's id, for the caller to take its exit
    /// watches off.
    ///
    /// **What this proves is this map's, and only this map's**: a pane of another
    /// process over the same folder is not in it. The caller keeps such a process from
    /// opening the profile at all.
    ///
    /// # Errors
    ///
    /// The refusal, with its reason; nothing is changed.
    pub fn retire_for_removal(
        &mut self,
        profile: &BrowserProfile,
    ) -> Result<Option<u64>, RemovalRefusal> {
        self.may_remove(profile)?;
        let Some(entry) = self.entry_id(profile) else {
            return Ok(None);
        };
        self.erase(profile, entry);
        Ok(Some(entry))
    }

    /// **How many Blank environments count against the cap**: every Blank entry,
    /// being created, live, closing or exited-but-not-cleaned.
    #[must_use]
    pub fn blank_count(&self) -> usize {
        self.entries
            .keys()
            .filter(|profile| profile.is_blank())
            .count()
    }

    /// **Let go of everything** — a probe's teardown, before the thread that made
    /// the environments ends.
    pub fn release_all(&mut self) {
        for (profile, entry) in std::mem::take(&mut self.entries) {
            self.retire(&profile, &entry);
        }
        self.released += 1;
    }

    /// **The folders of every entry but `profile`'s** — what a new Blank's keeper
    /// resolves through the file system before it reserves anything, so a Blank
    /// root reached through a junction inside one of them is refused (Codex second
    /// review of the branch, item 4). Read on the window thread, resolved off it.
    #[must_use]
    pub fn folders_beside(&self, profile: &BrowserProfile) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|(other, _)| *other != profile)
            .map(|(_, entry)| entry.request.folder().to_path_buf())
            .collect()
    }
}

// ── The owner's exit watches ────────────────────────────────────────────────

/// **One exit watch the owner put on an environment**: the profile and entry it
/// reports for, the lifetime of the environment it is on, whether that
/// environment is still the profile's current one, the platform's watch, and the
/// panes on that environment that are told what it hears.
#[derive(Debug)]
pub struct HeldWatch<W, L> {
    /// The profile it reports for.
    pub profile: BrowserProfile,
    /// The map entry it reports for.
    pub entry: u64,
    /// The lifetime of the environment it is on.
    pub lifetime: u64,
    /// The environment was invalidated: the watch stays only until its browser's
    /// exit is heard, or no browser can run on it.
    pub retiring: bool,
    /// The platform's own (on Windows: the environment and the subscription's
    /// token).
    pub watch: W,
    /// **The panes on this environment** (0.5.0 ticket 6b): each is told the
    /// browser's exit and a newer runtime through this watch, never through a
    /// subscription of its own — see [`ExitWatches`].
    pub listeners: Vec<L>,
}

/// **The owner's exit watches** (Codex review of the branch, item 7; second
/// review, item 7): one current watch per profile, on its current environment,
/// and the **retiring** ones — on environments invalidated while their browser
/// may still run — each kept until that browser's own `BrowserProcessExited` is
/// heard, or until the map says no browser can run on it any more. A watch taken
/// off at the invalidation would never hear the exit of the browser that still
/// runs, and the profile would stay "running" — never removable — for good.
///
/// Each watch is named by a number of its own, minted before its subscription is
/// made and carried by it, so an exit is told to the lifetime it was heard on and
/// never clears a later environment's browser.
///
/// **The only subscription on its environment** (0.5.0 ticket 6b). Measured on
/// 2026-12-05, WebView2 runtime 158.0.4370.61: taking **one** `BrowserProcessExited`
/// handler off an environment silences that event for **every** handler on it,
/// those added before and after alike — a pane that took its own handler off in
/// its close left the owner deaf to the browser's exit, and a Blank's folder was
/// never deleted. So the platform puts exactly one handler per environment event
/// on an environment, held by its watch here and taken off only when the
/// environment itself is let go of; a pane is a **listener** of the watch
/// ([`Self::add_pane_listener`], [`Self::drop_pane_listener`]), told what the watch
/// hears ([`Self::pane_listeners`]), and its close touches no subscription.
#[derive(Debug)]
pub struct ExitWatches<W, L = ()> {
    next: u64,
    held: BTreeMap<u64, HeldWatch<W, L>>,
}

impl<W, L> Default for ExitWatches<W, L> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W, L> ExitWatches<W, L> {
    /// None held.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next: 1,
            held: BTreeMap::new(),
        }
    }

    /// The number of the next watch, for its subscription to carry.
    pub fn mint(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// **Hold watch `id`**, on `profile`'s environment of `lifetime` (entry
    /// `entry`), as the profile's current one; a current one it replaces retires.
    pub fn adopt(
        &mut self,
        id: u64,
        profile: &BrowserProfile,
        entry: u64,
        lifetime: u64,
        watch: W,
    ) {
        for held in self.held.values_mut() {
            if held.profile == *profile {
                held.retiring = true;
            }
        }
        self.held.insert(
            id,
            HeldWatch {
                profile: profile.clone(),
                entry,
                lifetime,
                retiring: false,
                watch,
                listeners: Vec::new(),
            },
        );
    }

    /// **A pane joins the watch on `profile`'s environment of `lifetime`** (entry
    /// `entry`), current or retiring: answers that watch's number, or `None` when no
    /// watch is held on that environment.
    pub fn add_pane_listener(
        &mut self,
        profile: &BrowserProfile,
        entry: u64,
        lifetime: u64,
        listener: L,
    ) -> Option<u64> {
        let (id, held) = self.held.iter_mut().find(|(_, held)| {
            held.profile == *profile && held.entry == entry && held.lifetime == lifetime
        })?;
        held.listeners.push(listener);
        Some(*id)
    }

    /// **A pane leaves watch `id`**: every listener `is_it` answers for is dropped.
    /// The watch itself, and its subscription, stay.
    pub fn drop_pane_listener(&mut self, id: u64, mut is_it: impl FnMut(&L) -> bool) {
        if let Some(held) = self.held.get_mut(&id) {
            held.listeners.retain(|listener| !is_it(listener));
        }
    }

    /// **The panes watch `id` tells what it hears**, in the order they joined.
    #[must_use]
    pub fn pane_listeners(&self, id: u64) -> Vec<L>
    where
        L: Clone,
    {
        self.held
            .get(&id)
            .map(|held| held.listeners.clone())
            .unwrap_or_default()
    }

    /// **`profile`'s environment of entry `entry` was invalidated**: its current
    /// watch retires — kept, not taken off.
    pub fn retire(&mut self, profile: &BrowserProfile, entry: u64) {
        for held in self.held.values_mut() {
            if held.profile == *profile && held.entry == entry {
                held.retiring = true;
            }
        }
    }

    /// **Watch `id` heard its browser exit**: answers the profile, the entry and
    /// the lifetime it reports for, and — for a retiring watch, whose work is done
    /// — the watch itself, to be taken off. A current watch stays: Folio's own or
    /// a named profile's environment may start a browser again.
    pub fn heard(&mut self, id: u64) -> Option<(BrowserProfile, u64, u64, Option<W>)> {
        let held = self.held.get(&id)?;
        let told = (held.profile.clone(), held.entry, held.lifetime);
        let done = held.retiring.then(|| self.held.remove(&id)).flatten();
        Some((told.0, told.1, told.2, done.map(|held| held.watch)))
    }

    /// **The retiring watches no browser can be heard on any more** — `browser_may_run`
    /// answers, for a profile, entry and lifetime, whether a browser may still run
    /// there — taken out, to be taken off.
    pub fn settle(
        &mut self,
        mut browser_may_run: impl FnMut(&BrowserProfile, u64, u64) -> bool,
    ) -> Vec<W> {
        let done: Vec<u64> = self
            .held
            .iter()
            .filter(|(_, held)| {
                held.retiring && !browser_may_run(&held.profile, held.entry, held.lifetime)
            })
            .map(|(id, _)| *id)
            .collect();
        done.into_iter()
            .filter_map(|id| self.held.remove(&id))
            .map(|held| held.watch)
            .collect()
    }

    /// **Every watch of `profile`'s entry `entry`**, current and retiring, taken
    /// out: the entry is done with.
    pub fn take_entry(&mut self, profile: &BrowserProfile, entry: u64) -> Vec<W> {
        let ids: Vec<u64> = self
            .held
            .iter()
            .filter(|(_, held)| held.profile == *profile && held.entry == entry)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter()
            .filter_map(|id| self.held.remove(&id))
            .map(|held| held.watch)
            .collect()
    }

    /// Every watch, taken out: everything is let go of.
    pub fn take_all(&mut self) -> Vec<W> {
        std::mem::take(&mut self.held)
            .into_values()
            .map(|held| held.watch)
            .collect()
    }
}

// ── Overrides from outside Folio ────────────────────────────────────────────

/// **The environment variables WebView2 reads ahead of Folio's own options**,
/// every name of the table on Microsoft's *Globals* page for the WebView2 Win32
/// API (SDK 1.0.4314.35, read 2026-12-03; BMI §3): additional browser arguments
/// (appended to Folio's), the user data folder and the browser executable folder
/// (each replaces Folio's), the release channels and the channel search order, and
/// the two script-debugger variables (a pause for a debugger, a pipe to one).
/// **Removed once, at process entry**, before anything can create an environment
/// ([`clear_webview2_overrides`]).
///
/// BMI's prose counts "six"; its own table names seven, and the table is what the
/// page lists, so all seven go.
pub const WEBVIEW2_OVERRIDE_VARIABLES: [&str; 7] = [
    "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
    "WEBVIEW2_USER_DATA_FOLDER",
    "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
    "WEBVIEW2_RELEASE_CHANNELS",
    "WEBVIEW2_CHANNEL_SEARCH_KIND",
    "WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER",
    "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
];

#[cfg(windows)]
static OVERRIDES_CLEARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// **Remove WebView2's override variables from this process, once, at its
/// entry** (BMI §3, *Overrides from outside Folio*).
///
/// The runtime reads them from Folio's own process ahead of the options Folio
/// passes: an inherited `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` could open a
/// debugging port on Folio's own environment, and an inherited user data folder
/// would defeat "each profile its own folder" — and a Blank pane's folder
/// deletion would then delete the folder the variable named. Every creation
/// route requires this state ([`webview2_overrides_cleared`]); a route reached
/// before it is refused, not a silent success. No temporary removal and
/// restoration around one call.
///
/// An entry-time change of Folio's own environment, not a read: it adds no reader
/// to `docs/plans/ENV-DOORS.tsv`. Idempotent; off Windows there is no WebView2 and
/// nothing to remove.
pub fn clear_webview2_overrides() {
    #[cfg(windows)]
    {
        remove_overrides(&mut |name| {
            // SAFETY: on Windows the process environment is the PEB's block, which
            // `SetEnvironmentVariableW` updates under the loader's lock, and the standard
            // library takes its own environment lock around the call; nothing in this
            // process holds a pointer into the block across it. Called at process entry,
            // before the window thread or any worker exists, and by a test host before it
            // creates its first environment.
            unsafe { std::env::remove_var(name) };
        });
        OVERRIDES_CLEARED.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// **Every override variable, handed to `remove`** — the clearing's one list walk,
/// apart from the process environment it is applied to, so a test can watch which
/// names it removes without writing the environment of a process its siblings share.
#[cfg(any(windows, test))]
fn remove_overrides(remove: &mut dyn FnMut(&'static str)) {
    for name in WEBVIEW2_OVERRIDE_VARIABLES {
        remove(name);
    }
}

/// Whether [`clear_webview2_overrides`] has run in this process. Off Windows,
/// always `true`: there is nothing to clear.
#[must_use]
pub fn webview2_overrides_cleared() -> bool {
    #[cfg(windows)]
    {
        OVERRIDES_CLEARED.load(std::sync::atomic::Ordering::Acquire)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// **The registry's policy values** (Microsoft's *Globals* page, BMI §3), under
/// `Software\Policies\Microsoft\Edge\WebView2\<name>`, first `HKLM` then `HKCU`,
/// each a value named for the program. **Folio does not change them**: they are
/// policy someone else owns. It reads them before an environment is created.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum WebPolicy {
    /// Appended to Folio's browser arguments.
    AdditionalBrowserArguments,
    /// Replaces the folder Folio passes.
    UserDataFolder,
    /// Replaces the runtime Folio would use.
    BrowserExecutableFolder,
    /// Which channels of the runtime are searched.
    ReleaseChannels,
    /// Reverses the channel search order.
    ChannelSearchKind,
}

/// The five policy values, in the page's order.
pub const WEBVIEW2_POLICIES: [WebPolicy; 5] = [
    WebPolicy::AdditionalBrowserArguments,
    WebPolicy::UserDataFolder,
    WebPolicy::BrowserExecutableFolder,
    WebPolicy::ReleaseChannels,
    WebPolicy::ChannelSearchKind,
];

impl WebPolicy {
    /// The key's last segment.
    #[must_use]
    pub const fn key_name(self) -> &'static str {
        match self {
            Self::AdditionalBrowserArguments => "AdditionalBrowserArguments",
            Self::UserDataFolder => "UserDataFolder",
            Self::BrowserExecutableFolder => "BrowserExecutableFolder",
            Self::ReleaseChannels => "ReleaseChannels",
            Self::ChannelSearchKind => "ChannelSearchKind",
        }
    }

    /// The key, under either root.
    #[must_use]
    pub fn key(self) -> String {
        format!(
            r"Software\Policies\Microsoft\Edge\WebView2\{}",
            self.key_name()
        )
    }

    /// Whether the value named `*` applies to this policy: the page says it
    /// "cannot be used for the `userDataFolder` option".
    #[must_use]
    pub const fn every_program_applies(self) -> bool {
        !matches!(self, Self::UserDataFolder)
    }
}

/// Which registry root a policy value was found under.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyRoot {
    /// The machine's.
    Machine,
    /// The current user's own.
    User,
}

/// **A policy value found for this program** — which policy, under which root,
/// under which of the program's names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicyFinding {
    /// The policy.
    pub policy: WebPolicy,
    /// Its root.
    pub root: PolicyRoot,
    /// The value's name: the program's Application User Model ID, its
    /// executable's name, or `*`.
    pub value_name: String,
}

/// The value names a policy is looked up under for this program, in the page's
/// order: its Application User Model ID when it has one, its executable's name,
/// then `*` where the policy allows it.
#[must_use]
pub fn policy_value_names(
    policy: WebPolicy,
    aumid: Option<&str>,
    executable: Option<&str>,
) -> Vec<String> {
    let mut names: Vec<String> = aumid
        .into_iter()
        .chain(executable)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    if policy.every_program_applies() {
        names.push("*".to_owned());
    }
    names
}

/// **What the policies on this machine defeat** (the owner's packet Q4's
/// default, BMI §3).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PolicyRefusal {
    /// A policy adds browser arguments: an agent's Blank environment is not
    /// created, because an argument could open or widen a debugging endpoint.
    ArgumentsAdded(PolicyFinding),
    /// A policy moves the user data folder: no Blank and no named profile opens,
    /// since each depends on a folder of its own.
    FolderMoved(PolicyFinding),
    /// The environment's effective user data folder is not the one Folio passed.
    EffectiveFolderDiffers {
        /// What Folio passed.
        passed: PathBuf,
        /// What the environment reports.
        effective: PathBuf,
    },
}

impl fmt::Display for PolicyRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let root = |finding: &PolicyFinding| match finding.root {
            PolicyRoot::Machine => "this machine's",
            PolicyRoot::User => "this account's",
        };
        match self {
            Self::ArgumentsAdded(finding) => write!(
                f,
                "a WebView2 policy in {} registry adds browser arguments, so an agent's Blank \
                 browser is not opened",
                root(finding)
            ),
            Self::FolderMoved(finding) => write!(
                f,
                "a WebView2 policy in {} registry moves the browser's data folder, so a browser \
                 profile of its own is not opened",
                root(finding)
            ),
            Self::EffectiveFolderDiffers { passed, effective } => write!(
                f,
                "the browser uses the data folder {} instead of {}, so this browser profile is \
                 not opened",
                effective.display(),
                passed.display()
            ),
        }
    }
}

/// **The policy values found, and what they refuse.**
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PolicyFindings(pub Vec<PolicyFinding>);

impl PolicyFindings {
    /// **What these findings refuse for `request`**: added arguments refuse an
    /// agent's Blank (one with an endpoint); a moved folder refuses every profile
    /// but Folio's own. A runtime or channel override refuses nothing — it is
    /// reported ([`Self::reported`]).
    #[must_use]
    pub fn refusal_for(&self, request: &EnvironmentRequest) -> Option<PolicyRefusal> {
        let first = |policy: WebPolicy| self.0.iter().find(|found| found.policy == policy);
        if request.endpoint()
            && let Some(found) = first(WebPolicy::AdditionalBrowserArguments)
        {
            return Some(PolicyRefusal::ArgumentsAdded(found.clone()));
        }
        if *request.profile() != BrowserProfile::Own
            && let Some(found) = first(WebPolicy::UserDataFolder)
        {
            return Some(PolicyRefusal::FolderMoved(found.clone()));
        }
        None
    }

    /// The policies Settings says are present (the runtime's and the channels'
    /// included): one line each, the policy and its root.
    #[must_use]
    pub fn reported(&self) -> Vec<(WebPolicy, PolicyRoot)> {
        let mut seen: Vec<(WebPolicy, PolicyRoot)> = self
            .0
            .iter()
            .map(|found| (found.policy, found.root))
            .collect();
        seen.dedup();
        seen
    }
}

/// **After creation, the environment's effective user data folder against the one
/// Folio passed** (BMI §3): a profile of its own is refused when they differ.
/// Compared case-insensitively and without a trailing separator, as Windows
/// names a folder.
#[must_use]
pub fn effective_folder_refusal(passed: &Path, effective: &Path) -> Option<PolicyRefusal> {
    let normal = |path: &Path| {
        path.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    };
    (normal(passed) != normal(effective)).then(|| PolicyRefusal::EffectiveFolderDiffers {
        passed: passed.to_path_buf(),
        effective: effective.to_path_buf(),
    })
}

// ── The runtime's floor ─────────────────────────────────────────────────────

/// **The oldest runtime an agent's Blank browser is opened on** (Codex review of
/// the branch, item 10): `158.0.4370.45`, the one runtime on which spike S-8
/// measured rule A — Folio's own connection told of every download, and each
/// cancelled — and spike S-1 the port file, the endpoint and `Browser.close`. A
/// policy can pin an older runtime (`BrowserExecutableFolder`, `ReleaseChannels`),
/// so the environment's own version is read once it exists, and an older one is
/// refused rather than trusted to keep a rule nobody measured on it.
pub const BLANK_RUNTIME_FLOOR: [u32; 4] = [158, 0, 4370, 45];

/// **Whether the runtime `version` names is at or above `floor`**: its first four
/// dotted numbers, a channel's word after them ignored (`"159.0.1.2 beta"`). A
/// version that does not read as four numbers is below every floor.
#[must_use]
pub fn runtime_meets_floor(version: &str, floor: [u32; 4]) -> bool {
    let numbers: Vec<Option<u32>> = version
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse().ok())
        .collect();
    match numbers.as_slice() {
        [Some(a), Some(b), Some(c), Some(d)] => [*a, *b, *c, *d] >= floor,
        _ => false,
    }
}

/// **Where an agent's Blank browser's downloads land: inside its own folder** —
/// `<the Blank's user data folder>\Downloads`, its profile's
/// `DefaultDownloadFolderPath` (0.5.0 ticket 20, the coordinator's ruling of
/// 2026-12-05). Rule A cancels every download first; one that completes anyway —
/// after Folio's own connection is lost, in a browser context the agent made — lands
/// here and is deleted with the folder, never in the account's Downloads folder. A
/// CDP client's own `Browser.setDownloadBehavior` path still wins over it (spike S-8):
/// then the client's own folder applies, and Folio's recovery deletes the file.
#[must_use]
pub fn blank_downloads_folder(blank_folder: &Path) -> PathBuf {
    blank_folder.join("Downloads")
}

/// **What `browser_open` is refused with where no agent's Blank browser is opened**
/// (0.5.0 ticket 20, the coordinator's ruling 7): one sentence, and no promise of when.
pub const AGENT_BLANK_NOT_ON_THIS_PLATFORM: &str =
    "Folio does not open a browser pane for an agent on this platform.";

/// **What refuses an agent's Blank browser before its pane exists** (0.5.0 ticket 20,
/// BMI §2 and §3): the platform, the cap, a policy that would defeat it, or a runtime
/// older than the floor. Each is said as one sentence, the reply's detail.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgentBlankRefusal {
    /// This platform opens no agent's Blank browser (macOS until 0.5.0 ticket 14,
    /// and a platform with no web engine).
    NotOnThisPlatform,
    /// As many Blank browsers as [`BLANK_ENVIRONMENT_CAP`] allows are counted
    /// already: how many. None is closed for this one.
    Cap(usize),
    /// A policy on this machine refuses it (the owner's packet Q4).
    Policy(PolicyRefusal),
    /// The runtime here is older than [`BLANK_RUNTIME_FLOOR`], or none could be
    /// read: what was read, or why nothing was.
    RuntimeTooOld(String),
}

impl fmt::Display for AgentBlankRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOnThisPlatform => f.write_str(AGENT_BLANK_NOT_ON_THIS_PLATFORM),
            Self::Cap(open) => write!(
                f,
                "{open} of {BLANK_ENVIRONMENT_CAP} Blank browsers are open; close one of your \
                 browser panes."
            ),
            Self::Policy(refusal) => write!(f, "{refusal}."),
            Self::RuntimeTooOld(read) => write!(
                f,
                "The WebView2 runtime here is {read}, older than {}, the oldest an agent's Blank \
                 browser is opened on.",
                BLANK_RUNTIME_FLOOR.map(|part| part.to_string()).join(".")
            ),
        }
    }
}

/// **Whether an agent's Blank browser may be asked for now** (ticket 20): `blanks`
/// counted against the cap ([`EnvironmentMap::blank_count`]), the policy `findings`
/// for `request`, and the `runtime` version the loader names. The map, the policy and
/// the environment refuse each of these again where they are asked: this answers
/// before a pane is made, so a refusal leaves nothing in the person's tab.
///
/// # Errors
///
/// The first refusal, in that order.
pub fn agent_blank_admission(
    blanks: usize,
    findings: &PolicyFindings,
    runtime: Result<String, String>,
    request: &EnvironmentRequest,
) -> Result<(), AgentBlankRefusal> {
    if blanks >= BLANK_ENVIRONMENT_CAP {
        return Err(AgentBlankRefusal::Cap(blanks));
    }
    if let Some(refusal) = findings.refusal_for(request) {
        return Err(AgentBlankRefusal::Policy(refusal));
    }
    match runtime {
        Ok(version) if runtime_meets_floor(&version, BLANK_RUNTIME_FLOOR) => Ok(()),
        Ok(version) => Err(AgentBlankRefusal::RuntimeTooOld(version)),
        Err(why) => Err(AgentBlankRefusal::RuntimeTooOld(format!(
            "unreadable ({why})"
        ))),
    }
}

// ── The browser's identity ──────────────────────────────────────────────────

/// **A process, named so that a later program reusing its number is not it**
/// (BMI §3, *The browser's identity is a process handle*): its id and its
/// creation time (100-ns intervals since 1601, as the system reports it).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessIdentity {
    /// The process id.
    pub pid: u32,
    /// Its creation time.
    pub created: u64,
}

/// The browser process's executable, the runtime's own: what a kept handle's
/// image must be before Folio keeps it.
pub const WEBVIEW2_BROWSER_EXECUTABLE: &str = "msedgewebview2.exe";

/// **Whether a process opened by number is the browser Folio started**: its image
/// is the runtime's browser, and it was created no earlier than Folio asked for
/// the environment. A process that fails either is not kept and not ended.
#[must_use]
pub fn is_the_browser(image: &Path, created: u64, asked_at: u64) -> bool {
    image
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(WEBVIEW2_BROWSER_EXECUTABLE))
        && created >= asked_at
}

// ── The Blank pane's cleanup record ─────────────────────────────────────────

/// **What a Blank profile owes if Folio dies before its pane closes** (BMI §3,
/// *After Folio's own crash*): written before its environment is created,
/// rewritten once its browser has started, removed only once its folder is gone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlankRecord {
    /// The Blank profile's id.
    pub id: String,
    /// Its user data folder.
    pub folder: PathBuf,
    /// The Folio instance that wrote it.
    pub folio: ProcessIdentity,
    /// Its browser, once started.
    pub browser: Option<ProcessIdentity>,
}

const RECORD_HEAD: &str = "folio-blank-browser 1";

impl BlankRecord {
    /// The record's text: one fact per line.
    ///
    /// # Errors
    ///
    /// A folder that is not Unicode, or an id or folder that would break a line:
    /// such a record could not be read back, so it is not written and the
    /// environment is not created.
    pub fn to_text(&self) -> Result<String, String> {
        let folder = self
            .folder
            .to_str()
            .ok_or_else(|| format!("{} is not a Unicode path", self.folder.display()))?;
        if [self.id.as_str(), folder]
            .iter()
            .any(|text| text.contains(['\n', '\r']) || text.is_empty())
        {
            return Err("a cleanup record's line would break".to_owned());
        }
        let mut text = format!(
            "{RECORD_HEAD}\nid {}\nfolder {folder}\nfolio {} {}\n",
            self.id, self.folio.pid, self.folio.created
        );
        if let Some(browser) = self.browser {
            text.push_str(&format!("browser {} {}\n", browser.pid, browser.created));
        }
        Ok(text)
    }

    /// The record `text` says, or why it is not one.
    ///
    /// # Errors
    ///
    /// A text that is not a record of this shape: the sweep leaves it and its
    /// folder alone and says so.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        if lines.next() != Some(RECORD_HEAD) {
            return Err("not a Blank browser's cleanup record".to_owned());
        }
        let identity = |rest: &str| -> Result<ProcessIdentity, String> {
            let (pid, created) = rest
                .split_once(' ')
                .ok_or_else(|| format!("a process line without its time: {rest}"))?;
            Ok(ProcessIdentity {
                pid: pid.parse().map_err(|_| format!("a process id: {pid}"))?,
                created: created
                    .parse()
                    .map_err(|_| format!("a creation time: {created}"))?,
            })
        };
        let (mut id, mut folder, mut folio, mut browser) = (None, None, None, None);
        for line in lines {
            let (key, rest) = line
                .split_once(' ')
                .ok_or_else(|| format!("a line with no value: {line}"))?;
            let slot_taken = match key {
                "id" => id.replace(rest.to_owned()).is_some(),
                "folder" => folder.replace(PathBuf::from(rest)).is_some(),
                "folio" => folio.replace(identity(rest)?).is_some(),
                "browser" => browser.replace(identity(rest)?).is_some(),
                other => return Err(format!("an unknown line: {other}")),
            };
            if slot_taken {
                return Err(format!("a line twice: {key}"));
            }
        }
        Ok(Self {
            id: id.ok_or("no id")?,
            folder: folder.ok_or("no folder")?,
            folio: folio.ok_or("no Folio instance")?,
            browser,
        })
    }

    /// **Whether the record names the folder its id is given under `root`** — the
    /// one folder the sweep, or the keeper's own cleanup, may delete for it. The id
    /// is a plain name ([`is_blank_id`]) and the folder is `<root>\<id>` under any
    /// spelling of either ([`FolderKey`]); a record naming any other folder (a named
    /// profile's, another instance's, one outside the root) deletes nothing.
    #[must_use]
    pub fn folder_is_its_own(&self, root: &Path) -> bool {
        is_blank_id(&self.id)
            && matches!(
                (FolderKey::of(&self.folder), FolderKey::of(&root.join(&self.id))),
                (Ok(folder), Ok(own)) if folder == own
            )
    }
}

/// **The file a Blank profile `id`'s record is kept in, beside its folder under
/// `root`.**
#[must_use]
pub fn blank_record_path(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.record"))
}

/// **What the sweep could tell of a process or a folder** (Codex review of the
/// branch, item 3): an inaccessible live process is not a dead one, so a check that
/// could not be made is its own answer, and on it nothing is deleted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SweepLiveness {
    /// It runs (or a browser holds the folder).
    Alive,
    /// It does not: no process has that id, or the one that has it is another
    /// (another creation time), or it has exited; no browser holds the folder.
    Dead,
    /// The check could not be made — access refused, the identity not readable:
    /// the record and its folder are left, and said.
    Unknown(String),
}

/// **What the next start's sweep needs of the machine** — a trait so the rule is
/// tested with stand-ins (BMI §10, *Folio's own crash*).
pub trait BlankSweepMachine {
    /// Every record file under the root, and its text or why it could not be read.
    fn records(
        &mut self,
        worker: &crate::admission::WorkerCtx,
    ) -> Vec<(PathBuf, Result<String, String>)>;
    /// Whether the Folio instance named still runs (same id, same creation time),
    /// asked with the least rights that answer it.
    fn instance(
        &mut self,
        worker: &crate::admission::WorkerCtx,
        folio: ProcessIdentity,
    ) -> SweepLiveness;
    /// Whether a browser still holds `folder` — its `EBWebView\lockfile`, which
    /// Chromium keeps open, unshared, while it runs on the folder. Asked of every
    /// record before its folder is deleted, and the only check a record that names
    /// no browser can have (Folio died after the browser started and before the
    /// record named it).
    fn folder_in_use(
        &mut self,
        worker: &crate::admission::WorkerCtx,
        folder: &Path,
    ) -> SweepLiveness;
    /// End the browser named, **only** if a handle opened now shows the same id,
    /// the same creation time and the runtime's browser executable; answer how it
    /// went.
    fn end_browser(
        &mut self,
        worker: &crate::admission::WorkerCtx,
        browser: ProcessIdentity,
    ) -> BrowserEnd;
    /// Delete the folder; answers the error if it could not be.
    fn delete_folder(
        &mut self,
        worker: &crate::admission::WorkerCtx,
        folder: &Path,
    ) -> Result<(), String>;
    /// Remove the record.
    fn remove_record(&mut self, record: &Path) -> Result<(), String>;
}

/// What ending a recorded browser came to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrowserEnd {
    /// No process with that identity runs any more.
    NotRunning,
    /// It was the browser, and it has exited.
    Ended,
    /// It was the browser and did not exit within the bound.
    StillRunning(String),
    /// Whether it is the browser, or runs, could not be told (Codex review of the
    /// branch, item 3): left.
    Unknown(String),
}

/// **What one sweep did** — every record, by its file, and what came of it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SweepReport {
    /// Records whose folder is gone and whose record was removed.
    pub cleaned: Vec<PathBuf>,
    /// Records of a Folio instance still running: left alone.
    pub another_instance: Vec<PathBuf>,
    /// Records left, with why.
    pub left: Vec<(PathBuf, String)>,
}

/// How many times the sweep tries one folder's deletion before it leaves it to the
/// next start, and says so.
pub const FOLDER_DELETION_TRIES: usize = 3;

/// **The next start's cleanup, through the records only** (BMI §3): for each
/// record whose Folio instance is no longer running, its browser is ended only
/// through an identity check, its folder deleted (retried, and reported if it
/// cannot be), and the record removed last. A folder no record names is never
/// touched; a record naming a folder that is not its own Blank folder under
/// `root` deletes nothing; a `DevToolsActivePort` the folder holds is never an
/// endpoint — the sweep makes no endpoint record at all.
pub fn sweep_blank_records(
    worker: &crate::admission::WorkerCtx,
    machine: &mut dyn BlankSweepMachine,
    root: &Path,
) -> SweepReport {
    let mut report = SweepReport::default();
    for (file, text) in machine.records(worker) {
        let record = match text.and_then(|text| BlankRecord::parse(&text)) {
            Ok(record) => record,
            Err(why) => {
                report.left.push((file, why));
                continue;
            }
        };
        if file != blank_record_path(root, &record.id) || !record.folder_is_its_own(root) {
            report.left.push((
                file,
                "the record does not name its own Blank folder".to_owned(),
            ));
            continue;
        }
        match machine.instance(worker, record.folio) {
            SweepLiveness::Alive => {
                report.another_instance.push(file);
                continue;
            }
            SweepLiveness::Unknown(why) => {
                report.left.push((
                    file,
                    format!("whether the Folio that wrote it still runs is not known: {why}"),
                ));
                continue;
            }
            SweepLiveness::Dead => {}
        }
        if let Some(browser) = record.browser
            && let BrowserEnd::StillRunning(why) | BrowserEnd::Unknown(why) =
                machine.end_browser(worker, browser)
        {
            report.left.push((file, why));
            continue;
        }
        match machine.folder_in_use(worker, &record.folder) {
            SweepLiveness::Dead => {}
            SweepLiveness::Alive => {
                report.left.push((
                    file,
                    "a browser still holds the folder (its identity was never recorded, or \
                     it is not the one recorded)"
                        .to_owned(),
                ));
                continue;
            }
            SweepLiveness::Unknown(why) => {
                report.left.push((
                    file,
                    format!("whether a browser still holds the folder is not known: {why}"),
                ));
                continue;
            }
        }
        let mut deleted = Err(String::new());
        for _ in 0..FOLDER_DELETION_TRIES {
            deleted = machine.delete_folder(worker, &record.folder);
            if deleted.is_ok() {
                break;
            }
        }
        if let Err(why) = deleted {
            report.left.push((file, why));
            continue;
        }
        match machine.remove_record(&file) {
            Ok(()) => report.cleaned.push(file),
            Err(why) => report.left.push((file, why)),
        }
    }
    report
}

/// **The next start's cleanup of the Blank browsers a Folio that died left
/// behind**, on a platform that opens no Blank profile yet (macOS: ticket 14): no
/// record is ever written here, so there is nothing to sweep. The Windows arm is
/// `blank_keeper`'s, through [`sweep_blank_records`].
#[cfg(not(windows))]
pub fn sweep_blank_browsers(_worker: &crate::admission::WorkerCtx, _root: &Path) -> SweepReport {
    SweepReport::default()
}

#[cfg(test)]
#[path = "browser_environment_tests.rs"]
mod tests;
