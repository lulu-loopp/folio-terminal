//! `grants.json`'s owner's tests (0.5.0 T-05-CARD): an *Always allow* kept and read at start, saved
//! only once the file holds it, keyed by its generation, revoked with the grant door's hook told,
//! a file this build cannot read standing for no grant, and a file changed beside Folio merged by
//! the rows' keys.

use bt_persist::{GrantOperationV1, GrantRecordV1, GrantResourceKindV1, GrantResourceV1, GrantsV1};
use bt_workbench::grant::{
    AlwaysRecord, Generation, GrantKey, GrantRequest, Operation, Resource, ResourceId, ResourceKind,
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
