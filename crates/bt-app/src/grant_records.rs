//! **`grants.json`'s owner: the *Always allow* answers, kept** (0.5.0 T-05-CARD; C5,
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, "the note" below).
//!
//! The grant door's persistent half, out of `Runtime`: the window reads the table, it does not own
//! it. One row per answer, keyed as Q35 ruled (2026-11-30) — the agent program, its configuration
//! root, the typed resource id and the operation class — with the resource's generation and the
//! time ([`bt_persist::GrantRecordV1`]); no secret.
//!
//! - **Read at start** ([`GrantStore::open`]) on the house's fallback chain: no file is no grant;
//!   a file that is damaged, from a newer build, holds a row of a kind this build does not know or
//!   two rows under one key is kept beside itself (the house's rejected-copy rule) and **refused**:
//!   it stands for no grant at all, the card offers no *Always allow*, and nothing is written over
//!   it, until a read finds a file that reads — the read is refused whole rather than read in part.
//! - **Followed live** as the four hand-editable documents are: the storage watch's pass reads it
//!   again ([`GrantStore::ask_reread`]), a write that meets an edit beside it is the drain's
//!   conflict road, and the merged table is the one in force at once
//!   ([`GrantStore::answers_heard`]). A grant the file took away or changed is handed to the
//!   revocation owner ([`GrantStore::hand_withdrawn_grants`]); a file refused mid-run refuses
//!   every grant until it reads again — whether a re-read finds it or a write's answer does (a
//!   precondition that saw it, or an exchange it crossed, which puts it back under its name).
//! - **Written on the storage worker** as the hand-editable documents are
//!   ([`crate::document_request::DocumentState`]): one writer of record, one write in flight, a
//!   write landed only over the bytes the store last knew, an update's trial holding it back
//!   ([`crate::update_trial::Writer::Grants`]). A file changed beside Folio is merged by the rows'
//!   keys ([`merge_grants`]).
//! - **Saved means the file holds it** ([`GrantStore::listed`]): a row the person added or
//!   revoked is not shown as saved before the write that carries it has landed (the note's §5).
//! - **Revoke** ([`GrantStore::revoke_grant`]) takes every row of the key out of the table at once,
//!   so nothing new is admitted under it, hands the table to the worker, and tells the grant door's
//!   hook ([`EndsAccess`]), which ends what is in flight under it (ticket 22).
//!
//! What a row stands for is the grant door's rule, not this file's: a row is used only for a
//! request it may stand for ([`bt_workbench::grant::GrantRequest::may_use_a_grant`] — the same key,
//! the current generation, and never for a social resource or an operation asked every time).

use std::path::{Path, PathBuf};

use bt_persist::{
    GrantOperationV1, GrantRecordV1, GrantResourceKindV1, GrantResourceV1, GrantsV1, ReadReport,
    read_grants, read_grants_keeping_bytes,
};
use bt_workbench::grant::{
    AlwaysRecord, ConfigRoot, Generation, GrantKey, GrantRequest, OperationClass, ProgramName,
    ResourceId, ResourceKind,
};
use bt_workbench::tool_face::source_envelope::ToolReply;
use bt_workbench::tool_face::{OperationId, ToolFace, ToolHost};

use crate::document_request::{DocumentState, StoreAnswer};
use crate::persist::{InAdmissionOrder, Revision, StorageLane, StorageMark};

/// The name the grant file wears on disk.
pub(crate) const GRANTS_FILE_NAME: &str = "grants.json";

/// **What ends the access a revoked grant admitted** — the grant door's hook (ticket 22): the
/// calls queued and running under it, the hosted instances it started, the named-profile panes it
/// opened. Called once per revoke, after the row has left the table.
pub(crate) trait EndsAccess {
    /// `key`'s grant was revoked: end what it admitted.
    fn revoked_access(&mut self, key: &GrantKey);
}

