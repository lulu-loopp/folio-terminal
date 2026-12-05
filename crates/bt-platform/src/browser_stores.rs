//! **One WebKit data store per browser profile, and when it may be removed** (0.5.0
//! T-05-BROWSER-PROFILES-MACOS, plan ticket 14; B1b and C4 on macOS;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md` §4) — the portable rules.
//!
//! On macOS a profile other than Folio's own is a `WKWebsiteDataStore` made for an
//! identifier (`+dataStoreForIdentifier:`, macOS 14): a named profile's identifier is kept
//! in its record (`bt_persist::BrowserProfileV1::store`), and a Blank pane's is minted for
//! the pane and written in a cleanup record before its store is first made. Folio's own
//! pages stay on `defaultDataStore`, which has no identifier and is never removed: nothing
//! here can name it.
//!
//! # What WebKit was measured to do (macOS 26.6.2, 2026-12-05; the ticket's report §1.2)
//!
//! - **Removal is refused while this process still holds the store**, in two stages, both
//!   `WKWebSiteDataStore` code 1: *"Data store is in use"* while a `WKWebView` of this
//!   process is on it, and *"Data store is in use (by network process)"* while its
//!   `WKWebsiteDataStore` object is alive here, or died in the same turn — a second try one
//!   round later succeeds.
//! - **A view is released when the autorelease pool it was last touched in drains**, not when
//!   the last strong reference goes: inside an AppKit event, at the end of that event. So a
//!   close never removes; the turn after it does, once every weak reference reads empty.
//! - **A removed identifier opened again is a new, empty store.** WebKit does not forbid the
//!   reuse; [`StoreBook`] does, for the life of the process, and the record that named it is
//!   gone with it.
//! - **A removal from another process succeeds while this one's page is on the store**, and its
//!   folder goes from under the page. Every Folio data folder on one Mac shares the one store
//!   area of the application's bundle. So the start's sweep removes only what this data
//!   folder's records name ([`plan_store_sweep`]): an identifier no record names is counted and
//!   left, never removed (the coordinator's ruling Q1, 2026-12-05).
//! - **The listing crashes a process whose first WebKit call it is** (macOS 26.6.2, build
//!   25G83, 2026-12-05): `+fetchAllDataStoreIdentifiers:` before any other WebKit object exists
//!   ends in SIGSEGV in `WTF::RunLoop::dispatch`, WebKit's main run loop not yet made. A store
//!   object made first avoids it, so the sweep makes `defaultDataStore`'s object — the object,
//!   not its data — before it asks for the list (`sweep_browser_stores`, macOS arm; proved in a
//!   fresh process by `tests/macos_browser_stores.rs` ⑦).
//!
//! # The order of a removal
//!
//! 1. A page is made on a profile's store: the book keeps a [`StoreHold`] of its view and of
//!    the store object — weak, because a strong one would itself be the second refusal.
//! 2. A host leaves the profile ([`StoreBook::leave_store`]); the last host of a Blank sets its
//!    entry `Releasing`, and a named profile's entry becomes `Releasing` when its deletion is
//!    begun ([`StoreBook::begin_store_removal`]).
//! 3. A later turn ([`StoreBook::stores_due`]) finds every hold released and only then asks
//!    WebKit to remove the store; a hold still standing leaves the entry `Releasing`.
//! 4. The answer ([`StoreBook::store_answered`]): removed — the identifier is never opened
//!    again in this process (nor, for a named profile, by a later Folio: its record's
//!    retirement is kept in `settings.json`) and the Blank's record goes last; refused — asked
//!    again on a later turn, at most [`STORE_REMOVAL_TRIES`] times in all (a count, not a
//!    clock); then left, the Blank's record kept for the next start, a named profile's deletion
//!    answered as failed. A store whose hold outlives the close's own turn is given
//!    [`STORE_CLEANUP_TURNS`] later turns of its own ([`pump_stores`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::{
    BLANK_ENVIRONMENT_CAP, BrowserProfile, EnvironmentRefusal, ProcessIdentity, RemovalRefusal,
    SweepLiveness,
};

/// **How many times one store's removal is asked for** before it is left: the measured case needs
/// a second round, after the network process let go of a store object that died in the same turn.
/// Each ask after the first is made on a later turn of the window thread's loop, never from the
/// answer that refused it (Codex review of ticket 14, item 3): WebKit can refuse at once, inside
/// the call, and three asks in one turn would give the release nothing to happen in.
pub const STORE_REMOVAL_TRIES: usize = 3;

