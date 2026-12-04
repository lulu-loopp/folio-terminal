//! **`grants.json`'s owner: the *Always allow* answers, kept** (0.5.0 T-05-CARD; C5,
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, "the note" below).
//!
//! The grant door's persistent half, out of `Runtime`: the window reads the table, it does not own
//! it. One row per answer, keyed as Q35 ruled (2026-11-30) — the agent program, its configuration
//! root, the typed resource id and the operation class — with the resource's generation and the
//! time ([`bt_persist::GrantRecordV1`]); no secret.
//!
//! - **Read at start** ([`GrantStore::open`]) on the house's fallback chain: no file is no grant;
//!   a file that is damaged, from a newer build, or holds a row of a kind this build does not know
//!   is kept beside itself (the house's rejected-copy rule) and stands for no grant at all, so every
//!   card is asked again until it is fixed — the read is refused whole rather than read in part.
//! - **Written on the storage worker** as the hand-editable documents are
//!   ([`crate::document_request::DocumentState`]): one writer of record, one write in flight, a
//!   write landed only over the bytes the store last knew, an update's trial holding it back
//!   ([`crate::update_trial::Writer::Grants`]). A file changed beside Folio is merged by the rows'
//!   keys ([`merge_grants`]).
//! - **Saved means the file holds it** ([`GrantStore::is_grant_saved`]): a row the person added or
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
    GrantOperationV1, GrantRecordV1, GrantResourceKindV1, GrantResourceV1, GrantsV1, read_grants,
    read_grants_keeping_bytes,
};
use bt_workbench::grant::{
    AlwaysRecord, ConfigRoot, Generation, GrantKey, GrantRequest, OperationClass, ProgramName,
    ResourceId, ResourceKind,
};

use crate::document_request::{DocumentState, StoreAnswer};
use crate::persist::{InAdmissionOrder, Revision, StorageLane, StorageMark};

/// The name the grant file wears on disk.
pub(crate) const GRANTS_FILE_NAME: &str = "grants.json";

/// **What ends the access a revoked grant admitted** — the grant door's hook (ticket 22): the
/// calls queued and running under it, the hosted instances it started, the named-profile panes it
/// opened. Called once per revoke, after the row has left the table.
#[allow(
    dead_code,
    reason = "T-05-GRANT-DOOR until 2027-01-31: the grant door (ticket 22) implements the hook and is the revoke's first caller"
)]
pub(crate) trait EndsAccess {
    /// `key`'s grant was revoked: end what it admitted.
    fn revoked_access(&mut self, key: &GrantKey);
}

/// **`grants.json`: the table, and when it reaches the disk.**
pub(crate) struct GrantStore {
    document: DocumentState<GrantsV1>,
    /// Why the file on disk was not usable, if it was not: said once.
    fault: Option<String>,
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
        let fault = crate::persist::read_fault(
            &report,
            GRANTS_FILE_NAME,
            writer_of_record,
            crate::i18n::grants_file_unreadable,
        );
        Self {
            document: DocumentState::opened(
                GRANTS_FILE_NAME,
                path,
                Revision::opened(file, bytes),
                writer_of_record,
                crate::update_trial::Writer::Grants,
                lane,
            ),
            fault,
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
    #[allow(
        dead_code,
        reason = "T-05-AGENTS-PAGE until 2027-01-31: Settings, Agents (V9b) says the fault where the grants are listed"
    )]
    pub(crate) fn take_fault(&mut self) -> Option<String> {
        self.fault.take().or_else(|| self.document.take_fault())
    }

    /// **Whether a recorded grant stands for `request`**: a row keyed as the request would be
    /// recorded, given under the resource's current generation — and never for a request an
    /// *Always allow* is barred from ([`GrantRequest::may_use_a_grant`]).
    #[allow(
        dead_code,
        reason = "T-05-GRANT-DOOR until 2027-01-31: the grant door (ticket 22) asks the table before it raises a card"
    )]
    pub(crate) fn grant_matches(&self, request: &GrantRequest) -> bool {
        self.document.projection().grants.iter().any(|row| {
            key_of_grant_row(row)
                .is_some_and(|key| request.may_use_a_grant(&key, Generation::new(row.generation)))
        })
    }

    /// **Record an *Always allow*** given at `granted_at` (seconds since 1970): the row replaces
    /// any of the same key — a grant of an older generation included — and the table goes to the
    /// worker. Answers whether the table changed.
    pub(crate) fn record_always(&mut self, always: &AlwaysRecord, granted_at: u64) -> bool {
        let row = grant_row_of(always, granted_at);
        let mut next = self.document.projection().clone();
        next.grants.retain(|held| held.key() != row.key());
        next.grants.push(row);
        self.document.store(next, false)
    }

    /// **Revoke**: every row of `key` leaves the table at once, the table goes to the worker, and
    /// `ends` is told so it ends what the grant admitted. Answers whether a row was there.
    #[allow(
        dead_code,
        reason = "T-05-AGENTS-PAGE until 2027-01-31: the revoke button on Settings, Agents (V9b) is its first caller"
    )]
    pub(crate) fn revoke_grant(&mut self, key: &GrantKey, ends: &mut dyn EndsAccess) -> bool {
        let mut next = self.document.projection().clone();
        let before = next.grants.len();
        next.grants
            .retain(|row| key_of_grant_row(row).is_none_or(|held| held != *key));
        if next.grants.len() == before {
            return false;
        }
        self.document.store(next, false);
        ends.revoked_access(key);
        true
    }

    /// **Whether the file holds what the table says about `key`** — the row there, or its revoke
    /// landed. A row is shown as saved, and a revoke as done, only when this answers `true`.
    #[allow(
        dead_code,
        reason = "T-05-AGENTS-PAGE until 2027-01-31: Settings, Agents (V9b) shows a grant as saved only when this says so"
    )]
    pub(crate) fn is_grant_saved(&self, key: &GrantKey) -> bool {
        let rows = |grants: &GrantsV1| -> Vec<GrantRecordV1> {
            grants
                .grants
                .iter()
                .filter(|row| key_of_grant_row(row).is_some_and(|held| held == *key))
                .cloned()
                .collect()
        };
        rows(self.document.projection()) == rows(&self.document.revision().document)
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

    /// **The drain has heard every answer it took**: a file changed beside Folio is merged by the
    /// rows' keys, and what is owed is sent.
    pub(crate) fn answers_heard(&mut self) {
        let _ = self.document.take_news();
        let _ = self.document.merge_stored(merge_grants);
        self.document.answers_heard();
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