/// **The grant door's end of a revoke** (T-05-GRANT-DOOR): the tool face ends every call queued or
/// running under the key `outcome_unknown:revoked` — its agent told *cancelled; the other side may
/// already have acted* — and refuses the next; its host is asked to stop the hosted instances and
/// close the named-profile panes the grant admitted. What each ended call's agent is told waits in
/// [`Self::ended`] for the transport that carries it.
pub(crate) struct RevokeAtFace<'a, H: ToolHost> {
    pub(crate) face: &'a mut ToolFace,
    pub(crate) host: &'a mut H,
    /// Each call the revoke ended, with its reply, in the order the face ended them.
    pub(crate) ended: Vec<(OperationId, ToolReply)>,
}

impl<H: ToolHost> EndsAccess for RevokeAtFace<'_, H> {
    fn revoked_access(&mut self, key: &GrantKey) {
        let ended = self.face.revoke_access(self.host, key);
        self.ended.extend(ended);
    }
}

/// **One row of the table as Settings ▸ Agents lists it** ([`GrantStore::listed`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListedGrant {
    pub(crate) key: GrantKey,
    pub(crate) state: ListedState,
}

/// Where a listed row stands against the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ListedState {
    /// In force, and the file holds it.
    Saved,
    /// In force; the write that carries it has not landed.
    Saving,
    /// Revoked; the write that takes it out has not landed.
    Revoking,
}

/// **`grants.json`: the table, and when it reaches the disk.**
pub(crate) struct GrantStore {
    document: DocumentState<GrantsV1>,
    /// Why the file on disk was not usable, if it was not: said once.
    fault: Option<String>,
    /// **The file on disk is refused** — damaged, from a newer build, holding a row this build
    /// has no name for or two rows under one key, or not readable at all: it stands for no grant,
    /// nothing is recorded and nothing is written over it, until a read finds a file that reads
    /// (the note's §5, *`grants.json` is written safely*). At start, or when a re-read meets it.
    refused: bool,
    /// **Keys whose grant the file took away or changed** since the table last stood — an edit
    /// beside Folio, a deleted file, a file refused mid-run — waiting for the revocation owner
    /// ([`Self::hand_withdrawn_grants`]). Each key once.
    withdrawn: Vec<GrantKey>,
    /// **Keys revoked from this process whose removal the file has not settled** (0.5.0
    /// T-05-AGENTS-PAGE, Codex's review P1-2): a revoke pressed while the row's own add is still
    /// on its way leaves the key in neither the table nor the file's last known revision, and the
    /// add may yet land before the removal does. The key stays here until no write of the document
    /// is in flight or owed and the file is known not to hold it, so Settings lists it as being
    /// revoked, never as gone, while a write that restores it may still land.
    revoked: Vec<GrantKey>,
}

impl GrantStore {
    /// **Read `grants.json` at start**, its writes on `lane`.
    pub(crate) fn open(lane: StorageLane) -> Self {
        let dir = crate::persist::storage_dir();
        crate::persist::make_data_folder(&dir);
        Self::at_on(dir.join(GRANTS_FILE_NAME), lane)
    }

    /// The storage lane this store's requests go to — a test's look at where a harness put it.
    #[cfg(test)]
    pub(crate) fn lane(&self) -> &StorageLane {
        self.document.lane()
    }

    /// The same store over a named file.
    pub(crate) fn at_on(path: PathBuf, lane: StorageLane) -> Self {
        let (file, report, bytes) =
            read_grants_keeping_bytes(&path, crate::update_trial::keeping());
        crate::update_trial::owe_copy(&report, &path, keep_grants);
        let writer_of_record = crate::persist::is_writer_of_document(&path);
        let refused = matches!(report, ReadReport::FellBackToDefaults { .. });
        let fault = crate::persist::read_fault(
            &report,
            GRANTS_FILE_NAME,
            writer_of_record,
            crate::i18n::grants_file_unreadable,
        );
        let mut document = DocumentState::opened(
            GRANTS_FILE_NAME,
            path,
            Revision::opened(file, bytes),
            writer_of_record,
            crate::update_trial::Writer::Grants,
            lane,
        );
        document.withhold_writes(refused);
        // An edit that will not read and crosses a write goes back under the file's name: a
        // refused file is never left with Folio's bytes over it.
        document.put_back_unreadable_edits();
        Self {
            document,
            fault,
            refused,
            withdrawn: Vec::new(),
            revoked: Vec::new(),
        }
    }