/// **How many cleanup turns a store being let go of is given** (Codex review of ticket 14, item 4):
/// a page whose view or store is still held past the close's own turn — by a completion in flight,
/// by another owner — gets this many later turns of its own, so its release is collected without
/// waiting for unrelated browser activity. Past them it stays `Releasing` for the next pump any
/// event brings, and for the next start's sweep.
pub const STORE_CLEANUP_TURNS: usize = 20;

/// **Something of this process that keeps a store in use**: a page's view and the store object
/// its configuration holds, read through weak references on the window thread.
pub trait StoreHold {
    /// Whether it has been let go of: nothing of this process holds it any more.
    fn released(&self) -> bool;
}

/// **Where one profile's store is in its life.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreLife {
    /// Pages may open on it.
    Open,
    /// Being let go of: nothing opens on it, and it is removed once every hold is released.
    Releasing,
    /// Its removal is asked for; this is the attempt in flight, from 1.
    Removing {
        /// The attempt.
        attempt: usize,
    },
    /// Refused, to be asked again on a later turn; this is the attempt that turn makes.
    Retrying {
        /// The attempt.
        attempt: usize,
    },
}

/// **Told once a store's removal ends.**
pub type StoreAnswer = Box<dyn FnOnce(Result<(), String>)>;

/// One profile's entry.
struct StoreEntry {
    store: String,
    hosts: usize,
    holds: Vec<Box<dyn StoreHold>>,
    life: StoreLife,
    record: Option<PathBuf>,
    answer: Option<StoreAnswer>,
    /// The cleanup turns it has waited `Releasing` with a hold standing.
    waited: usize,
}

impl StoreEntry {
    fn released(&self) -> bool {
        self.holds.iter().all(|hold| hold.released())
    }
}

/// **What became of a removal**, for the platform to carry out.
pub enum StoreNext {
    /// Refused: asked again on a later turn (the platform asks for one), never from this answer.
    Again(String),
    /// Removed: delete the Blank's record, if any, and tell the answer, if any.
    Removed {
        /// The Blank's cleanup record.
        record: Option<PathBuf>,
        /// The named profile's deletion.
        answer: Option<StoreAnswer>,
    },
    /// Left after every try: the record is kept, the answer told why.
    Left {
        /// The Blank's cleanup record, kept for the next start.
        record: Option<PathBuf>,
        /// The named profile's deletion.
        answer: Option<StoreAnswer>,
        /// The last refusal.
        why: String,
    },
    /// The answer belongs to no removal in flight.
    Unknown,
}

impl fmt::Debug for StoreNext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Again(store) => write!(f, "Again({store})"),
            Self::Removed { record, answer } => write!(
                f,
                "Removed {{ record: {record:?}, answer: {} }}",
                answer.is_some()
            ),
            Self::Left {
                record,
                answer,
                why,
            } => write!(
                f,
                "Left {{ record: {record:?}, answer: {}, why: {why:?} }}",
                answer.is_some()
            ),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// **Every profile's store this process has open or is letting go of, and every store it has
/// removed** — the one owner of the order above. Folio's own profile is never in it.
#[derive(Default)]
pub struct StoreBook {
    entries: BTreeMap<BrowserProfile, StoreEntry>,
    removed: BTreeSet<String>,
}

