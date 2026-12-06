//! The store book's rules and the start's sweep, against stand-in holds (0.5.0
//! T-05-BROWSER-PROFILES-MACOS; BMI §10's macOS tests). Run on every platform: nothing here
//! touches WebKit; `tests/macos_webview.rs` asks the real engine the same questions.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use super::*;

/// A page's view and store as the book sees them: let go of when the test says.
#[derive(Clone, Default)]
struct Page(Rc<Cell<bool>>);

impl Page {
    fn hold(&self) -> Box<dyn StoreHold> {
        Box::new(self.clone())
    }

    fn let_go(&self) {
        self.0.set(true);
    }
}

impl StoreHold for Page {
    fn released(&self) -> bool {
        self.0.get()
    }
}

const A: &str = "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b";
const B: &str = "0b6e8f2a-1c3d-4e5f-9a8b-7c6d5e4f3a2b";

fn named(id: &str) -> BrowserProfile {
    BrowserProfile::Named(id.to_owned())
}

fn blank(id: &str) -> BrowserProfile {
    BrowserProfile::Blank(id.to_owned())
}

/// The records under `root`, read on a worker the thread door starts, as the product reads them.
fn read_on_a_worker(root: &std::path::Path) -> Vec<(PathBuf, Result<BlankStoreRecord, String>)> {
    let root = root.to_path_buf();
    crate::spawn_at_priority(
        "blank-store-records-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| read_blank_store_records(worker, &root),
    )
    .expect("the door starts a thread")
    .join()
    .expect("the worker did not panic")
}

/// Where a removal's answer is kept for a test to read back.
type AnswerSlot = Rc<RefCell<Option<Result<(), String>>>>;

/// An answer slot a test reads back.
fn answer_slot() -> (AnswerSlot, StoreAnswer) {
    let slot = Rc::new(RefCell::new(None));
    let into = Rc::clone(&slot);
    (
        slot,
        Box::new(move |outcome| *into.borrow_mut() = Some(outcome)),
    )
}

/// RED (plant P1 of ticket 14) — **a store with a page open is never removed**: while a host is
/// on a named profile its deletion is refused `InUse`; once the host left but its page is not yet
/// let go of, the deletion is refused `BrowserRunning` and a begun removal stays `Releasing`,
/// asking WebKit for nothing; only once the page is released is the store due.
///
/// MUTATION: `stores_due` without the `released()` check (or `may_remove_store` without the
/// hosts arm) — the store is asked for while a page holds it.
#[test]
fn a_store_with_a_page_open_is_refused_and_removed_only_once_the_page_is_let_go_of() {
    let mut book = StoreBook::default();
    let profile = named("p1");
    book.admit_store(&profile, A, None).expect("opened");
    let page = Page::default();
    book.store_held(&profile, page.hold());
    assert_eq!(
        book.may_remove_store(&profile),
        Err(RemovalRefusal::InUse { panes: 1 })
    );
    assert!(book.retire_store(&profile).is_err());
    assert!(
        !book.leave_store(&profile),
        "a named profile is not removed by its close"
    );
    assert_eq!(
        book.may_remove_store(&profile),
        Err(RemovalRefusal::BrowserRunning),
        "the page is closed but not yet let go of"
    );
    let (slot, answer) = answer_slot();
    let Err((refusal, answer)) = book.begin_store_removal(&profile, A, answer) else {
        panic!("a removal begun while the page is held");
    };
    assert_eq!(refusal, RemovalRefusal::BrowserRunning);
    drop(answer);
    assert!(book.stores_due().is_empty(), "nothing is asked of WebKit");
    page.let_go();
    assert_eq!(book.may_remove_store(&profile), Ok(()));
    book.retire_store(&profile).expect("retired");
    let (slot2, answer) = answer_slot();
    book.begin_store_removal(&profile, A, answer)
        .unwrap_or_else(|_| panic!("begun"));
    assert_eq!(book.stores_due(), [A]);
    let StoreNext::Removed { record, answer } = book.store_answered(A, Ok(())) else {
        panic!("removed");
    };
    assert_eq!(record, None);
    answer.expect("the deletion's answer")(Ok(()));
    assert_eq!(*slot2.borrow(), Some(Ok(())));
    assert!(slot.borrow().is_none());
}

