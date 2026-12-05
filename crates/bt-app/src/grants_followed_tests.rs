//! **`grants.json` followed live, through the product's own roads** (0.5.0 T-05-CARD, the fix
//! round of 2026-12-04, Codex P1 1 and 2): a headless application with its storage worker, its
//! storage watch and its one storage drain (`FolioApp::take_document_answers`). The file is
//! changed beside Folio — a row's generation renewed, the file deleted, the file damaged — and
//! nothing but the watch's re-read and the drain carries the change in: no write of Folio's
//! follows it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bt_workbench::grant::{AlwaysRecord, GrantKey, GrantRequest, Requester};

use crate::grant_card::grant_card_tests::{agent_in_session, read_by};
use crate::grant_records::GRANTS_FILE_NAME;
use crate::headless::{HeadlessApplication, HeadlessFolio};
use crate::test_support::{leaf_saying, tab_holding};

/// A headless application whose one pane runs an agent: the application, its data folder, and
/// the agent as the grant door names it.
fn application_with_an_agent(tag: &str) -> (HeadlessApplication, PathBuf, Requester) {
    let mut folio = HeadlessFolio::with_tabs(tag, vec![tab_holding(leaf_saying("agent"))], 0);
    let session = folio.runtime().focused_pane().expect("the pane").identity;
    let asker = agent_in_session(&mut folio.app.session_registry, session);
    let root = folio.scratch.0.clone();
    (HeadlessApplication::of(folio), root, asker)
}

fn app(application: &mut HeadlessApplication) -> &mut crate::App<crate::headless::Headless> {
    application.folio.app.as_mut().expect("the application")
}

/// The *Always allow* `request`'s card would hand over.
fn always(request: &GrantRequest) -> AlwaysRecord {
    AlwaysRecord {
        key: request
            .grant_key_of()
            .expect("a read may be always allowed"),
        generation: request.resource().generation(),
    }
}

/// **The application's own drain, turned until `done`** — the turns the storage lane's wake
/// brings (`AppEvent::DocumentsAnswered`), within the lane suite's patience.
fn drain_until(
    application: &mut HeadlessApplication,
    what: &str,
    done: impl Fn(&crate::App<crate::headless::Headless>) -> bool,
) {
    crate::lane::wait_until(what, || {
        application
            .folio
            .take_document_answers()
            .expect("the answers are heard");
        done(app(application))
    });
}

/// **The folder's ear hears `grants.json` named, and the watch's quiet window passes**: the
/// window's own storage watch asks the re-read, as the loop's turn does.
fn the_watch_hears_the_file(application: &mut HeadlessApplication, root: &Path) {
    let heard = Instant::now();
    let listener = app(application).storage_watch.listener_on(move || heard);
    listener(
        root,
        bt_platform::DirChange::Named(&[OsString::from(GRANTS_FILE_NAME)]),
    );
    application
        .runtime()
        .advance_storage_watch(heard + crate::watch_clock::WATCH_QUIET)
        .expect("the watch turns");
}

/// An *Always allow* on `request`, kept and landed through the worker.
fn kept_and_landed(application: &mut HeadlessApplication, request: &GrantRequest) -> GrantKey {
    let record = always(request);
    assert!(app(application).grant_store.record_always(&record, 1));
    drain_until(application, "the grant lands", |app| {
        app.grant_store.is_grant_saved(&record.key)
    });
    record.key
}

/// RED (Codex P1 1) — **a grant deleted beside Folio is withdrawn by the watch's re-read and the
/// drain, with no write of Folio's after it**: the file is removed; the watch asks the re-read;
/// the drain merges what it read, puts the empty table in force, and hands the key to the
/// revocation owner.
///
/// MUTATIONS: leave `Document::Grants` out of `advance_storage_watch` — nothing reads the file
/// again and the grant stands; project nothing in `GrantStore::answers_heard` (drop
/// `self.document.project(in_force)`) — the merge happens and the lookup still reads the old
/// table.
#[test]
fn a_grant_deleted_beside_folio_is_withdrawn_through_the_watch_and_the_drain() {
    let (mut application, root, asker) = application_with_an_agent("grants-followed-deleted");
    let request = read_by(&asker);
    let key = kept_and_landed(&mut application, &request);
    assert!(app(&mut application).grant_store.grant_matches(&request));

    std::fs::remove_file(root.join(GRANTS_FILE_NAME)).expect("the person deletes the file");
    the_watch_hears_the_file(&mut application, &root);
    drain_until(&mut application, "the deletion is followed", |app| {
        !app.grant_store.grant_matches(&request)
    });
    assert_eq!(
        app(&mut application).grant_store.withdrawn_grants(),
        std::slice::from_ref(&key),
        "the revocation owner is handed the key"
    );
    assert!(
        app(&mut application).grant_store.keeps_grants(),
        "no file is no grant, not a refusal"
    );
}