impl StoreBook {
    /// **A host asks to open its pages on `profile`'s store `store`** (a Blank's with its cleanup
    /// `record`), and is counted on it.
    ///
    /// # Errors
    ///
    /// Folio's own profile (it has no store here); a store this process removed (never opened
    /// again); a profile letting go of its store or removing it; the same profile with another
    /// store; a store another profile has; a Blank past the cap.
    pub fn admit_store(
        &mut self,
        profile: &BrowserProfile,
        store: &str,
        record: Option<PathBuf>,
    ) -> Result<(), EnvironmentRefusal> {
        if *profile == BrowserProfile::Own {
            return Err(EnvironmentRefusal::NotOnThisPlatform(profile.clone()));
        }
        if self.removed.contains(store) {
            return Err(EnvironmentRefusal::StoreRemoved(profile.clone()));
        }
        if let Some(entry) = self.entries.get_mut(profile) {
            if entry.life != StoreLife::Open {
                return Err(EnvironmentRefusal::Closing(profile.clone()));
            }
            if entry.store != store {
                return Err(EnvironmentRefusal::OptionsDiffer(profile.clone()));
            }
            entry.hosts += 1;
            return Ok(());
        }
        if let Some(holder) = self
            .entries
            .iter()
            .find_map(|(other, entry)| (entry.store == store).then_some(other))
        {
            return Err(EnvironmentRefusal::FolderInUse {
                holder: holder.clone(),
            });
        }
        if profile.is_blank() {
            let count = self.blank_store_count();
            if count >= BLANK_ENVIRONMENT_CAP {
                return Err(EnvironmentRefusal::CapReached {
                    count,
                    limit: BLANK_ENVIRONMENT_CAP,
                });
            }
        }
        self.entries.insert(
            profile.clone(),
            StoreEntry {
                store: store.to_owned(),
                hosts: 1,
                holds: Vec::new(),
                life: StoreLife::Open,
                record,
                answer: None,
                waited: 0,
            },
        );
        Ok(())
    }

    /// How many Blank stores exist, letting go and being removed included: the cap's count.
    #[must_use]
    pub fn blank_store_count(&self) -> usize {
        self.entries
            .keys()
            .filter(|profile| profile.is_blank())
            .count()
    }

    /// **A page was made on `profile`'s store**: what holds it, kept until it is released.
    pub fn store_held(&mut self, profile: &BrowserProfile, hold: Box<dyn StoreHold>) {
        if let Some(entry) = self.entries.get_mut(profile) {
            entry.holds.retain(|held| !held.released());
            entry.holds.push(hold);
        }
    }

    /// **A host leaves `profile`**: closed, or moved to another profile. The last host of a Blank
    /// sets its store `Releasing`; answers whether a removal may now be due, so the caller asks
    /// for a later turn.
    pub fn leave_store(&mut self, profile: &BrowserProfile) -> bool {
        let Some(entry) = self.entries.get_mut(profile) else {
            return false;
        };
        entry.hosts = entry.hosts.saturating_sub(1);
        if entry.hosts == 0 && profile.is_blank() && entry.life == StoreLife::Open {
            entry.life = StoreLife::Releasing;
            entry.waited = 0;
            return true;
        }
        false
    }

    /// **Whether `profile`'s store may be removed now**: never Folio's own; not while a host is
    /// on it; not while a page of it is not yet let go of or its removal is under way.
    ///
    /// # Errors
    ///
    /// The refusal, with its reason.
    pub fn may_remove_store(&self, profile: &BrowserProfile) -> Result<(), RemovalRefusal> {
        if *profile == BrowserProfile::Own {
            return Err(RemovalRefusal::FolioOwn);
        }
        match self.entries.get(profile) {
            None => Ok(()),
            Some(entry) if entry.hosts > 0 => Err(RemovalRefusal::InUse { panes: entry.hosts }),
            Some(entry) if entry.life == StoreLife::Open && entry.released() => Ok(()),
            Some(_) => Err(RemovalRefusal::BrowserRunning),
        }
    }

    /// **Retire `profile`'s store for its deletion**: refused as [`Self::may_remove_store`]
    /// refuses, and otherwise the entry erased — nothing is held, and the deletion that follows
    /// ([`Self::begin_store_removal`]) makes its own.
    ///
    /// # Errors
    ///
    /// The refusal, with its reason.
    pub fn retire_store(&mut self, profile: &BrowserProfile) -> Result<(), RemovalRefusal> {
        self.may_remove_store(profile)?;
        self.entries.remove(profile);
        Ok(())
    }

    /// **Begin removing the named profile `profile`'s store `store`**: `Releasing`, removed at
    /// the next turn whose holds are all released, and `answer` told how it ended.
    ///
    /// # Errors
    ///
    /// The store is in use (`answer` comes back with the refusal, untold), or this process
    /// already removed it — then it is answered at once as removed: it is gone.
    pub fn begin_store_removal(
        &mut self,
        profile: &BrowserProfile,
        store: &str,
        answer: StoreAnswer,
    ) -> Result<(), (RemovalRefusal, StoreAnswer)> {
        if let Err(refusal) = self.may_remove_store(profile) {
            return Err((refusal, answer));
        }
        if self.removed.contains(store) {
            answer(Ok(()));
            return Ok(());
        }
        let holds = self
            .entries
            .remove(profile)
            .map(|entry| entry.holds)
            .unwrap_or_default();
        self.entries.insert(
            profile.clone(),
            StoreEntry {
                store: store.to_owned(),
                hosts: 0,
                holds,
                life: StoreLife::Releasing,
                record: None,
                answer: Some(answer),
                waited: 0,
            },
        );
        Ok(())
    }