    /// [`Self::at_on`], with a worker of its own.
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf) -> Self {
        Self::at_on(path, StorageLane::of_its_own())
    }

    /// The document half, for a test to look into.
    #[cfg(test)]
    pub(crate) fn document(&mut self) -> &mut DocumentState<GrantsV1> {
        &mut self.document
    }

    /// Take the read fault, or a write's that stopped landing, once.
    pub(crate) fn take_fault(&mut self) -> Option<String> {
        self.fault.take().or_else(|| self.document.take_fault())
    }

    /// **Whether an *Always allow* can be kept now**: `false` while the file on disk is refused —
    /// the card then offers Allow and Deny only, and every request is asked.
    pub(crate) fn keeps_grants(&self) -> bool {
        !self.refused
    }

    /// **Whether a recorded grant stands for `request`**: a row keyed as the request would be
    /// recorded, given under the resource's current generation — and never for a request an
    /// *Always allow* is barred from ([`GrantRequest::may_use_a_grant`]), nor while the file is
    /// refused.
    pub(crate) fn grant_matches(&self, request: &GrantRequest) -> bool {
        !self.refused
            && self.document.projection().grants.iter().any(|row| {
                key_of_grant_row(row).is_some_and(|key| {
                    request.may_use_a_grant(&key, Generation::new(row.generation))
                })
            })
    }

    /// **Record an *Always allow*** given at `granted_at` (seconds since 1970): the row replaces
    /// the one of the same key — a grant of an older generation included — and the table goes to
    /// the worker. Nothing while the file is refused. Answers whether the table changed.
    pub(crate) fn record_always(&mut self, always: &AlwaysRecord, granted_at: u64) -> bool {
        if self.refused {
            return false;
        }
        let row = grant_row_of(always, granted_at);
        self.revoked.retain(|held| *held != always.key);
        let mut next = self.document.projection().clone();
        next.grants.retain(|held| held.key() != row.key());
        next.grants.push(row);
        self.document.store(next, false)
    }

    /// **Revoke**: the row of `key` leaves the table at once, the table goes to the worker, and
    /// `ends` is told so it ends what the grant admitted. Answers whether a row was there.
    pub(crate) fn revoke_grant(&mut self, key: &GrantKey, ends: &mut dyn EndsAccess) -> bool {
        let mut next = self.document.projection().clone();
        let before = next.grants.len();
        next.grants
            .retain(|row| key_of_grant_row(row).is_none_or(|held| held != *key));
        if next.grants.len() == before {
            return false;
        }
        self.document.store(next, false);
        if !self.revoked.contains(key) {
            self.revoked.push(key.clone());
        }
        ends.revoked_access(key);
        true
    }

    /// **Whether the file holds what the table says about `key`** — the row there, or its revoke
    /// landed. A row is shown as saved, and a revoke as done, only when this answers `true`; never
    /// while the file is refused. The page reads the same rule for every row at once through
    /// [`Self::listed`]; this one-key form is the tests'.
    #[cfg(test)]
    pub(crate) fn is_grant_saved(&self, key: &GrantKey) -> bool {
        let row = |grants: &GrantsV1| -> Option<GrantRecordV1> {
            grants
                .grants
                .iter()
                .find(|row| key_of_grant_row(row).is_some_and(|held| held == *key))
                .cloned()
        };
        !self.refused && row(self.document.projection()) == row(&self.document.revision().document)
    }

    /// **The table as Settings ▸ Agents lists it** (0.5.0 T-05-AGENTS-PAGE), read each time it is
    /// drawn: every row in force, *saved* once the file holds it, *saving* until then; and, as
    /// *revoking*, every row the file still holds that the table no longer does and every key
    /// revoked here whose removal the file has not settled — a revoke pressed before its row's add
    /// landed included, so the page never shows a grant as gone while a write that restores it
    /// may still land (Codex's review P1-2). Nothing while the file is refused: it stands for no
    /// grant, and the page says so. A row with no key (an empty program, root or id) stands for
    /// nothing and is not listed. The two documents are indexed by key once per call (P2-9).
    pub(crate) fn listed(&self) -> Vec<ListedGrant> {
        if self.refused {
            return Vec::new();
        }
        let in_force = &self.document.projection().grants;
        let on_file: std::collections::HashMap<_, &GrantRecordV1> = self
            .document
            .revision()
            .document
            .grants
            .iter()
            .map(|row| (row.key(), row))
            .collect();
        let forced: std::collections::HashSet<_> =
            in_force.iter().map(GrantRecordV1::key).collect();
        let mut listed: Vec<ListedGrant> = in_force
            .iter()
            .filter_map(|row| {
                let key = key_of_grant_row(row)?;
                let saved = on_file.get(&row.key()).is_some_and(|held| *held == row);
                Some(ListedGrant {
                    state: if saved {
                        ListedState::Saved
                    } else {
                        ListedState::Saving
                    },
                    key,
                })
            })
            .collect();
        for row in &self.document.revision().document.grants {
            if !forced.contains(&row.key())
                && let Some(key) = key_of_grant_row(row)
            {
                listed.push(ListedGrant {
                    key,
                    state: ListedState::Revoking,
                });
            }
        }
        if self.document.write_in_flight() {
            // The keys already listed, once, so the pending revokes add only the rest (Codex's
            // second pass, P2-6: no scan of the list per key).
            let mut shown: std::collections::HashSet<GrantKey> =
                listed.iter().map(|row| row.key.clone()).collect();
            for key in &self.revoked {
                if shown.insert(key.clone()) {
                    listed.push(ListedGrant {
                        key: key.clone(),
                        state: ListedState::Revoking,
                    });
                }
            }
        }
        listed
    }

    /// **The revokes the file has settled are let go** — no write in flight or owed: what the file
    /// holds is then what the table says, and the rows are listed from the two alone.
    fn settle_revoked(&mut self) {
        if !self.document.write_in_flight() {
            self.revoked.clear();
        }
    }

    /// **Ask for the file to be read again, because the storage watch heard it** — the four
    /// hand-editable documents' road ([`crate::pins::PinsStore::ask_reread`]), on the same clock.
    pub(crate) fn ask_reread(&mut self) {
        self.document.ask_read();
    }

    /// How many writes of this document the reader has asked for
    /// (`storage_watch::StorageWatch::advance`).
    pub(crate) fn write_generation(&self) -> u64 {
        self.document.write_generation()
    }

    /// **Its answers below the drain's `mark`** (`App::storage_answers`), each with its place in
    /// admission order.
    pub(crate) fn answered(
        &mut self,
        mark: &StorageMark,
    ) -> Vec<(InAdmissionOrder, StoreAnswer<GrantsV1>)> {
        self.document.answered(mark)
    }

    /// Hear one answer [`Self::answered`] took, in the drain's order.
    pub(crate) fn hear(&mut self, answer: StoreAnswer<GrantsV1>) {
        self.document.hear(answer);
    }

    /// **The drain has heard every answer it took** — a write's conflict and a re-read alike:
    ///
    /// - a file changed beside Folio is merged by the rows' keys ([`merge_grants`]);
    /// - a re-read that found the file refused refuses it: no grant stands, nothing is written;
    ///   one that found a file that reads lets the refusal go;
    /// - **the merged table is what is in force** from here — the projection every lookup reads;
    /// - every key whose grant left or changed is kept for the revocation owner;
    /// - what is owed is sent, unless the file is refused.
    pub(crate) fn answers_heard(&mut self) {
        self.settle_revoked();
        let news = self.document.take_news();
        let before = self.document.projection().clone();
        let _ = self.document.merge_stored(merge_grants);
        match news.unreadable {
            Some(true) => {
                if !std::mem::replace(&mut self.refused, true) {
                    self.fault = Some(crate::i18n::grants_file_unreadable(GRANTS_FILE_NAME));
                }
            }
            Some(false) if self.revision_reads() => self.refused = false,
            Some(false) | None => {}
        }
        let in_force = if self.refused {
            GrantsV1::default()
        } else {
            self.document.desired().clone()
        };
        self.document.project(in_force);
        self.withdraw_what_left(&before);
        self.document.withhold_writes(self.refused);
        self.document.answers_heard();
    }

    /// Whether the bytes the file is known to hold read — no file reads as no grant.
    fn revision_reads(&self) -> bool {
        self.document
            .revision()
            .bytes
            .as_ref()
            .is_none_or(|bytes| bt_persist::parse_grants(bytes).is_ok())
    }

    /// Every key of `before` whose row is not in force as it was, kept once for the revocation
    /// owner.
    fn withdraw_what_left(&mut self, before: &GrantsV1) {
        for row in &before.grants {
            if self.document.projection().grants.contains(row) {
                continue;
            }
            if let Some(key) = key_of_grant_row(row)
                && !self.withdrawn.contains(&key)
            {
                self.withdrawn.push(key);
            }
        }
    }

    /// **Revoke from Settings ▸ Agents** (0.5.0 T-05-AGENTS-PAGE, the coordinator's ruling Q1): the
    /// row of `key` leaves the table at once, as [`Self::revoke_grant`] takes it, and the key waits
    /// beside the ones the file took away for the revocation owner — the tool face, which the turn
    /// that follows the press hands it to through `RevokeAtFace` (`FolioApp::serve_tools_turn`), so
    /// the calls in flight under it end on that turn. The page cannot hold the face: the face's host
    /// is every window's. Answers whether a row was there.
    pub(crate) fn revoke_for_the_face(&mut self, key: &GrantKey) -> bool {
        struct ToTheFace(Vec<GrantKey>);
        impl EndsAccess for ToTheFace {
            fn revoked_access(&mut self, key: &GrantKey) {
                self.0.push(key.clone());
            }
        }
        let mut owed = ToTheFace(Vec::new());
        let revoked = self.revoke_grant(key, &mut owed);
        for key in owed.0 {
            if !self.withdrawn.contains(&key) {
                self.withdrawn.push(key);
            }
        }
        revoked
    }

    /// **The grants the file took away or changed, handed to the revocation owner**: `ends` is
    /// told each key once, as a revoke tells it, so what the grant admitted ends. Nothing new is
    /// admitted under them already — the table in force no longer holds them.
    pub(crate) fn hand_withdrawn_grants(&mut self, ends: &mut dyn EndsAccess) {
        for key in std::mem::take(&mut self.withdrawn) {
            ends.revoked_access(&key);
        }
    }

    /// **This store alone, drained below its lane's mark and heard** — the application's drain
    /// (`App::storage_answers`, then [`Self::answers_heard`]) for a test that holds one store.
    #[cfg(test)]
    pub(crate) fn drain_alone(&mut self) {
        let mark = self.document.lane().drain_mark();
        for (_, answer) in self.document.answered(&mark) {
            self.document.hear(answer);
        }
        self.answers_heard();
    }

    /// Whether a re-read is still to be answered, for a test to wait on.
    #[cfg(test)]
    pub(crate) fn reading(&self) -> bool {
        self.document.reading()
    }

    /// The keys waiting for the revocation owner, for a test to read.
    #[cfg(test)]
    pub(crate) fn withdrawn_grants(&self) -> &[GrantKey] {
        &self.withdrawn
    }

    /// **An update's trial was committed: the table as it stands is handed over.**
    pub(crate) fn release_trial(&mut self) {
        self.document.send_owed();
    }
}