/// RED — **a Blank's store is let go of with its last host and removed the turn its page is
/// released, its record deleted last**: the first host's leave leaves the second's store open;
/// the last makes it `Releasing`; a page still held keeps it so for any number of turns; once
/// released it is due once, and its record comes back with the removal.
#[test]
fn a_blanks_store_goes_after_its_last_pane_and_its_page_and_its_record_goes_last() {
    let mut book = StoreBook::default();
    let profile = blank("person-1");
    let record = PathBuf::from("/root/person-1.record");
    book.admit_store(&profile, A, Some(record.clone()))
        .expect("opened");
    book.admit_store(&profile, A, Some(record.clone()))
        .expect("a second host");
    let page = Page::default();
    book.store_held(&profile, page.hold());
    assert!(!book.leave_store(&profile));
    assert_eq!(book.store_life(&profile), Some(StoreLife::Open));
    assert!(
        book.leave_store(&profile),
        "the last host owes a later turn"
    );
    assert_eq!(book.store_life(&profile), Some(StoreLife::Releasing));
    assert_eq!(
        book.admit_store(&profile, A, Some(record.clone())),
        Err(EnvironmentRefusal::Closing(profile.clone())),
        "nothing opens on a store being let go of"
    );
    for _ in 0..3 {
        assert!(book.stores_due().is_empty());
    }
    page.let_go();
    assert_eq!(book.stores_due(), [A]);
    assert!(book.stores_due().is_empty(), "asked once");
    let StoreNext::Removed { record: got, .. } = book.store_answered(A, Ok(())) else {
        panic!("removed");
    };
    assert_eq!(got, Some(record));
    assert_eq!(book.store_life(&profile), None);
    assert_eq!(
        book.blank_store_count(),
        0,
        "its place under the cap is free"
    );
}

/// RED (plant P2 of ticket 14) — **a removed store is never opened again**: WebKit makes a new,
/// empty store under an identifier it removed (measured 2026-12-05), so the book refuses it for
/// every profile, for the life of the process.
///
/// MUTATION: drop the `removed` check from `admit_store` — the removed store opens again.
#[test]
fn a_removed_store_is_never_opened_again() {
    let mut book = StoreBook::default();
    let profile = named("p1");
    let (_, answer) = answer_slot();
    book.begin_store_removal(&profile, A, answer)
        .unwrap_or_else(|_| panic!("begun"));
    assert_eq!(book.stores_due(), [A]);
    assert!(matches!(
        book.store_answered(A, Ok(())),
        StoreNext::Removed { .. }
    ));
    assert!(book.was_removed(A));
    for asker in [named("p1"), named("p2"), blank("person-2")] {
        assert_eq!(
            book.admit_store(&asker, A, None),
            Err(EnvironmentRefusal::StoreRemoved(asker.clone()))
        );
    }
    book.admit_store(&named("p2"), B, None)
        .expect("another store opens");
}