    /// **A store whose removal was left, to be removed now** — the start's sweep, for a Blank
    /// whose Folio is gone: `Releasing` with nothing holding it, so the next pump asks for it, its
    /// `record` deleted once it is removed. Answers whether it is to be removed (not when this
    /// process has it open).
    pub fn sweep_store(&mut self, profile: &BrowserProfile, store: &str, record: PathBuf) -> bool {
        if self.entries.contains_key(profile)
            || self.entries.values().any(|entry| entry.store == store)
        {
            return false;
        }
        self.entries.insert(
            profile.clone(),
            StoreEntry {
                store: store.to_owned(),
                hosts: 0,
                holds: Vec::new(),
                life: StoreLife::Releasing,
                record: Some(record),
                answer: None,
                waited: 0,
            },
        );
        true
    }

    /// **The stores whose first ask may be made at once**, outside a scheduled turn: every
    /// `Releasing` store whose holds are all released and that was never asked for, now
    /// `Removing`. A refused store and a held one are left alone — their retries and cleanup checks
    /// advance on a scheduled turn only ([`Self::stores_due`]; Codex's second pass on ticket 14,
    /// item 2), however many removals are begun before the loop turns.
    pub fn first_asks(&mut self) -> Vec<String> {
        let mut due = Vec::new();
        for entry in self.entries.values_mut() {
            if entry.life == StoreLife::Releasing && entry.released() {
                entry.holds.clear();
                entry.life = StoreLife::Removing { attempt: 1 };
                due.push(entry.store.clone());
            }
        }
        due
    }

    /// **The stores to remove on a scheduled turn**: every `Releasing` store whose holds are all
    /// released, and every refused one waiting for this later turn, now `Removing`. A hold still
    /// standing leaves its store `Releasing`, and counts one of its cleanup turns.
    pub fn stores_due(&mut self) -> Vec<String> {
        let mut due = Vec::new();
        for entry in self.entries.values_mut() {
            match entry.life {
                StoreLife::Releasing if entry.released() => {
                    entry.holds.clear();
                    entry.life = StoreLife::Removing { attempt: 1 };
                    due.push(entry.store.clone());
                }
                StoreLife::Releasing => entry.waited += 1,
                StoreLife::Retrying { attempt } => {
                    entry.life = StoreLife::Removing { attempt };
                    due.push(entry.store.clone());
                }
                StoreLife::Open | StoreLife::Removing { .. } => {}
            }
        }
        due
    }

    /// **Whether a later turn is owed**: a refused store waits for one, and a store being let go
    /// of whose hold still stands has cleanup turns left ([`STORE_CLEANUP_TURNS`]).
    #[must_use]
    pub fn wants_a_turn(&self) -> bool {
        self.entries.values().any(|entry| match entry.life {
            StoreLife::Retrying { .. } => true,
            StoreLife::Releasing => entry.waited < STORE_CLEANUP_TURNS,
            StoreLife::Open | StoreLife::Removing { .. } => false,
        })
    }

    /// **WebKit answered the removal of `store`.**
    pub fn store_answered(&mut self, store: &str, outcome: Result<(), String>) -> StoreNext {
        let Some((profile, attempt)) = self.entries.iter().find_map(|(profile, entry)| match entry
            .life
        {
            StoreLife::Removing { attempt } if entry.store == store => {
                Some((profile.clone(), attempt))
            }
            _ => None,
        }) else {
            return StoreNext::Unknown;
        };
        match outcome {
            Ok(()) => {
                let entry = self.entries.remove(&profile).expect("found above");
                self.removed.insert(entry.store);
                StoreNext::Removed {
                    record: entry.record,
                    answer: entry.answer,
                }
            }
            Err(_) if attempt < STORE_REMOVAL_TRIES => {
                if let Some(entry) = self.entries.get_mut(&profile) {
                    entry.life = StoreLife::Retrying {
                        attempt: attempt + 1,
                    };
                }
                StoreNext::Again(store.to_owned())
            }
            Err(why) => {
                let entry = self.entries.remove(&profile).expect("found above");
                StoreNext::Left {
                    record: entry.record,
                    answer: entry.answer,
                    why,
                }
            }
        }
    }