/// RED (Codex P1 1) — **a grant renewed beside Folio is followed**: the file's row for the key
/// moves to the next generation; after the watch and the drain the old generation stands for
/// nothing, the new one is in force, and the old row's key is handed to the revocation owner.
#[test]
fn a_grant_changed_beside_folio_is_followed_through_the_watch_and_the_drain() {
    let (mut application, root, asker) = application_with_an_agent("grants-followed-changed");
    let request = read_by(&asker);
    let key = kept_and_landed(&mut application, &request);

    let path = root.join(GRANTS_FILE_NAME);
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("the file")).expect("JSON");
    file["grants"][0]["generation"] = serde_json::Value::from(3);
    std::fs::write(&path, serde_json::to_vec(&file).expect("JSON")).expect("edited");
    the_watch_hears_the_file(&mut application, &root);
    drain_until(&mut application, "the edit is followed", |app| {
        !app.grant_store.grant_matches(&request)
    });
    let renewed = GrantRequest::new(
        asker.clone(),
        bt_workbench::grant::Resource::new(
            request.resource().id().clone(),
            bt_workbench::grant::Generation::new(3),
            "Work mail",
        ),
        bt_workbench::grant::Operation::Read,
    );
    assert!(app(&mut application).grant_store.grant_matches(&renewed));
    assert_eq!(
        app(&mut application).grant_store.withdrawn_grants(),
        std::slice::from_ref(&key)
    );
}

/// RED (Codex P1 2) — **a `grants.json` damaged while Folio runs is refused through the watch and
/// the drain**: no grant stands, *Always allow* is neither offered nor recorded, and the damaged
/// bytes are not written over.
#[test]
fn a_grants_file_damaged_while_folio_runs_is_refused_through_the_drain() {
    let (mut application, root, asker) = application_with_an_agent("grants-followed-damaged");
    let request = read_by(&asker);
    let key = kept_and_landed(&mut application, &request);

    let path = root.join(GRANTS_FILE_NAME);
    std::fs::write(&path, b"{ damaged").expect("damaged");
    the_watch_hears_the_file(&mut application, &root);
    drain_until(&mut application, "the damage is followed", |app| {
        !app.grant_store.keeps_grants()
    });
    assert!(!app(&mut application).grant_store.grant_matches(&request));
    assert_eq!(
        app(&mut application).grant_store.withdrawn_grants(),
        std::slice::from_ref(&key)
    );
    assert!(
        !app(&mut application)
            .grant_store
            .record_always(&always(&request), 2)
    );
    application
        .folio
        .take_document_answers()
        .expect("a later drain");
    assert_eq!(
        std::fs::read(&path).expect("the file"),
        b"{ damaged",
        "not written over"
    );
}

/// RED (Codex second pass, 2026-12-04, P1 1) — **a `grants.json` damaged beside Folio and met
/// by Folio's own write is refused through the drain, before the watch reads it again**: the
/// write's precondition finds the damaged bytes (`Moved`), the drain hears that the file will
/// not read, no grant stands, the key goes to the revocation owner, *Always allow* records
/// nothing, and the damaged bytes stay. Mended and heard by the watch, the file is in force
/// again and Folio writes again.
///
/// MUTATION: drop `found_unreadable` in `DocumentState::on_document` — the grant stays in force
/// and *Always allow* stays offered until the watch happens to read the file.
#[test]
fn a_grants_file_damaged_and_met_by_a_write_is_refused_through_the_drain() {
    let (mut application, root, asker) = application_with_an_agent("grants-followed-moved");
    let request = read_by(&asker);
    let key = kept_and_landed(&mut application, &request);

    let path = root.join(GRANTS_FILE_NAME);
    std::fs::write(&path, b"{ damaged").expect("damaged");
    let renewed = GrantRequest::new(
        asker.clone(),
        bt_workbench::grant::Resource::new(
            request.resource().id().clone(),
            bt_workbench::grant::Generation::new(3),
            "Work mail",
        ),
        bt_workbench::grant::Operation::Read,
    );
    assert!(
        app(&mut application)
            .grant_store
            .record_always(&always(&renewed), 2)
    );
    drain_until(&mut application, "the write meets the damage", |app| {
        !app.grant_store.keeps_grants()
    });
    assert!(!app(&mut application).grant_store.grant_matches(&request));
    assert!(!app(&mut application).grant_store.grant_matches(&renewed));
    assert_eq!(
        app(&mut application).grant_store.withdrawn_grants(),
        std::slice::from_ref(&key)
    );
    assert!(
        !app(&mut application)
            .grant_store
            .record_always(&always(&renewed), 3)
    );
    application
        .folio
        .take_document_answers()
        .expect("a later drain");
    assert_eq!(
        std::fs::read(&path).expect("the file"),
        b"{ damaged",
        "not written over"
    );

    let mended = bt_persist::serialize_grants(&bt_persist::GrantsV1::default()).expect("a table");
    std::fs::write(&path, mended).expect("mended");
    the_watch_hears_the_file(&mut application, &root);
    drain_until(&mut application, "the mended file is followed", |app| {
        app.grant_store.keeps_grants()
    });
    let record = always(&renewed);
    assert!(app(&mut application).grant_store.record_always(&record, 4));
    drain_until(&mut application, "Folio writes again", |app| {
        app.grant_store.is_grant_saved(&record.key)
    });
}