/// RED — **a refused removal is asked again from its answer, at most three times, then left**:
/// WebKit's second refusal ("in use by network process") clears a round later; one that does not
/// clear leaves the Blank's record for the next start and answers a deletion's failure.
#[test]
fn a_refused_removal_is_asked_again_a_bounded_number_of_times_then_left() {
    let mut book = StoreBook::default();
    let profile = blank("person-3");
    let record = PathBuf::from("/root/person-3.record");
    book.admit_store(&profile, A, Some(record.clone()))
        .expect("opened");
    assert!(book.leave_store(&profile));
    assert_eq!(book.stores_due(), [A]);
    let refused = || Err::<(), _>(String::from("Data store is in use (by network process)"));
    assert!(matches!(book.store_answered(A, refused()), StoreNext::Again(store) if store == A));
    assert_eq!(
        book.store_life(&profile),
        Some(StoreLife::Retrying { attempt: 2 }),
        "asked again on a later turn, not from the answer"
    );
    assert!(book.wants_a_turn());
    assert_eq!(book.stores_due(), [A], "the later turn asks");
    assert!(matches!(
        book.store_answered(A, Ok(())),
        StoreNext::Removed { .. }
    ));

    let other = blank("person-4");
    book.admit_store(&other, B, Some(record.clone()))
        .expect("opened");
    assert!(book.leave_store(&other));
    assert_eq!(book.stores_due(), [B]);
    for _ in 1..STORE_REMOVAL_TRIES {
        assert!(matches!(
            book.store_answered(B, refused()),
            StoreNext::Again(_)
        ));
        assert_eq!(book.stores_due(), [B]);
    }
    let StoreNext::Left {
        record: kept, why, ..
    } = book.store_answered(B, refused())
    else {
        panic!("left after {STORE_REMOVAL_TRIES} tries");
    };
    assert_eq!(kept, Some(record));
    assert!(why.contains("in use"));
    assert!(!book.was_removed(B), "a store left is not a removed one");
    assert!(matches!(book.store_answered(B, Ok(())), StoreNext::Unknown));
}

/// RED — **Folio's own profile has no store here and is never removed**; one store is one
/// profile's; the same profile asked with another store is refused; a Blank past the cap is
/// refused with the count, and nobody's store is let go of for it.
#[test]
fn folios_own_is_never_a_store_and_stores_are_one_profiles_each_under_the_cap() {
    let mut book = StoreBook::default();
    assert_eq!(
        book.may_remove_store(&BrowserProfile::Own),
        Err(RemovalRefusal::FolioOwn)
    );
    assert!(book.admit_store(&BrowserProfile::Own, A, None).is_err());
    book.admit_store(&named("p1"), A, None).expect("opened");
    assert_eq!(
        book.admit_store(&named("p2"), A, None),
        Err(EnvironmentRefusal::FolderInUse {
            holder: named("p1")
        })
    );
    assert_eq!(
        book.admit_store(&named("p1"), B, None),
        Err(EnvironmentRefusal::OptionsDiffer(named("p1")))
    );
    let stores = [
        "00000000-0000-4000-8000-000000000001",
        "00000000-0000-4000-8000-000000000002",
        "00000000-0000-4000-8000-000000000003",
        "00000000-0000-4000-8000-000000000004",
        "00000000-0000-4000-8000-000000000005",
    ];
    for (n, store) in stores.iter().take(BLANK_ENVIRONMENT_CAP).enumerate() {
        book.admit_store(&blank(&format!("b{n}")), store, None)
            .expect("under the cap");
    }
    assert!(
        book.leave_store(&blank("b0")),
        "a closing Blank still counts"
    );
    assert_eq!(
        book.admit_store(&blank("b9"), stores[4], None),
        Err(EnvironmentRefusal::CapReached {
            count: BLANK_ENVIRONMENT_CAP,
            limit: BLANK_ENVIRONMENT_CAP
        })
    );
    assert_eq!(book.store_life(&blank("b1")), Some(StoreLife::Open));
}

/// A record as the tests write one.
fn record(id: &str, store: &str, pid: u32) -> BlankStoreRecord {
    BlankStoreRecord {
        id: id.to_owned(),
        store: store.to_owned(),
        folio: ProcessIdentity {
            pid,
            created: 1_764_900_000_000_000,
        },
    }
}