    /// Where `profile`'s store is, if the book has it — a test's look.
    #[must_use]
    pub fn store_life(&self, profile: &BrowserProfile) -> Option<StoreLife> {
        self.entries.get(profile).map(|entry| entry.life)
    }

    /// Whether this process removed `store` — it is never opened again.
    #[must_use]
    pub fn was_removed(&self, store: &str) -> bool {
        self.removed.contains(store)
    }
}

// ── The platform's half, and the order it is carried out in ────────────────

/// **What the platform does for the book** — WebKit's calls, the loop's later turn, the record's
/// deletion and a diagnostics line. The order they are asked in is this module's
/// ([`pump_stores`], [`answer_store`], [`remove_store`], [`sweep_stores`]): the macOS arm
/// implements the calls, a test stands in for them, with an engine that may answer inside the
/// call. The book is never borrowed across one of them.
pub trait StoreEffects {
    /// Whether the engine has the stores (`browser_profile_stores_available`): asked at the
    /// removal boundary too, so a recovered deletion on a Mac without them calls nothing.
    fn stores_available(&self) -> bool;
    /// Ask the engine to remove `store`, the engine made ready first (its first object exists);
    /// the answer comes back through [`answer_store`], perhaps before this returns.
    fn ask_removal(&self, store: &str);
    /// A later turn of the window thread's loop — the scheduled one, which runs [`pump_stores`].
    fn next_turn(&self);
    /// A removed Blank's record, deleted off the window thread.
    fn record_removed(&self, record: PathBuf);
    /// A line for the diagnostics, with no store identifier in it.
    fn say(&self, line: String);
}

/// **The first asks, made at once** — a removal begun, the sweep, a page's own turn: each store
/// released and never asked for is asked for now ([`StoreBook::first_asks`]); retries and cleanup
/// checks wait for the scheduled turn, which is asked for while one is owed.
pub fn ask_first(book: &RefCell<StoreBook>, effects: &dyn StoreEffects) {
    let due = book.borrow_mut().first_asks();
    for store in &due {
        effects.ask_removal(store);
    }
    if book.borrow().wants_a_turn() {
        effects.next_turn();
    }
}

/// **One scheduled turn of the stores** — only the turn [`StoreEffects::next_turn`] asked for:
/// every store due now is asked for, refused ones again, held ones counted a cleanup turn, and a
/// later turn is asked for while one is owed ([`StoreBook::wants_a_turn`]).
pub fn pump_stores(book: &RefCell<StoreBook>, effects: &dyn StoreEffects) {
    let due = book.borrow_mut().stores_due();
    for store in &due {
        effects.ask_removal(store);
    }
    if book.borrow().wants_a_turn() {
        effects.next_turn();
    }
}

/// **The engine answered the removal of `store`**: removed — the record deleted, the deletion
/// told; refused with tries left — a later turn asks again; refused for the last time — left,
/// said, and the deletion told why.
pub fn answer_store(
    book: &RefCell<StoreBook>,
    store: &str,
    outcome: Result<(), String>,
    effects: &dyn StoreEffects,
) {
    let next = book.borrow_mut().store_answered(store, outcome);
    match next {
        StoreNext::Again(_) => effects.next_turn(),
        StoreNext::Removed { record, answer } => {
            if let Some(record) = record {
                effects.record_removed(record);
            }
            if let Some(answer) = answer {
                answer(Ok(()));
            }
        }
        StoreNext::Left {
            record,
            answer,
            why,
        } => {
            effects.say(format!(
                "web: a browser profile's store was not removed ({}): {why}",
                if record.is_some() {
                    "left to the next start"
                } else {
                    "its deletion can be asked again"
                }
            ));
            if let Some(answer) = answer {
                answer(Err(why));
            }
        }
        StoreNext::Unknown => {}
    }
}