/// **The merge of a `grants.json` changed beside Folio** — by the rows' keys, three ways: what the
/// file holds, with every row Folio added since `base` laid over it and every row Folio revoked
/// since `base` taken out. A row the person removed by hand stays removed; one Folio revoked never
/// comes back from the file.
pub(crate) fn merge_grants(base: &GrantsV1, ours: &GrantsV1, theirs: &GrantsV1) -> (GrantsV1, ()) {
    let mut merged = theirs.clone();
    let held =
        |grants: &GrantsV1, row: &GrantRecordV1| grants.grants.iter().any(|other| other == row);
    let keyed = |grants: &GrantsV1, row: &GrantRecordV1| {
        grants.grants.iter().any(|other| other.key() == row.key())
    };
    for row in &base.grants {
        if !keyed(ours, row) {
            merged.grants.retain(|other| other.key() != row.key());
        }
    }
    for row in &ours.grants {
        if !held(base, row) {
            merged.grants.retain(|other| other.key() != row.key());
            merged.grants.push(row.clone());
        }
    }
    (merged, ())
}

/// `grants.json` read again with a refused file's copy kept — what an update's trial owed it
/// (`update_trial::owe_copy`).
fn keep_grants(path: &Path) {
    let _ = read_grants(path);
}

/// **A row's key in the domain's words**, `None` for a row whose program, root or id is empty —
/// which stands for nothing.
fn key_of_grant_row(row: &GrantRecordV1) -> Option<GrantKey> {
    Some(GrantKey {
        program: ProgramName::recognised(&row.program)?,
        root: ConfigRoot::resolved(&row.root)?,
        resource: ResourceId::new(resource_kind_of_row(row.resource.kind), &row.resource.id)?,
        class: operation_class_of_row(row.operation),
    })
}

