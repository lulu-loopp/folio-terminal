//! `grants.json`'s owner's tests (0.5.0 T-05-CARD): an *Always allow* kept and read at start, saved
//! only once the file holds it, keyed by its generation, revoked with the grant door's hook told,
//! a file this build cannot read standing for no grant, and a file changed beside Folio merged by
//! the rows' keys.

use bt_persist::{GrantOperationV1, GrantRecordV1, GrantResourceKindV1, GrantResourceV1, GrantsV1};
use std::cell::RefCell;
use std::rc::Rc;

use bt_workbench::grant::{
    AlwaysRecord, AskId, Generation, GrantKey, GrantRequest, Operation, Resource, ResourceId,
    ResourceKind,
};

use super::*;

fn mailbox(generation: u64) -> Resource {
    Resource::new(
        ResourceId::new(ResourceKind::Mail, "6f1c").expect("an id"),
        Generation::new(generation),
        "Work mail",
    )
}

/// A read of the mailbox at `generation`, by a running agent of a registry of the test's own.
fn mailbox_read_at(generation: u64) -> GrantRequest {
    let mut registry = crate::test_support::fixture_registry();
    let asker = crate::grant_card::grant_card_tests::running_agent(&mut registry);
    GrantRequest::new(asker, mailbox(generation), Operation::Read)
}

/// The *Always allow* `request`'s card would hand over.
fn always(request: &GrantRequest) -> AlwaysRecord {
    AlwaysRecord {
        key: request
            .grant_key_of()
            .expect("a plain read may be always allowed"),
        generation: request.resource().generation(),
    }
}

fn scratch(case: &str) -> (PathBuf, PathBuf) {
    let dir = bt_testpath::temp_path(case);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    let path = dir.join(GRANTS_FILE_NAME);
    (dir, path)
}

/// The grant door's hook, as a test hears it.
#[derive(Default)]
struct Ended(Vec<GrantKey>);

impl EndsAccess for Ended {
    fn revoked_access(&mut self, key: &GrantKey) {
        self.0.push(key.clone());
    }
}

/// **An *Always allow* is kept, saved only once the file holds it, and read at start**: the table
/// stands for the request at once, the row is not shown as saved before its write has landed, and
/// a store opened over the file later stands for it with no fault. No file is no grant and no
/// fault.
#[test]
fn an_always_allow_is_saved_once_the_file_holds_it_and_read_at_start() {
    let (dir, path) = scratch("folio-grant-records-saved");
    let request = mailbox_read_at(2);
    let mut store = GrantStore::at(path.clone());
    assert_eq!(store.take_fault(), None, "no file is no fault");
    assert!(!store.grant_matches(&request), "and no grant");
    let record = always(&request);
    assert!(store.record_always(&record, 1_764_806_400));
    assert!(
        store.grant_matches(&request),
        "in force in this process at once"
    );
    assert!(
        !store.is_grant_saved(&record.key),
        "not saved before the write that carries it has landed"
    );
    let _ = store.document().settle();
    assert!(store.is_grant_saved(&record.key));
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("the file was written")).expect("JSON");
    assert_eq!(
        written["grants"][0]["generation"],
        serde_json::Value::from(2)
    );

    let mut reopened = GrantStore::at(path);
    assert_eq!(reopened.take_fault(), None);
    assert!(reopened.grant_matches(&request), "read at start");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A row stands only for its own generation**: a request under the resource's next generation