/// RED — **a Blank's record reads back what it was written with, and anything else is not a
/// record**.
#[test]
fn a_blank_stores_record_round_trips_and_a_bad_one_is_not_read() {
    let written = record("person-1", A, 4242);
    let text = written.store_record_text().expect("written");
    assert_eq!(BlankStoreRecord::read_store_record(&text), Ok(written));
    for bad in [
        "",
        "folio-blank-browser 1\nid x\n",
        "folio-blank-store 1\nid x\nfolio 1 2\n",
        "folio-blank-store 1\nid x\nstore a\nstore b\nfolio 1 2\n",
        "folio-blank-store 1\nid x\nstore a\nfolio one 2\n",
        "folio-blank-store 1\nid x\nstore a\nfolio 1 2\nfolder /x\n",
    ] {
        assert!(BlankStoreRecord::read_store_record(bad).is_err(), "{bad:?}");
    }
    assert!(record("a b", A, 1).store_record_text().is_err());
}

/// RED (plant P3 of ticket 14) — **the start's sweep removes only what this data folder's
/// records name**: a Blank whose Folio is gone has its store removed and its record after; a
/// running Folio's Blank, a record whose Folio cannot be asked and an unreadable record are left;
/// an identifier no record names — a named profile's of another data folder, or a Folio's that
/// lost its records — is counted, never removed (ruling Q1, 2026-12-05: every data folder on a
/// Mac shares the application's one store area, and a removal reaches across processes).
///
/// MUTATION: add the unnamed identifiers to `remove` — another data folder's profiles go.
#[test]
fn the_sweep_removes_only_what_the_records_name_and_counts_the_rest() {
    let dead = record("person-1", A, 1);
    let alive = record("person-2", B, 2);
    let unknown = record("person-3", "00000000-0000-4000-8000-00000000000c", 3);
    let records = vec![
        (PathBuf::from("/r/person-1.record"), Ok(dead.clone())),
        (PathBuf::from("/r/person-2.record"), Ok(alive)),
        (PathBuf::from("/r/person-3.record"), Ok(unknown)),
        (
            PathBuf::from("/r/torn.record"),
            Err(String::from("not a Blank store's cleanup record")),
        ),
    ];
    let named_here = "00000000-0000-4000-8000-0000000000aa";
    let another_folders = "00000000-0000-4000-8000-0000000000bb";
    let lost = "00000000-0000-4000-8000-0000000000cc";
    let listed: BTreeSet<String> = [A, B, named_here, another_folders, lost]
        .iter()
        .map(|store| (*store).to_owned())
        .collect();
    let named: BTreeSet<String> = [named_here.to_owned()].into();
    let sweep = plan_store_sweep(records, &named, &listed, &|folio| match folio.pid {
        1 => SweepLiveness::Dead,
        2 => SweepLiveness::Alive,
        _ => SweepLiveness::Unknown(String::from("access refused")),
    });
    assert_eq!(
        sweep.remove,
        [(
            String::from("person-1"),
            A.to_owned(),
            PathBuf::from("/r/person-1.record")
        )]
    );
    assert_eq!(
        sweep.another_instance,
        [PathBuf::from("/r/person-2.record")]
    );
    assert_eq!(sweep.left.len(), 2);
    assert_eq!(
        sweep.unnamed, 2,
        "another data folder's and a lost one: counted"
    );
}

/// RED — **a swept store is removed through the book, and its record goes last**; one this
/// process has open is not swept.
#[test]
fn a_swept_store_goes_through_the_book_and_an_open_one_is_not_swept() {
    let mut book = StoreBook::default();
    let record = PathBuf::from("/r/person-1.record");
    assert!(book.sweep_store(&blank("person-1"), A, record.clone()));
    assert_eq!(
        book.stores_due(),
        [A],
        "the pump that follows the sweep asks"
    );
    let StoreNext::Removed { record: got, .. } = book.store_answered(A, Ok(())) else {
        panic!("removed");
    };
    assert_eq!(got, Some(record));
    book.admit_store(&blank("person-2"), B, None)
        .expect("opened");
    assert!(!book.sweep_store(&blank("person-9"), B, PathBuf::from("/r/x.record")));
}