/// **The row an *Always allow* writes.**
fn grant_row_of(always: &AlwaysRecord, granted_at: u64) -> GrantRecordV1 {
    let key = &always.key;
    GrantRecordV1 {
        program: key.program.as_str().to_owned(),
        root: key.root.as_str().to_owned(),
        resource: GrantResourceV1 {
            kind: kind_spelled(key.resource.kind()),
            id: key.resource.id().to_owned(),
        },
        generation: always.generation.get(),
        operation: class_spelled(key.class),
        granted_at,
    }
}

const fn resource_kind_of_row(kind: GrantResourceKindV1) -> ResourceKind {
    match kind {
        GrantResourceKindV1::Tier => ResourceKind::Tier,
        GrantResourceKindV1::Profile => ResourceKind::Profile,
        GrantResourceKindV1::Mail => ResourceKind::Mail,
        GrantResourceKindV1::Calendar => ResourceKind::Calendar,
        GrantResourceKindV1::Server => ResourceKind::Server,
    }
}

const fn kind_spelled(kind: ResourceKind) -> GrantResourceKindV1 {
    match kind {
        ResourceKind::Tier => GrantResourceKindV1::Tier,
        ResourceKind::Profile => GrantResourceKindV1::Profile,
        ResourceKind::Mail => GrantResourceKindV1::Mail,
        ResourceKind::Calendar => GrantResourceKindV1::Calendar,
        ResourceKind::Server => GrantResourceKindV1::Server,
    }
}

const fn operation_class_of_row(operation: GrantOperationV1) -> OperationClass {
    match operation {
        GrantOperationV1::Read => OperationClass::Read,
        GrantOperationV1::Operate => OperationClass::Operate,
        GrantOperationV1::Write => OperationClass::Write,
    }
}

const fn class_spelled(class: OperationClass) -> GrantOperationV1 {
    match class {
        OperationClass::Read => GrantOperationV1::Read,
        OperationClass::Operate => GrantOperationV1::Operate,
        OperationClass::Write => GrantOperationV1::Write,
    }
}

#[cfg(test)]
#[path = "grant_records_tests.rs"]
mod grant_records_tests;

#[cfg(test)]
#[path = "grants_followed_tests.rs"]
mod grants_followed_tests;