/// **Remove the named profile `profile`'s store `store`**, for its deletion, and tell `answer`
/// how it ended. Refused and told at once — nothing asked of the engine — where the engine has no
/// stores, and while a page of this process is on the store.
pub fn remove_store(
    book: &RefCell<StoreBook>,
    profile: &BrowserProfile,
    store: &str,
    answer: StoreAnswer,
    effects: &dyn StoreEffects,
) {
    if !effects.stores_available() {
        answer(Err(
            EnvironmentRefusal::NotOnThisPlatform(profile.clone()).to_string()
        ));
        return;
    }
    let begun = book
        .borrow_mut()
        .begin_store_removal(profile, store, answer);
    match begun {
        Ok(()) => ask_first(book, effects),
        Err((refusal, answer)) => answer(Err(refusal.to_string())),
    }
}

/// **A process's start as the system answered it**: its start instant, `None` for a process
/// that does not run, or why the system could not say.
pub type ProcessStart = Result<Option<u64>, String>;

/// **Whether a record's Folio still runs, from the system's answer about its pid** (Codex review
/// of ticket 14, item 2): running at the recorded instant is `Alive`; no process, or another one
/// under that pid, is `Dead`; an answer the system could not give (refused, short) is `Unknown`,
/// and the sweep leaves the record and its store — a failed look never authorises a removal.
#[must_use]
pub fn liveness_from(started: ProcessStart, folio: ProcessIdentity) -> SweepLiveness {
    match started {
        Ok(Some(created)) if created == folio.created => SweepLiveness::Alive,
        Ok(_) => SweepLiveness::Dead,
        Err(why) => SweepLiveness::Unknown(why),
    }
}

/// **The start's sweep carried out**: planned from `records`, `named` and the engine's `listed`
/// ([`plan_store_sweep`]); each store to remove made `Releasing` in the book and removed by the
/// pump that follows; what was done said by counts.
pub fn sweep_stores(
    book: &RefCell<StoreBook>,
    records: Vec<(PathBuf, Result<BlankStoreRecord, String>)>,
    named: &BTreeSet<String>,
    listed: &BTreeSet<String>,
    liveness: &dyn Fn(ProcessIdentity) -> SweepLiveness,
    effects: &dyn StoreEffects,
) {
    let sweep = plan_store_sweep(records, named, listed, liveness);
    let removing = sweep
        .remove
        .into_iter()
        .filter(|(id, store, record)| {
            book.borrow_mut()
                .sweep_store(&BrowserProfile::Blank(id.clone()), store, record.clone())
        })
        .count();
    if removing > 0 {
        effects.say(format!(
            "web: {removing} Blank browser store(s) a Folio that stopped left behind are being removed"
        ));
    }
    if !sweep.another_instance.is_empty() {
        effects.say(format!(
            "web: {} Blank browser store(s) of a Folio still running were left alone",
            sweep.another_instance.len()
        ));
    }
    for (_, why) in &sweep.left {
        effects.say(format!(
            "web: a Blank browser store's record was left: {why}"
        ));
    }
    if sweep.unnamed > 0 {
        effects.say(format!(
            "web: {} browser store(s) no record of this data folder names were left alone",
            sweep.unnamed
        ));
    }
    ask_first(book, effects);
}

// ── A Blank's cleanup record ────────────────────────────────────────────────

const BLANK_STORE_RECORD_HEAD: &str = "folio-blank-store 1";

/// **What a Blank pane's store owes if Folio dies before the pane closes**: written before the
/// store is first made, removed only once the store is (BMI §3, *After Folio's own crash*; the
/// macOS shape of [`crate::BlankRecord`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlankStoreRecord {
    /// The Blank profile's id.
    pub id: String,
    /// Its store's identifier.
    pub store: String,
    /// The Folio instance that wrote it.
    pub folio: ProcessIdentity,
}

impl BlankStoreRecord {
    /// The record's text: one fact per line.
    ///
    /// # Errors
    ///
    /// An id or a store that would break a line, or is empty.
    pub fn store_record_text(&self) -> Result<String, String> {
        if [self.id.as_str(), self.store.as_str()]
            .iter()
            .any(|text| text.is_empty() || text.contains(['\n', '\r', ' ']))
        {
            return Err("a Blank store's record line would break".to_owned());
        }
        Ok(format!(
            "{BLANK_STORE_RECORD_HEAD}\nid {}\nstore {}\nfolio {} {}\n",
            self.id, self.store, self.folio.pid, self.folio.created
        ))
    }