/// is asked again, and its *Always allow* replaces the old row rather than adding one beside it.
#[test]
fn a_grant_of_another_generation_stands_for_nothing() {
    let (dir, path) = scratch("folio-grant-records-generation");
    let old = mailbox_read_at(2);
    let renewed = mailbox_read_at(3);
    let mut store = GrantStore::at(path);
    assert!(store.record_always(&always(&old), 1));
    assert!(
        !store.grant_matches(&renewed),
        "another mailbox inherits nothing"
    );
    assert!(store.record_always(&always(&renewed), 2));
    assert!(store.grant_matches(&renewed));
    assert!(
        !store.grant_matches(&old),
        "the old generation's row is gone"
    );
    assert_eq!(store.document().projection().grants.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Revoke takes the row out at once, tells the grant door's hook, and is done once the file
/// says so**; a revoke of a key the table does not hold changes nothing and tells nobody.
#[test]
fn revoke_ends_the_grant_and_tells_the_door() {
    let (dir, path) = scratch("folio-grant-records-revoke");
    let request = mailbox_read_at(2);
    let record = always(&request);
    let mut store = GrantStore::at(path.clone());
    assert!(store.record_always(&record, 1));
    let _ = store.document().settle();

    let mut ended = Ended::default();
    assert!(store.revoke_grant(&record.key, &mut ended));
    assert_eq!(
        ended.0,
        vec![record.key.clone()],
        "the door's hook is told once"
    );
    assert!(
        !store.grant_matches(&request),
        "nothing new is admitted under it"
    );
    assert!(
        !store.is_grant_saved(&record.key),
        "not done before the file says so"
    );
    let _ = store.document().settle();
    assert!(store.is_grant_saved(&record.key));
    assert!(
        !GrantStore::at(path).grant_matches(&request),
        "gone from the file"
    );

    assert!(!store.revoke_grant(&record.key, &mut ended));
    assert_eq!(ended.0.len(), 1, "a revoke of nothing tells nobody");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A file this build cannot read stands for no grant at all**: a damaged file, and one whose row
/// is of a kind this build has no name for, are each a fault said once, and every card is asked
/// again.
#[test]
fn a_grants_file_this_build_cannot_read_stands_for_no_grant() {
    let request = mailbox_read_at(2);
    for (case, bytes) in [
        ("folio-grant-records-damaged", "{ not json".to_owned()),
        (
            "folio-grant-records-unknown",
            r#"{"schema_version": 1, "grants": [{"program": "claude-code",
                "root": "C:/Users/someone/.claude", "resource": {"kind": "wallet", "id": "6f1c"},
                "generation": 2, "operation": "read", "granted_at": 1}]}"#
                .to_owned(),
        ),
    ] {
        let (dir, path) = scratch(case);
        std::fs::write(&path, bytes).expect("the file is writable");
        let mut store = GrantStore::at(path);
        assert!(store.take_fault().is_some(), "{case}: said");
        assert_eq!(store.take_fault(), None, "{case}: once");
        assert!(!store.grant_matches(&request), "{case}: no grant");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn row(id: &str, generation: u64) -> GrantRecordV1 {
    GrantRecordV1 {
        program: "claude-code".to_owned(),
        root: "C:/Users/someone/.claude".to_owned(),
        resource: GrantResourceV1 {
            kind: GrantResourceKindV1::Mail,
            id: id.to_owned(),
        },
        generation,
        operation: GrantOperationV1::Read,
        granted_at: 1,
    }
}

fn table(rows: &[GrantRecordV1]) -> GrantsV1 {
    GrantsV1 {
        grants: rows.to_vec(),
        ..GrantsV1::default()
    }
}

/// **A `grants.json` changed beside Folio is merged by the rows' keys**: a row added on either
/// side is kept, a row removed by hand stays removed, a row Folio revoked never comes back from
/// the file, and Folio's newer generation of a key wins over the file's older one.
#[test]
fn a_grants_file_changed_beside_folio_is_merged_by_key() {
    let (a, b, c) = (row("a", 1), row("b", 1), row("c", 1));
    let (merged, ()) = merge_grants(
        &table(std::slice::from_ref(&a)),
        &table(&[a.clone(), b.clone()]),
        &table(&[a.clone(), c.clone()]),
    );
    assert_eq!(
        merged,
        table(&[a.clone(), c.clone(), b.clone()]),
        "both additions kept"
    );

    let (merged, ()) = merge_grants(
        &table(&[a.clone(), b.clone()]),
        &table(&[a.clone(), b.clone()]),
        &table(std::slice::from_ref(&a)),
    );
    assert_eq!(
        merged,
        table(std::slice::from_ref(&a)),
        "removed by hand stays removed"
    );

    let (merged, ()) = merge_grants(
        &table(&[a.clone(), b.clone()]),
        &table(std::slice::from_ref(&b)),
        &table(&[a.clone(), b.clone()]),
    );
    assert_eq!(
        merged,
        table(std::slice::from_ref(&b)),
        "revoked never comes back"
    );

    let renewed = row("a", 2);
    let (merged, ()) = merge_grants(
        &table(std::slice::from_ref(&a)),
        &table(std::slice::from_ref(&renewed)),
        &table(&[a.clone(), c.clone()]),
    );
    assert_eq!(
        merged,
        table(&[c, renewed]),
        "Folio's newer generation wins"
    );
}

/// The file's bytes, as the disk holds them.
fn on_disk(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("the file is there")
}

/// `table` as the file would hold it.
fn file_of(table: &GrantsV1) -> Vec<u8> {
    bt_persist::serialize_grants(table).expect("a table serialises")
}

/// The row an *Always allow* on `request` keeps.
fn row_of(request: &GrantRequest, granted_at: u64) -> GrantRecordV1 {
    grant_row_of(&always(request), granted_at)
}

/// **The store re-reads its file, and the drain hears the answer**: asked as the storage watch
/// asks, waited for within the lane suite's patience.
fn reread_and_hear(store: &mut GrantStore) {
    store.ask_reread();
    crate::lane::wait_until("the re-read of grants.json, heard", || {
        store.drain_alone();
        !store.reading()
    });
}

/// RED (the fix round of 2026-12-04, Codex P1 2) — **a `grants.json` refused at start is kept
/// refused: no grant is used from it and nothing is written over it until it reads again.**
///
/// A damaged file, and a file with two rows under one key (two generations of one grant — no
/// single answer to which one stands): the store stands for no grant, offers no *Always allow*
/// (the strip does not show it, and a press already on its way records nothing and tells the
/// asker nothing), and a re-read of the same bytes leaves it refused with the file untouched.
/// Once the person mends the file, the next re-read takes it and its rows are in force.
///
/// MUTATIONS: drop `withhold_writes(refused)` in `GrantStore::at_on` and the `refused` guard in
/// `record_always` — the *Always allow* writes an empty table over the person's file; clear
/// `refused` on any re-read that finds the file unchanged (drop `self.revision_reads()`) — the
/// refused file is taken as no grant and written over by the next *Always allow*.
#[test]
fn a_grants_file_refused_at_start_is_never_written_over_until_it_reads() {
    let request = mailbox_read_at(2);
    let twice = r#"{"schema_version": 1, "grants": [
        {"program": "claude-code", "root": "C:/Users/someone/.claude",
         "resource": {"kind": "mail", "id": "6f1c"}, "generation": 2, "operation": "read",
         "granted_at": 1},
        {"program": "claude-code", "root": "C:/Users/someone/.claude",
         "resource": {"kind": "mail", "id": "6f1c"}, "generation": 3, "operation": "read",
         "granted_at": 2}]}"#;
    for (case, bytes) in [
        ("folio-grant-refused-damaged", "{ not json".as_bytes()),
        ("folio-grant-refused-twice", twice.as_bytes()),
    ] {
        let (dir, path) = scratch(case);
        std::fs::write(&path, bytes).expect("the file is writable");
        let mut store = GrantStore::at(path.clone());
        let fault = store.take_fault().unwrap_or_default();
        assert!(
            fault.starts_with(&crate::i18n::grants_file_unreadable(GRANTS_FILE_NAME)),
            "{case}: said: {fault}"
        );
        assert_eq!(store.take_fault(), None, "{case}: once");
        assert!(!store.keeps_grants(), "{case}: refused");
        assert!(!store.grant_matches(&request), "{case}: no grant");

        let mut registry = crate::test_support::fixture_registry();
        let asker = crate::grant_card::grant_card_tests::running_agent(&mut registry);
        let heard = crate::grant_card::grant_card_tests::Heard::default();
        let mut desk = crate::grant_card::GrantDesk::default();
        let id = desk.ask_grant(
            GrantRequest::new(asker.clone(), mailbox(2), Operation::Read),
            crate::grant_card::grant_card_tests::road(&heard),
        );
        let strip = desk
            .grant_strip_of(asker.session(), store.keeps_grants())
            .expect("the strip");
        assert!(
            !strip.verbs.contains(&crate::notice::NoticeVerb::Grant(
                crate::grant_card::GrantVerb::AlwaysAllow
            )),
            "{case}: Always allow is not offered: {:?}",
            strip.verbs
        );
        let live = |requester: &bt_workbench::grant::Requester| {
            crate::grant_card::asker_is_live(&registry, requester)
        };
        assert!(
            !desk.press_grant_verb(id, crate::grant_card::GrantVerb::AlwaysAllow, live, &store,),
            "{case}: a press already on its way answers nothing"
        );
        assert!(heard.borrow().is_empty(), "{case}: and tells nobody");
        assert!(
            !store.record_always(&always(&request), 5),
            "{case}: nothing is recorded"
        );
        reread_and_hear(&mut store);
        assert!(!store.keeps_grants(), "{case}: the same bytes stay refused");
        assert_eq!(on_disk(&path), bytes, "{case}: never written over");

        std::fs::write(&path, file_of(&table(&[row_of(&request, 9)]))).expect("mended");
        reread_and_hear(&mut store);
        assert!(store.keeps_grants(), "{case}: the mended file reads");
        assert!(
            store.grant_matches(&request),
            "{case}: and its row is in force"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// RED (the fix round of 2026-12-04, Codex P1 1 and 2) — **a `grants.json` damaged while Folio
/// runs withdraws every grant, is not written over, and comes back when mended.**
///
/// A grant is kept and lands. The file is then damaged beside Folio: the re-read refuses it, no
/// grant stands, the kept key waits for the revocation owner, the fault is said, and an *Always
/// allow* records nothing — the damaged bytes stay as the person left them. Mended, the file's
/// rows are in force again.
///
/// MUTATION: in `GrantStore::answers_heard`, project `desired` whatever the news (drop the
/// `refused` arm) — the grant stays in force over a file that no longer holds it.
#[test]
fn a_grants_file_damaged_while_folio_runs_withdraws_its_grants() {
    let (dir, path) = scratch("folio-grant-refused-midrun");
    let request = mailbox_read_at(2);
    let record = always(&request);
    let mut store = GrantStore::at(path.clone());
    assert!(store.record_always(&record, 1));
    let _ = store.document().settle();
    assert!(store.is_grant_saved(&record.key));
    assert_eq!(store.take_fault(), None);

    std::fs::write(&path, "{ damaged").expect("the file is writable");
    reread_and_hear(&mut store);
    assert!(!store.keeps_grants(), "refused");
    assert!(!store.grant_matches(&request), "no grant stands");
    assert_eq!(
        store.withdrawn_grants(),
        std::slice::from_ref(&record.key),
        "the kept key is handed to the revocation owner"
    );
    assert_eq!(
        store.take_fault(),
        Some(crate::i18n::grants_file_unreadable(GRANTS_FILE_NAME))
    );
    assert!(!store.record_always(&always(&mailbox_read_at(3)), 2));
    store.drain_alone();
    assert_eq!(on_disk(&path), b"{ damaged", "not written over");

    std::fs::write(&path, file_of(&table(&[row_of(&request, 1)]))).expect("mended");
    reread_and_hear(&mut store);
    assert!(store.keeps_grants());
    assert!(store.grant_matches(&request), "the mended row is in force");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED (the fix round of 2026-12-04, Codex P2 duplicate keys) — **one key is one row, whichever
/// side changed it**: Folio's *Always allow* and the file's own edit of the same key, merged, are
/// one row — Folio's when Folio changed it since the file was read, the file's otherwise — and
/// the lookup, the saved state and the table agree on it.
///
/// MUTATION: in `merge_grants`, push Folio's row beside the file's rather than over it — two rows
/// under one key.
#[test]
fn one_key_edited_on_both_sides_is_one_row() {
    let a2 = row("a", 2);
    let a3 = row("a", 3);
    let a4 = row("a", 4);
    let (merged, ()) = merge_grants(
        &table(std::slice::from_ref(&a2)),
        &table(std::slice::from_ref(&a3)),
        &table(std::slice::from_ref(&a4)),
    );
    assert_eq!(
        merged,
        table(std::slice::from_ref(&a3)),
        "Folio changed it: Folio's row"
    );
    let (merged, ()) = merge_grants(
        &table(std::slice::from_ref(&a2)),
        &table(std::slice::from_ref(&a2)),
        &table(std::slice::from_ref(&a4)),
    );
    assert_eq!(
        merged,
        table(std::slice::from_ref(&a4)),
        "only the file changed it: the file's row"
    );

    // Through the store and its worker: the grant lands, the file then renews the same key.
    let (dir, path) = scratch("folio-grant-one-key");
    let old = mailbox_read_at(2);
    let renewed = mailbox_read_at(3);
    let mut store = GrantStore::at(path.clone());
    assert!(store.record_always(&always(&old), 1));
    let _ = store.document().settle();
    std::fs::write(&path, file_of(&table(&[row_of(&renewed, 7)]))).expect("edited");
    reread_and_hear(&mut store);
    assert_eq!(
        store.document().projection().grants,
        vec![row_of(&renewed, 7)],
        "one row under the key"
    );
    assert!(store.grant_matches(&renewed));
    assert!(!store.grant_matches(&old));
    assert!(store.is_grant_saved(&always(&renewed).key));
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED (Codex second pass, 2026-12-04, P1 1) — **a damaged edit that crosses Folio's write is put
/// back under the file's name and refuses the file**: the exchange displaced the person's bytes
/// with Folio's, and they will not read; the worker puts them back (the write is answered as a
/// conflict), the drain hears that the file will not read before any re-read of the watch, no
/// grant stands, the kept key is handed to the revocation owner, and nothing more is written. The
/// mended file, read again, is merged from where it started and in force, and the store writes
/// again.
///
/// MUTATIONS: drop `document.put_back_unreadable_edits()` in `GrantStore::at_on` — Folio's bytes
/// stay over the person's file and the grant stays in force; drop `found_unreadable` in
/// `DocumentState::on_document` — the conflict is heard and the grant stays in force; let a later
/// look at the file replace only one of the same base in `keep_for_the_merge` — the mended file
/// never folds in and the store never writes again.
#[test]
fn a_damaged_edit_that_crosses_a_write_is_put_back_and_refuses_the_file() {
    let (dir, path) = scratch("folio-grant-crossed-damaged");
    let request = mailbox_read_at(2);
    let renewed = mailbox_read_at(3);
    let key = always(&request).key;
    std::fs::write(&path, file_of(&table(&[row_of(&request, 1)]))).expect("a kept grant");
    let (lane, jobs) = crate::persist::StorageLane::scripted();
    let mut store = GrantStore::at_on(path.clone(), lane);
    assert!(store.grant_matches(&request));

    assert!(store.record_always(&always(&renewed), 2));
    let write = crate::test_support::next_document(&jobs);
    crate::test_support::serve_on_a_worker(write, Some(b"{ damaged".to_vec()));
    store.drain_alone();
    assert_eq!(
        on_disk(&path),
        b"{ damaged",
        "the person's bytes are back under the file's name"
    );
    assert!(!store.keeps_grants(), "refused before any re-read");
    assert!(!store.grant_matches(&request));
    assert!(!store.grant_matches(&renewed));
    assert_eq!(store.withdrawn_grants(), std::slice::from_ref(&key));
    assert_eq!(
        store.take_fault(),
        Some(crate::i18n::grants_file_unreadable(GRANTS_FILE_NAME))
    );
    assert!(!store.record_always(&always(&renewed), 3));
    store.drain_alone();
    assert!(jobs.next().is_none(), "nothing is written over it");

    std::fs::write(&path, file_of(&table(&[row_of(&request, 4)]))).expect("mended");
    store.ask_reread();
    let Some(crate::persist::ScriptedJob::Read(read)) = jobs.next() else {
        panic!("the re-read is on the lane");
    };
    (read.answer)(
        read.generation,
        bt_persist::StableRead::Bytes(std::sync::Arc::from(on_disk(&path))),
    );
    store.drain_alone();
    assert!(store.keeps_grants(), "the mended file reads");
    assert!(
        store.grant_matches(&renewed),
        "and in force, with Folio's press — made before the damage — laid over it by key"
    );
    assert!(store.record_always(&always(&renewed), 5));
    assert!(
        matches!(jobs.next(), Some(crate::persist::ScriptedJob::Document(_))),
        "and the store writes again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tool face's host, as far as a grant reaches it: its cards go to the process's grant desk,
/// the answer comes back on the road the desk was handed, and what it was asked to dispatch and
/// to end is written down.
#[derive(Default)]
struct RevokeHost {
    desk: crate::grant_card::GrantDesk,
    /// The request each card was raised for, and the card's answer once its road is taken.
    asked: Vec<(OperationId, AskId, GrantRequest)>,
    answered: Rc<RefCell<Vec<crate::grant_card::GrantReply>>>,
    dispatched: Vec<OperationId>,
    cancelled: Vec<OperationId>,
    ended: Vec<bt_workbench::tool_face::grant_door::DoorRevoked>,
    /// The rows the face asked to keep, in order (`ToolHost::keep_always`).
    kept: Vec<bt_workbench::grant::AlwaysRecord>,
}

impl bt_workbench::tool_face::grant_door::DoorFacts for RevokeHost {
    fn generation_now(&self, _: &ResourceId) -> Option<Generation> {
        Some(Generation::new(1))
    }

    fn marks_of_profile(
        &self,
        _: &ResourceId,
    ) -> bt_workbench::tool_face::grant_door::ProfileMarks {
        bt_workbench::tool_face::grant_door::ProfileMarks::default()
    }

    fn always_allowed(&self, _: &GrantRequest) -> bool {
        false
    }

    fn signed_in_profiles_always_allowed(&self) -> bool {
        false
    }
}

impl ToolHost for RevokeHost {
    fn now_seconds(&self) -> u64 {
        0
    }

    fn caller_tab(
        &self,
        _: bt_workbench::session::SessionId,
    ) -> Option<bt_workbench::tool_face::TabRef> {
        None
    }
    fn tab_panes(
        &self,
        _: bt_workbench::tool_face::TabRef,
        _: usize,
    ) -> Option<bt_workbench::tool_face::TabFacts> {
        None
    }
    fn every_tab(&self, _: usize) -> Vec<bt_workbench::tool_face::TabFacts> {
        Vec::new()
    }
    fn title_of_tab(&self, _: bt_workbench::tool_face::TabRef) -> Option<String> {
        None
    }

    fn read_screen(
        &self,
        _: bt_workbench::session::SessionId,
    ) -> Option<bt_workbench::tool_face::ScreenRead> {
        None
    }

    fn tab_recent_files(
        &self,
        _: bt_workbench::tool_face::TabRef,
    ) -> Option<Vec<bt_workbench::tool_face::RecentFile>> {
        None
    }

    fn raise_card(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        _: OperationId,
        _: bt_workbench::tool_face::CardQuestion,
    ) {
    }

    fn withdraw_card(&mut self, _: OperationId) {}

    fn keep_always(&mut self, record: &bt_workbench::grant::AlwaysRecord) {
        self.kept.push(record.clone());
    }

    fn config_root(
        &self,
        _: &bt_workbench::tool_face::ToolCaller,
    ) -> Result<Option<bt_workbench::grant::ConfigRoot>, bt_workbench::tool_face::RootUnresolved>
    {
        Ok(bt_workbench::grant::ConfigRoot::resolved(
            "C:/Users/someone/.claude",
        ))
    }

    fn pane_anywhere(
        &self,
        _: &bt_workbench::tool_face::PaneName,
    ) -> Option<(
        bt_workbench::tool_face::TabRef,
        bt_workbench::tool_face::PaneFacts,
    )> {
        None
    }
    fn open_pane(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        _: OperationId,
        _: &bt_workbench::tool_face::PaneLaunch,
        _: bt_workbench::tool_face::TabRef,
    ) -> Result<(), bt_workbench::tool_face::CallRefusal> {
        Err(bt_workbench::tool_face::CallRefusal::NoSuchTab)
    }
    fn launch_defaults(
        &self,
        _: &bt_workbench::tool_face::PaneLaunch,
        _: bt_workbench::tool_face::TabRef,
    ) -> Result<Option<bt_workbench::tool_face::ResolvedLaunch>, bt_workbench::tool_face::CallRefusal>
    {
        Err(bt_workbench::tool_face::CallRefusal::NoSuchTab)
    }
    fn withdraw_pane_open(&mut self, _: OperationId) {}
    fn focus_pane(
        &mut self,
        _: OperationId,
        _: bt_workbench::tool_face::PaneRef,
    ) -> Result<(), bt_workbench::tool_face::CallRefusal> {
        Err(bt_workbench::tool_face::CallRefusal::NoSuchPane)
    }

    fn raise_grant_card(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        operation: OperationId,
        request: GrantRequest,
    ) -> AskId {
        let answered = Rc::clone(&self.answered);
        let asked = self.desk.ask_grant(request.clone(), move |reply| {
            answered.borrow_mut().push(reply)
        });
        self.asked.push((operation, asked, request));
        asked
    }

    /// The card is withdrawn at the desk, whose answer says whether the person answered it first.
    fn withdraw_grant_card(
        &mut self,
        operation: OperationId,
    ) -> bt_workbench::tool_face::GrantCardWithdrawal {
        let asked = self
            .asked
            .iter()
            .rev()
            .find(|(raised, _, _)| *raised == operation)
            .map(|(_, asked, _)| *asked)
            .expect("a grant card was raised");
        if self.desk.withdraw_grant_ask(asked) {
            bt_workbench::tool_face::GrantCardWithdrawal::Withdrawn
        } else {
            bt_workbench::tool_face::GrantCardWithdrawal::AlreadyAnswered
        }
    }

    fn end_granted_access(&mut self, revoked: &bt_workbench::tool_face::grant_door::DoorRevoked) {
        self.ended.push(revoked.clone());
    }

    fn dispatch_hosted(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        operation: OperationId,
        _: bt_workbench::tool_face::HostedCall,
    ) {
        self.dispatched.push(operation);
    }

    fn cancel_hosted(&mut self, operation: OperationId) {
        self.cancelled.push(operation);
    }

    fn open_browser(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        _: OperationId,
        _: Option<&bt_workbench::tool_face::browser_tools::NamedProfile>,
    ) -> Result<(), bt_workbench::tool_face::BrowserRefused> {
        unreachable!("no browser verb is called here")
    }

    fn named_profile(
        &self,
        _: &str,
    ) -> Option<bt_workbench::tool_face::browser_tools::NamedProfile> {
        unreachable!("no browser verb is called here")
    }

    fn browser_pane_profile(
        &self,
        _: &bt_workbench::tool_face::ToolCaller,
        _: bt_workbench::session::BrowserPaneId,
    ) -> Result<
        bt_workbench::tool_face::browser_tools::PaneProfileFacts,
        bt_workbench::tool_face::CallRefusal,
    > {
        unreachable!("no browser verb is called here")
    }

    fn browser_page(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        _: OperationId,
        _: bt_workbench::session::BrowserPaneId,
        _: bt_workbench::tool_face::browser_tools::BrowserPageCall,
    ) -> Result<(), bt_workbench::tool_face::BrowserRefused> {
        unreachable!("no browser verb is called here")
    }

    fn withdraw_browser_page(&mut self, _: OperationId) {
        unreachable!("no browser verb is called here")
    }

    fn withdraw_browser_open(&mut self, _: OperationId) {
        unreachable!("no browser verb is called here")
    }

    fn browser_panes(
        &self,
        _: &bt_workbench::tool_face::ToolCaller,
    ) -> Option<Vec<bt_workbench::tool_face::BrowserPaneFacts>> {
        unreachable!("no browser verb is called here")
    }

    fn close_browser(
        &mut self,
        _: &bt_workbench::tool_face::ToolCaller,
        _: bt_workbench::session::BrowserPaneId,
    ) -> Result<(), bt_workbench::tool_face::CallRefusal> {
        unreachable!("no browser verb is called here")
    }
}

/// **A revoke from the table reaches the tool face** (T-05-GRANT-DOOR, T3b): the row leaves the
/// table, the face is told the key once and asks its host to end what the grant admitted; with no
/// call in flight no agent is told anything. (The calls a revoke ends are the face's own tests.)
#[test]
fn a_revoke_from_the_table_reaches_the_tool_face() {
    let (dir, path) = scratch("folio-grant-records-revoke-face");
    let request = mailbox_read_at(2);
    let record = always(&request);
    let mut store = GrantStore::at(path);
    assert!(store.record_always(&record, 1));
    let mut face = ToolFace::new();
    let mut host = RevokeHost::default();
    let mut reach = RevokeAtFace {
        face: &mut face,
        host: &mut host,
        ended: Vec::new(),
    };
    assert!(store.revoke_grant(&record.key, &mut reach));
    assert!(reach.ended.is_empty(), "no call was in flight");
    assert_eq!(host.ended.len(), 1, "the host is asked once");
    assert!(!store.grant_matches(&request));
    let _ = store.document().settle();
    let _ = std::fs::remove_dir_all(&dir);
}

/// **An agent with a tool connection, a face publishing `files__search` (a read), and the
/// process's grant desk behind the face's host** — the chain a hosted read takes in the
/// application, transport and host wiring aside (tickets 23, 24).
struct DeskScene {
    registry: crate::SessionRegistry,
    connection: bt_workbench::session::ConnectionId,
    credential: bt_workbench::session::ToolVerifier,
    face: ToolFace,
    host: RevokeHost,
    lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    reserved: u64,
}

impl DeskScene {
    fn new() -> Self {
        use bt_workbench::session::{ChildLanding, ChildProgram, ChildPurpose, FreshCredentials};
        use bt_workbench::tool_face::{HostedTool, ToolClass};

        let mut registry = crate::test_support::fixture_registry();
        let session = registry
            .create(bt_platform::attention_pipe::unguessable_bits())
            .expect("fresh bits are no issued id");
        let credential = bt_workbench::session::ToolVerifier::from_digest([0x22; 32]);
        let token = registry
            .reserve_child(
                session,
                ChildPurpose::Spawn,
                FreshCredentials {
                    attention: bt_platform::attention_pipe::unguessable_bits(),
                    tool: Some(credential),
                },
                ChildProgram::Agent {
                    vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
                },
                None,
            )
            .expect("a live session takes its next child");
        let incarnation = registry
            .commit_child(token, ChildLanding::Running)
            .expect("the token is the reservation")
            .incarnation;
        let _ = crate::grant_card::grant_card_tests::started(&mut registry, session, incarnation);
        let connection = ToolFace::initialize(&mut registry, credential).expect("connected");
        let mut face = ToolFace::new();
        let unexported = face.publish_hosted(&[HostedTool {
            server: bt_workbench::tool_face::tool_names::ServerId::parse("files").expect("an id"),
            tool: "search".to_owned(),
            class: ToolClass::Read,
            generation: Generation::new(1),
            description: "Search the files.".to_owned(),
            input_schema: "{}".to_owned(),
        }]);
        assert!(unexported.is_empty(), "{unexported:?}");
        Self {
            registry,
            connection,
            credential,
            face,
            host: RevokeHost::default(),
            lines: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            reserved: 0,
        }
    }

    /// One `files__search` call, its line reserved first; the operation it waits as.
    fn call(&mut self) -> OperationId {
        use bt_workbench::tool_face::source_envelope::WireValue;
        use bt_workbench::tool_face::{CallProgress, ToolRequest};

        self.reserved += 1;
        let lines = std::sync::Arc::clone(&self.lines);
        let progress = self.face.call(
            &self.registry,
            &mut self.host,
            ToolRequest {
                connection: self.connection,
                credential: self.credential,
                tool: "files__search",
                arguments: &WireValue::Object(Vec::new()),
            },
            Ok(bt_workbench::tool_face::action_log::LogSlot::new(
                self.reserved,
                move |line| lines.lock().expect("the lines").push(line),
            )),
        );
        match progress {
            CallProgress::Waiting(operation) => operation,
            CallProgress::Replied(reply) => panic!("answered at once: {reply:?}"),
        }
    }

    /// The card raised for `operation`: its ask and the request it shows.
    fn card(&self, operation: OperationId) -> (AskId, GrantRequest) {
        self.host
            .asked
            .iter()
            .rev()
            .find(|(raised, _, _)| *raised == operation)
            .map(|(_, asked, request)| (*asked, request.clone()))
            .expect("a grant card was raised")
    }

    /// A press of `verb` on `operation`'s card at the desk; whether the desk took it.
    fn press(
        &mut self,
        operation: OperationId,
        verb: crate::grant_card::GrantVerb,
        store: &mut GrantStore,
    ) -> bool {
        let (asked, _) = self.card(operation);
        let registry = &self.registry;
        self.host.desk.press_grant_verb(
            asked,
            verb,
            |requester| crate::grant_card::asker_is_live(registry, requester),
            store,
        )
    }

    /// The reply the desk sent down `operation`'s card's road, taken off the road.
    fn reply_to(&mut self, operation: OperationId) -> crate::grant_card::GrantReply {
        let (asked, _) = self.card(operation);
        let mut answered = self.host.answered.borrow_mut();
        let at = answered
            .iter()
            .position(|reply| reply.answers() == asked)
            .expect("the card's road was taken");
        answered.remove(at)
    }

    /// The reply on `operation`'s road, handed to the face.
    fn deliver(&mut self, operation: OperationId) -> bt_workbench::tool_face::GrantAnswered {
        let reply = self.reply_to(operation);
        self.face
            .grant_answered(&self.registry, &mut self.host, operation, reply)
            .expect("the call waits on its card")
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().expect("the lines").clone()
    }
}

/// **A call in flight, from the store's revoke to its agent** (T-05-GRANT-DOOR, T3b; the review's
/// evidence list): an agent's hosted read waits on its card at the process's grant desk; the
/// person answers *Always allow* there, the row reaches `grants.json` and the consent the face; the
/// call is dispatched; the row is revoked from the table, and the revoke reaches the face, which
/// ends the call `outcome_unknown:revoked` and asks its host to cancel it — and the run's next
/// read is asked afresh.
#[test]
fn a_revoke_from_the_table_ends_the_call_its_card_admitted() {
    use bt_workbench::tool_face::CallProgress;

    let (dir, path) = scratch("folio-grant-records-revoke-in-flight");
    let mut scene = DeskScene::new();
    let operation = scene.call();
    let (_, request) = scene.card(operation);
    let mut store = GrantStore::at(path);
    assert!(scene.press(
        operation,
        crate::grant_card::GrantVerb::AlwaysAllow,
        &mut store
    ));
    let key = request
        .grant_key_of()
        .expect("a hosted read may be always allowed");
    assert!(
        !store.grant_matches(&request),
        "nothing is kept at the press"
    );
    let answered = scene.deliver(operation);
    assert!(matches!(answered.answered, CallProgress::Waiting(waiting) if waiting == operation));
    assert_eq!(scene.host.dispatched, [operation]);
    // The face kept the row once the call stood again; the host hands it to the table, as
    // `ProductHost::keep_always` does.
    assert_eq!(scene.host.kept.len(), 1);
    for record in std::mem::take(&mut scene.host.kept) {
        assert!(store.record_always(&record, 1));
    }
    assert!(store.grant_matches(&request), "the row is in the table");

    let mut reach = RevokeAtFace {
        face: &mut scene.face,
        host: &mut scene.host,
        ended: Vec::new(),
    };
    assert!(store.revoke_grant(&key, &mut reach));
    let ended = std::mem::take(&mut reach.ended);
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].0, operation);
    let line = ended[0].1.first_line().expect("a line").to_owned();
    assert!(
        line.contains("\"outcome\":\"outcome_unknown\",\"reason\":\"revoked\""),
        "{line}"
    );
    assert_eq!(scene.host.cancelled, [operation]);
    assert_eq!(scene.host.ended.len(), 1);
    assert!(!store.grant_matches(&request));
    let _ = scene.call();
    assert_eq!(
        scene.host.asked.len(),
        2,
        "the run's next read is asked afresh"
    );
    assert!(
        scene.lines()[0].ends_with("outcome=outcome_unknown:revoked grant=card"),
        "{:?}",
        scene.lines()
    );
    let _ = store.document().settle();
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED (plant 9) — **A Deny the desk took first stands against an Allow processed first** (the
/// second review's P1, with the real desk): A and B wait on matching reads; the person presses
/// Allow on A's card and Deny on B's, both replies on their way; the face processes A's first.
/// A runs and its Allow holds for the run, but B's card is no longer the desk's to withdraw — the
/// person answered it — so B is not run through the hold; B's own Deny then refuses it, and B
/// never dispatches.
#[test]
fn a_deny_the_desk_took_stands_against_an_allow_processed_first() {
    use bt_workbench::tool_face::CallProgress;

    let (dir, path) = scratch("folio-grant-records-deny-stands");
    let mut store = GrantStore::at(path);
    let mut scene = DeskScene::new();
    let first = scene.call();
    let second = scene.call();
    assert!(scene.press(first, crate::grant_card::GrantVerb::Allow, &mut store));
    assert!(scene.press(second, crate::grant_card::GrantVerb::Deny, &mut store));
    let answered = scene.deliver(first);
    assert!(matches!(answered.answered, CallProgress::Waiting(waiting) if waiting == first));
    assert!(
        answered.resumed.is_empty(),
        "B is not run through A's Allow"
    );
    let denied = scene.deliver(second);
    let CallProgress::Replied(reply) = denied.answered else {
        panic!("B is refused at once");
    };
    let line = reply.first_line().expect("a line").to_owned();
    assert!(
        line.contains("\"outcome\":\"not_executed\",\"reason\":\"denied\""),
        "{line}"
    );
    assert_eq!(scene.host.dispatched, [first], "B never dispatches");
    assert!(
        scene
            .lines()
            .iter()
            .any(|line| line.ends_with("outcome=refused:denied grant=-")),
        "{:?}",
        scene.lines()
    );
    let _ = store.document().settle();
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A press that comes after the withdrawal is not taken** (the second review's mid-press
/// case): A's Allow holds for the run, and B — its card still unanswered — runs through it, its
/// card withdrawn at the desk first; the person's *Always allow* on B's card, pressed after, is
/// not taken: no row is recorded and no second answer reaches the face.
#[test]
fn a_press_after_the_withdrawal_records_nothing() {
    let (dir, path) = scratch("folio-grant-records-press-after-withdrawal");
    let mut store = GrantStore::at(path);
    let mut scene = DeskScene::new();
    let first = scene.call();
    let second = scene.call();
    let (_, request) = scene.card(second);
    assert!(scene.press(first, crate::grant_card::GrantVerb::Allow, &mut store));
    let answered = scene.deliver(first);
    assert_eq!(answered.resumed.len(), 1);
    assert_eq!(answered.resumed[0].0, second);
    assert_eq!(scene.host.dispatched, [first, second]);
    assert!(
        matches!(
            scene.reply_to(second),
            crate::grant_card::GrantReply::NoLongerAsked(_)
        ),
        "B's road heard its card withdrawn"
    );
    assert!(
        !scene.press(
            second,
            crate::grant_card::GrantVerb::AlwaysAllow,
            &mut store
        ),
        "the stale press is not taken"
    );
    assert!(!store.grant_matches(&request), "and records no row");
    assert!(scene.host.answered.borrow().is_empty(), "nor answers again");
    let _ = store.document().settle();
    let _ = std::fs::remove_dir_all(&dir);
}

// ── Settings ▸ Agents ▸ Authorized (0.5.0 T-05-AGENTS-PAGE) ─────────────────────────────────────

/// The page's names for a test: no records, so a mail account reads *Removed*.
fn page_names(settings: &bt_persist::SettingsV1) -> crate::runtime::agents_rows::ResourceNames<'_> {
    crate::runtime::agents_rows::ResourceNames {
        settings,
        settings_unread: false,
        servers: None,
    }
}

/// RED (plant P2) — **Revoke from the Agents page ends the call in flight**: an agent's hosted read
/// runs under an *Always allow*; the page lists the row with *Revoke*; the press the page derives
/// for that line, handed the tool face, ends the call `outcome_unknown:revoked` and cancels its
/// dispatch; the line reads *Revoking…* with no verb until the file holds the revoke, then the
/// table is empty and says *None.*; the run's next read is asked afresh.
///
/// MUTATION (plant P2): the page's revoke takes the row out without telling the face — the call
/// is never ended.
#[test]
fn a_revoke_from_the_agents_page_ends_the_call_in_flight() {
    use crate::runtime::agents_rows::{AgentLineAction, grant_lines, revoke_from_the_page};
    use bt_workbench::tool_face::CallProgress;

    let (dir, path) = scratch("folio-grant-records-page-revoke");
    let mut scene = DeskScene::new();
    let operation = scene.call();
    let mut store = GrantStore::at(path);
    assert!(scene.press(
        operation,
        crate::grant_card::GrantVerb::AlwaysAllow,
        &mut store
    ));
    let answered = scene.deliver(operation);
    assert!(matches!(answered.answered, CallProgress::Waiting(waiting) if waiting == operation));
    assert_eq!(scene.host.dispatched, [operation]);
    // The face kept the row once the call stood again; the host hands it to the table, as
    // `ProductHost::keep_always` does (ticket 24).
    for record in std::mem::take(&mut scene.host.kept) {
        assert!(store.record_always(&record, 1));
    }
    let _ = store.document().settle();

    let settings = bt_persist::SettingsV1::default();
    let lines = grant_lines(&store, &page_names(&settings), false);
    assert_eq!(lines.len(), 1, "one row, one line");
    assert_eq!(
        lines[0].0.verb,
        Some(crate::settings::LineVerb::Revoke),
        "{:?} {:?}",
        lines[0].0,
        store.listed()
    );
    assert!(
        lines[0].0.name.starts_with("Claude Code \u{b7} "),
        "{}",
        lines[0].0.name
    );
    let Some(AgentLineAction::Revoke(key)) = lines[0].1.clone() else {
        panic!("the line's press is a revoke: {:?}", lines[0].1);
    };
    // The page's press takes the row out and owes the key to the face; the turn after it hands
    // the face what is owed through `RevokeAtFace` (`FolioApp::serve_tools_turn`).
    assert!(revoke_from_the_page(&mut store, &key));
    assert_eq!(
        store.withdrawn_grants(),
        std::slice::from_ref(&key),
        "owed to the face"
    );
    let mut reach = RevokeAtFace {
        face: &mut scene.face,
        host: &mut scene.host,
        ended: Vec::new(),
    };
    store.hand_withdrawn_grants(&mut reach);
    let ended = std::mem::take(&mut reach.ended);
    assert_eq!(ended.len(), 1, "the call in flight is ended");
    assert_eq!(ended[0].0, operation);
    let line = ended[0].1.first_line().expect("a line").to_owned();
    assert!(
        line.contains("\"outcome\":\"outcome_unknown\",\"reason\":\"revoked\""),
        "{line}"
    );
    assert_eq!(scene.host.cancelled, [operation]);

    let revoking = grant_lines(&store, &page_names(&settings), false);
    assert_eq!(revoking.len(), 1, "listed until the file holds the revoke");
    assert_eq!(revoking[0].0.verb, None, "and no second revoke");
    assert!(
        revoking[0]
            .0
            .detail
            .starts_with(crate::i18n::Text::GrantNoteRevoking.text()),
        "{}",
        revoking[0].0.detail
    );
    let _ = store.document().settle();
    let none = grant_lines(&store, &page_names(&settings), false);
    assert_eq!(none.len(), 1);
    assert_eq!(none[0].0.name, crate::i18n::Text::AgentsListNone.text());
    assert_eq!(none[0].1, None);
    let _ = scene.call();
    assert_eq!(scene.host.asked.len(), 2, "the next read is asked afresh");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED — **the Authorized table reads its owner each time**: a row not yet in the file reads
/// *Saving…* and is still revocable; a named profile's row says it is still allowed while the
/// master switch is on, and only then; a refused file lists nothing (the row says why).
///
/// MUTATION: list every row as saved — *Saving…* is never said.
#[test]
fn the_authorized_lines_say_what_the_file_holds() {
    use crate::runtime::agents_rows::grant_lines;
    use bt_workbench::grant::{ConfigRoot, OperationClass, ProgramName};

    let (dir, path) = scratch("folio-grant-records-page-lines");
    let mut store = GrantStore::at(path.clone());
    let profile = AlwaysRecord {
        key: GrantKey {
            program: ProgramName::recognised(crate::attention_map::CODEX).expect("a program"),
            root: ConfigRoot::resolved("C:/Users/someone/.codex").expect("a root"),
            resource: ResourceId::new(ResourceKind::Profile, "p1").expect("an id"),
            class: OperationClass::Operate,
        },
        generation: Generation::new(1),
    };
    assert!(store.record_always(&profile, 1));
    let mut settings = bt_persist::SettingsV1::default();
    settings
        .browser
        .profiles
        .push(bt_persist::BrowserProfileV1 {
            id: "p1".to_owned(),
            name: "school Canvas".to_owned(),
            made: 1,
            used: 0,
            ask_before_acting: false,
            social: false,
            state: bt_persist::BrowserProfileStateV1::Ready,
            store: None,
        });
    let saving = grant_lines(&store, &page_names(&settings), false);
    assert_eq!(saving[0].0.name, "Codex \u{b7} school Canvas");
    assert!(
        saving[0]
            .0
            .detail
            .starts_with(crate::i18n::Text::GrantNoteSaving.text()),
        "{}",
        saving[0].0.detail
    );
    assert!(saving[0].1.is_some(), "a row in force is revocable");
    let _ = store.document().settle();
    let saved = grant_lines(&store, &page_names(&settings), false);
    assert_eq!(
        saved[0].0.detail,
        format!(
            "{} \u{b7} C:/Users/someone/.codex",
            crate::i18n::Text::GrantClassUse.text()
        )
    );
    let switched = grant_lines(&store, &page_names(&settings), true);
    assert!(
        switched[0]
            .0
            .detail
            .starts_with(crate::i18n::Text::GrantStillAllowed.text()),
        "{}",
        switched[0].0.detail
    );

    std::fs::write(&path, b"{ not json").expect("a damaged file");
    let refused = GrantStore::at(path);
    assert!(!refused.keeps_grants());
    assert!(grant_lines(&refused, &page_names(&settings), false).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A grant of named profile `profile` for Codex at `class`.
fn profile_grant(profile: &str, class: bt_workbench::grant::OperationClass) -> AlwaysRecord {
    use bt_workbench::grant::{ConfigRoot, ProgramName};
    AlwaysRecord {
        key: GrantKey {
            program: ProgramName::recognised(crate::attention_map::CODEX).expect("a program"),
            root: ConfigRoot::resolved("C:/Users/someone/.codex").expect("a root"),
            resource: ResourceId::new(ResourceKind::Profile, profile).expect("an id"),
            class,
        },
        generation: Generation::new(1),
    }
}

/// RED (plant P8, Codex's review P1-2) — **a revoke pressed before its row's add has landed is
/// listed as being revoked until both writes settle, never as gone**: the add is on its way and
/// the revoke pressed at once — the row is in neither the table nor the file the store last knew,
/// and the page says *Revoking…*; once the add lands the revoke is the write in flight, still
/// *Revoking…*; once that lands the table says *None.*. A store opened over the file between the
/// two writes — a process that ended there — lists the grant the file holds, saved, with its
/// Revoke (the page had never called it gone); once the removal lands a start lists nothing.
///
/// MUTATION (P8): list only the table and the file's last revision — the row disappears while the
/// add that restores it is still on its way.
#[test]
fn a_revoke_before_its_add_landed_is_listed_until_both_settle() {
    use crate::runtime::agents_rows::grant_lines;
    use bt_workbench::grant::OperationClass;

    let (dir, path) = scratch("folio-grant-records-revoke-before-receipt");
    let settings = bt_persist::SettingsV1::default();
    let mut store = GrantStore::at(path.clone());
    let grant = profile_grant("p1", OperationClass::Read);
    assert!(store.record_always(&grant, 1));
    let mut ended = Ended::default();
    assert!(
        store.revoke_grant(&grant.key, &mut ended),
        "Revoke on a Saving row"
    );
    let revoking = |store: &GrantStore| {
        let lines = grant_lines(store, &page_names(&settings), false);
        assert_eq!(
            lines.len(),
            1,
            "{:?}",
            lines.iter().map(|l| &l.0.detail).collect::<Vec<_>>()
        );
        assert!(
            lines[0]
                .0
                .detail
                .starts_with(crate::i18n::Text::GrantNoteRevoking.text()),
            "{}",
            lines[0].0.detail
        );
        assert_eq!(lines[0].1, None, "no second revoke");
    };
    revoking(&store);
    // The add lands, and the revoke's write is held on this side: the process that ends here
    // leaves the grant on disk.
    store.document().withhold_writes(true);
    let _ = store.document().settle();
    revoking(&store);
    let between = GrantStore::at(path.clone());
    let restarted = grant_lines(&between, &page_names(&settings), false);
    assert_eq!(restarted.len(), 1);
    assert_eq!(
        between.listed()[0],
        ListedGrant {
            key: grant.key.clone(),
            state: ListedState::Saved,
        },
        "a start between the writes lists the grant the file holds, saved"
    );
    assert_eq!(
        restarted[0].1,
        Some(crate::runtime::agents_rows::AgentLineAction::Revoke(
            grant.key.clone()
        )),
        "and offers its Revoke"
    );
    // The revoke's write goes and lands: the table and a later start hold nothing.
    store.document().withhold_writes(false);
    store.document().send_owed();
    let _ = store.document().settle();
    let none = grant_lines(&store, &page_names(&settings), false);
    assert_eq!(none.len(), 1);
    assert_eq!(none[0].0.name, crate::i18n::Text::AgentsListNone.text());
    assert!(GrantStore::at(path.clone()).listed().is_empty());
    store.answers_heard();
    assert_eq!(
        grant_lines(&store, &page_names(&settings), false)[0].1,
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED (Codex's review P2-6, P2-7) — **"still allowed" only where the master switch admits the
/// row, and the line's notes before its folder**: a read of a plain profile is still allowed; a use
/// of a profile marked *Ask before acting*, any grant on a social one and one on a removed profile
/// are not; the notes come first, so a long folder is what a narrow line cuts.
#[test]
fn still_allowed_is_said_where_the_switch_admits_and_before_the_folder() {
    use crate::runtime::agents_rows::grant_lines;
    use bt_workbench::grant::OperationClass;

    let (dir, path) = scratch("folio-grant-records-still-allowed");
    let mut store = GrantStore::at(path);
    for grant in [
        profile_grant("plain", OperationClass::Read),
        profile_grant("asks", OperationClass::Operate),
        profile_grant("asks", OperationClass::Read),
        profile_grant("social", OperationClass::Read),
        profile_grant("gone", OperationClass::Read),
    ] {
        assert!(store.record_always(&grant, 1));
    }
    // The first write, then the one that carries the rest.
    let _ = store.document().settle();
    let _ = store.document().settle();
    let mut settings = bt_persist::SettingsV1::default();
    for (id, ask, social) in [
        ("plain", false, false),
        ("asks", true, false),
        ("social", false, true),
    ] {
        settings
            .browser
            .profiles
            .push(bt_persist::BrowserProfileV1 {
                id: id.to_owned(),
                name: id.to_owned(),
                made: 1,
                used: 0,
                ask_before_acting: ask,
                social,
                state: bt_persist::BrowserProfileStateV1::Ready,
                store: None,
            });
    }
    let lines = grant_lines(&store, &page_names(&settings), true);
    let still = crate::i18n::Text::GrantStillAllowed.text();
    let said = |name: &str, class: &str| {
        lines
            .iter()
            .find(|(line, _)| line.name.ends_with(name) && line.detail.contains(class))
            .map(|(line, _)| line.detail.clone())
            .expect("the row is listed")
    };
    let read = crate::i18n::Text::GrantClassRead.text();
    let used = crate::i18n::Text::GrantClassUse.text();
    assert!(said("plain", read).starts_with(still));
    assert!(
        said("asks", read).starts_with(still),
        "a read of an asking profile"
    );
    assert!(
        !said("asks", used).contains(still),
        "Ask before acting asks a use"
    );
    assert!(!said("social", read).contains(still));
    assert!(!said(crate::i18n::Text::GrantResourceRemoved.text(), read).contains(still));
    assert!(
        said("plain", read).ends_with("C:/Users/someone/.codex"),
        "the folder comes last"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