/// RED — **the records are read from the Blank root, each file on its own**: a missing root holds
/// none; a torn file is read as unreadable, not as nothing.
#[test]
fn the_blank_records_are_read_one_file_each() {
    let root = bt_testpath::temp_path("bt-platform-blank-stores");
    assert!(read_on_a_worker(&root).is_empty());
    std::fs::create_dir_all(&root).expect("a scratch root");
    std::fs::write(
        root.join("person-1.record"),
        record("person-1", A, 1).store_record_text().expect("text"),
    )
    .expect("written");
    std::fs::write(root.join("torn.record"), "folio-blank-store 1\nid").expect("written");
    std::fs::write(root.join("other.txt"), "not a record").expect("written");
    let read = read_on_a_worker(&root);
    std::fs::remove_dir_all(&root).expect("the scratch root removed");
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].1, Ok(record("person-1", A, 1)));
    assert!(read[1].1.is_err());
}

// ── The order carried out, against an engine that may answer inside the call ──

/// **A stand-in engine and loop** (`StoreEffects`): asks are written down and answered at once,
/// inside the call, as WebKit can; a later turn asked for is owed — one at a time, as the main
/// queue's is — and runs only when the test runs it.
#[derive(Clone)]
struct Engine {
    book: Rc<RefCell<StoreBook>>,
    state: Rc<RefCell<EngineState>>,
}

#[derive(Default)]
struct EngineState {
    unavailable: bool,
    answers: std::collections::VecDeque<Result<(), String>>,
    asked: Vec<String>,
    turn_owed: bool,
    records: Vec<PathBuf>,
    said: Vec<String>,
}

impl Engine {
    fn new() -> Self {
        Self {
            book: Rc::new(RefCell::new(StoreBook::default())),
            state: Rc::new(RefCell::new(EngineState::default())),
        }
    }

    /// The loop's later turn, as the platform runs it.
    fn run_turn(&self) {
        self.state.borrow_mut().turn_owed = false;
        pump_stores(&self.book, self);
    }

    fn asked(&self) -> Vec<String> {
        self.state.borrow().asked.clone()
    }

    fn turns_owed(&self) -> usize {
        usize::from(self.state.borrow().turn_owed)
    }
}

impl StoreEffects for Engine {
    fn stores_available(&self) -> bool {
        !self.state.borrow().unavailable
    }

    fn ask_removal(&self, store: &str) {
        let outcome = {
            let mut state = self.state.borrow_mut();
            state.asked.push(store.to_owned());
            state.answers.pop_front().unwrap_or(Ok(()))
        };
        answer_store(&self.book, store, outcome, self);
    }

    fn next_turn(&self) {
        self.state.borrow_mut().turn_owed = true;
    }

    fn record_removed(&self, record: PathBuf) {
        self.state.borrow_mut().records.push(record);
    }

    fn say(&self, line: String) {
        self.state.borrow_mut().said.push(line);
    }
}

/// RED (Codex review of ticket 14, item 3) — **a refusal WebKit gives inside the call is asked
/// again on a later turn, never from its answer**: the first ask is refused at once; nothing is
/// asked again until the loop runs the turn the refusal asked for, and that turn's ask removes it.
///
/// MUTATION: answer `StoreNext::Again` by asking again from `answer_store` — all three asks land
/// in the first call, and the store is left before the loop ever turns.
#[test]
fn a_refusal_inside_the_call_is_asked_again_on_a_later_turn() {
    let engine = Engine::new();
    engine
        .state
        .borrow_mut()
        .answers
        .push_back(Err(String::from("Data store is in use")));
    let (slot, answer) = answer_slot();
    remove_store(&engine.book, &named("p1"), A, answer, &engine);
    assert_eq!(engine.asked(), [A], "one ask in the first turn");
    assert_eq!(engine.turns_owed(), 1, "a later turn is asked for");
    assert!(slot.borrow().is_none(), "nothing is told yet");
    assert_eq!(
        engine.book.borrow().store_life(&named("p1")),
        Some(StoreLife::Retrying { attempt: 2 })
    );
    engine.run_turn();
    assert_eq!(engine.asked(), [A, A], "the later turn asks again");
    assert_eq!(*slot.borrow(), Some(Ok(())));
    assert!(engine.book.borrow().was_removed(A));
    assert_eq!(engine.turns_owed(), 0, "nothing more is owed");
}