    /// The record `text` says, or why it is not one.
    ///
    /// # Errors
    ///
    /// A text that is not a record of this shape: the sweep leaves it, and its store, alone.
    pub fn read_store_record(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        if lines.next() != Some(BLANK_STORE_RECORD_HEAD) {
            return Err("not a Blank store's cleanup record".to_owned());
        }
        let (mut id, mut store, mut folio) = (None, None, None);
        for line in lines {
            let (key, rest) = line
                .split_once(' ')
                .ok_or_else(|| format!("a line with no value: {line}"))?;
            let taken = match key {
                "id" => id.replace(rest.to_owned()).is_some(),
                "store" => store.replace(rest.to_owned()).is_some(),
                "folio" => {
                    let (pid, created) = rest
                        .split_once(' ')
                        .ok_or_else(|| format!("a process line without its time: {rest}"))?;
                    folio
                        .replace(ProcessIdentity {
                            pid: pid.parse().map_err(|_| format!("a process id: {pid}"))?,
                            created: created
                                .parse()
                                .map_err(|_| format!("a creation time: {created}"))?,
                        })
                        .is_some()
                }
                other => return Err(format!("an unknown line: {other}")),
            };
            if taken {
                return Err(format!("a line twice: {key}"));
            }
        }
        Ok(Self {
            id: id.ok_or("no id")?,
            store: store.ok_or("no store")?,
            folio: folio.ok_or("no Folio instance")?,
        })
    }
}

// ── The start's sweep ───────────────────────────────────────────────────────

/// **What the start's sweep does** — decided from this data folder's records alone.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StoreSweep {
    /// Blank stores whose Folio is gone, with the record each is deleted after: `(profile id,
    /// store, record)`.
    pub remove: Vec<(String, String, PathBuf)>,
    /// Records of a Folio instance still running: left alone.
    pub another_instance: Vec<PathBuf>,
    /// Records left, with why: unreadable, or their Folio could not be asked.
    pub left: Vec<(PathBuf, String)>,
    /// **How many stores the application's store area lists that no record of this data folder
    /// names**: left, and said by their count only (another data folder's, or a Folio's that
    /// lost its records).
    pub unnamed: usize,
}

/// **The start's sweep, through this data folder's records only** (the coordinator's ruling Q1,
/// 2026-12-05): a Blank record whose Folio is gone has its store removed and then the record; a
/// record of a Folio still running, or one whose Folio cannot be asked, is left; an identifier
/// that `listed` holds and no record names — not a Blank record's, not a named profile's in
/// `named` — is counted and never removed, because another data folder's Folio may be showing
/// its pages (a removal from one process deletes a store live in another). A named profile
/// marked for deletion is not the sweep's: the profiles' own start begins its removal again.
pub fn plan_store_sweep(
    records: Vec<(PathBuf, Result<BlankStoreRecord, String>)>,
    named: &BTreeSet<String>,
    listed: &BTreeSet<String>,
    liveness: &dyn Fn(ProcessIdentity) -> SweepLiveness,
) -> StoreSweep {
    let mut sweep = StoreSweep::default();
    let mut recorded = BTreeSet::new();
    for (path, record) in records {
        match record {
            Err(why) => sweep.left.push((path, why)),
            Ok(record) => {
                recorded.insert(record.store.clone());
                match liveness(record.folio) {
                    SweepLiveness::Dead => sweep.remove.push((record.id, record.store, path)),
                    SweepLiveness::Alive => sweep.another_instance.push(path),
                    SweepLiveness::Unknown(why) => sweep.left.push((path, why)),
                }
            }
        }
    }
    sweep.unnamed = listed
        .iter()
        .filter(|store| !recorded.contains(*store) && !named.contains(*store))
        .count();
    sweep
}

/// **The records under the Blank `root`**: each `*.record` file read, unreadable ones with why.
/// A root that does not exist holds none. On a worker (`worker`): the window thread reads no disk,
/// so the start's sweep is handed what this read.
#[must_use]
pub fn read_blank_store_records(
    worker: &crate::admission::WorkerCtx,
    root: &Path,
) -> Vec<(PathBuf, Result<BlankStoreRecord, String>)> {
    let _ = worker;
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut records: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "record")
        })
        .map(|path| {
            let record = std::fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| BlankStoreRecord::read_store_record(&text));
            (path, record)
        })
        .collect();
    records.sort_by(|(a, _), (b, _)| a.cmp(b));
    records
}

#[cfg(test)]
#[path = "browser_stores_tests.rs"]
mod tests;