/// RED (Codex review of ticket 14, item 4) — **a page released after the close's own turn is
/// collected on a cleanup turn, with no other event**: the close's pump finds the page still held
/// and asks for a later turn; the page is let go of; the turn it asked for removes the store and
/// its record. A page never let go of is given [`STORE_CLEANUP_TURNS`] turns, then no more.
///
/// MUTATION: `wants_a_turn` answers only for refused stores — the release is never collected.
#[test]
fn a_release_after_the_close_is_collected_on_a_cleanup_turn_with_no_other_event() {
    let engine = Engine::new();
    let profile = blank("person-7");
    let record = PathBuf::from("/r/person-7.record");
    let page = Page::default();
    {
        let mut book = engine.book.borrow_mut();
        book.admit_store(&profile, A, Some(record.clone()))
            .expect("opened");
        book.store_held(&profile, page.hold());
        assert!(book.leave_store(&profile));
    }
    engine.run_turn();
    assert!(engine.asked().is_empty(), "the page is still held");
    assert_eq!(engine.turns_owed(), 1, "a cleanup turn is asked for");
    page.let_go();
    engine.run_turn();
    assert_eq!(engine.asked(), [A]);
    assert_eq!(engine.state.borrow().records, [record]);
    assert_eq!(engine.turns_owed(), 0);

    let held = Page::default();
    let other = blank("person-8");
    {
        let mut book = engine.book.borrow_mut();
        book.admit_store(&other, B, None).expect("opened");
        book.store_held(&other, held.hold());
        assert!(book.leave_store(&other));
    }
    engine.run_turn();
    let mut turns = 0;
    while engine.turns_owed() > 0 {
        engine.run_turn();
        turns += 1;
        assert!(
            turns <= STORE_CLEANUP_TURNS,
            "the cleanup turns are bounded"
        );
    }
    assert_eq!(turns, STORE_CLEANUP_TURNS - 1);
    assert_eq!(
        engine.book.borrow().store_life(&other),
        Some(StoreLife::Releasing),
        "left for the next pump any event brings, and the next start"
    );
}

/// RED (Codex review of ticket 14, capability nit) — **a deletion recovered on a Mac without the
/// stores calls nothing**: the deletion is told it failed — its record stays marked — and nothing
/// is asked, no turn is asked for, and the book is untouched.
///
/// MUTATION: drop the `stores_available` check from `remove_store` — the engine is asked.
#[test]
fn a_recovered_deletion_without_the_stores_calls_nothing() {
    let engine = Engine::new();
    engine.state.borrow_mut().unavailable = true;
    let (slot, answer) = answer_slot();
    remove_store(&engine.book, &named("p1"), A, answer, &engine);
    assert!(matches!(&*slot.borrow(), Some(Err(_))));
    assert!(engine.asked().is_empty());
    assert_eq!(engine.turns_owed(), 0);
    assert_eq!(engine.book.borrow().store_life(&named("p1")), None);
}

/// RED (Codex review of ticket 14, item 2) — **a failed look at a record's Folio never reads as
/// gone**: running at the recorded instant is alive; no process, or another under its pid, is
/// dead; a look the system could not make is unknown, and the sweep keeps the record and its
/// store.
///
/// MUTATION: map `Err` to `Dead` in `liveness_from` — a refused look authorises a removal.
#[test]
fn a_failed_look_at_a_records_folio_is_unknown_and_keeps_the_store() {
    let folio = ProcessIdentity {
        pid: 7,
        created: 42,
    };
    assert_eq!(liveness_from(Ok(Some(42)), folio), SweepLiveness::Alive);
    assert_eq!(liveness_from(Ok(Some(43)), folio), SweepLiveness::Dead);
    assert_eq!(liveness_from(Ok(None), folio), SweepLiveness::Dead);
    let refused = liveness_from(Err(String::from("refused")), folio);
    assert_eq!(refused, SweepLiveness::Unknown(String::from("refused")));
    let sweep = plan_store_sweep(
        vec![(PathBuf::from("/r/p.record"), Ok(record("person-9", A, 7)))],
        &BTreeSet::new(),
        &[A.to_owned()].into(),
        &|folio| {
            liveness_from(
                Err(format!("process {} could not be asked about", folio.pid)),
                folio,
            )
        },
    );
    assert!(
        sweep.remove.is_empty(),
        "nothing is removed on a failed look"
    );
    assert_eq!(sweep.left.len(), 1);
}

/// RED (Codex's second pass on ticket 14, item 2) — **removals begun one after another before the
/// loop turns each make their first ask only**: three deletions — a start's recovery loop — each
/// refused inside the call are asked once each; none is asked again, and a held Blank's cleanup
/// count does not move, until the scheduled turn runs; that turn asks each again and removes it.
///
/// MUTATION: begin a removal with `pump_stores` (the scheduled turn) instead of `ask_first` — the
/// second deletion asks the first again, the third exhausts it, all before the loop turns.
#[test]
fn removals_begun_before_the_loop_turns_make_their_first_ask_only() {
    let engine = Engine::new();
    let held = Page::default();
    {
        let mut book = engine.book.borrow_mut();
        book.admit_store(&blank("person-5"), B, None)
            .expect("opened");
        book.store_held(&blank("person-5"), held.hold());
        assert!(book.leave_store(&blank("person-5")));
    }
    let stores = [
        "6f1c2a3b-4d5e-4f60-8a7b-000000000001",
        "6f1c2a3b-4d5e-4f60-8a7b-000000000002",
        "6f1c2a3b-4d5e-4f60-8a7b-000000000003",
    ];
    let mut slots = Vec::new();
    for (index, store) in stores.iter().enumerate() {
        engine
            .state
            .borrow_mut()
            .answers
            .push_back(Err(String::from("Data store is in use")));
        let (slot, answer) = answer_slot();
        slots.push(slot);
        remove_store(
            &engine.book,
            &named(&format!("p{index}")),
            store,
            answer,
            &engine,
        );
    }
    assert_eq!(engine.asked(), stores, "one ask each, nothing asked again");
    for (index, store) in stores.iter().enumerate() {
        assert_eq!(
            engine
                .book
                .borrow()
                .store_life(&named(&format!("p{index}"))),
            Some(StoreLife::Retrying { attempt: 2 }),
            "{store} waits for the scheduled turn"
        );
    }
    assert!(slots.iter().all(|slot| slot.borrow().is_none()));
    assert_eq!(engine.turns_owed(), 1);
    let mut turns = 0;
    held.let_go();
    while engine.turns_owed() > 0 {
        engine.run_turn();
        turns += 1;
        assert!(turns <= STORE_CLEANUP_TURNS);
    }
    assert_eq!(turns, 1, "one scheduled turn removes all four");
    assert_eq!(
        engine.asked().len(),
        7,
        "each deletion asked twice, and the Blank once"
    );
    assert!(slots.iter().all(|slot| *slot.borrow() == Some(Ok(()))));
    assert_eq!(engine.book.borrow().store_life(&blank("person-5")), None);
}
