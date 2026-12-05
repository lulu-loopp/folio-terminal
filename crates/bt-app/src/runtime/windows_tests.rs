//! **The windows module's doors, driven on a headless window**: the close an exit's answer asks
//! for is taken by the event loop through [`crate::Runtime::take_close_request`], once
//! (T-DISPATCHER-WRITES-INTO-DOORS); and every group of the window's doors to the system — its
//! place, its dress, the keyboard and the foreground, attention, the taskbar button, the system's
//! news, a page's place — is driven through the runtime's own code
//! (T-NATIVE-HANDLE-BEHIND-THE-SEAM).
//!
//! And a close that waits for the saves on their way (T-CLOSE-GATE-WAITS, S-6b): a pane's, a tab's
//! or a window's close over buffers whose saves are on the storage worker, held by the gate across
//! turns and decided on the saves' answers, on a headless window and the real storage lane.

use crate::headless::{
    HeadlessApplication, HeadlessFolio, HeadlessParts, Ledger, PlatformAnswers, WindowEffect,
    headless_window,
};
use crate::test_support::{
    buffer_saying, host_spelling, leaf_saying, ringing_tab, tab_holding, tab_with_a_preview,
};
use crate::{preview_edit, restore};
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::WindowEvent;
use winit::window::WindowId;

/// RED (T-SUMMON-DIRTY-PREVIEW) — **a close request is taken once, through the windows door**:
/// a window the OS asked to close over an unsaved edit is answered `Discard`, which re-requests
/// its own close; the event loop's take hands that close over, and a second take finds nothing —
/// the next event closes nothing.
///
/// MUTATION: make `take_close_request` read the request without taking it
/// (`self.window.window_close_requested`) — the second take's assertion goes red; write the field
/// from `FolioApp::on_window_event` instead of calling the door — the ownership census
/// (`bt-source`'s `census` test) goes red on a second writer.
#[test]
fn a_close_request_is_taken_once_through_the_windows_door() {
    let path = host_spelling(r"C:\w\notes.md");
    let mut buffer = buffer_saying(&path, "notes.md", "one\n");
    let mut caret = preview_edit::EditCaret::default();
    let body = buffer.content().cloned().expect("the head landed");
    caret.place(&body, 4, false);
    assert!(
        buffer.edit_by_caret(&mut caret, |content, caret| {
            preview_edit::insert(content, caret, "typed by hand")
        }),
        "the keystroke landed"
    );
    let (tab, _) = tab_with_a_preview(1, vec![buffer]);
    let mut folio = HeadlessFolio::with_tabs("close-request-door", vec![tab], 0);
    // The switch off: with it on, this last window's close puts it away and asks nothing (0.4.10
    // plan row 87, part 87a, T2).
    let mut settings = folio.app.settings_store.loaded().clone();
    settings.close_keeps_running = false;
    assert!(folio.app.settings_store.store(settings));
    let mut application = HeadlessApplication::of(folio);
    let window = application.id;

    application.window_event(WindowEvent::CloseRequested);
    let mut runtime = application.runtime();
    assert_eq!(
        runtime.window.dirty_gate.request(),
        Some(&restore::GateRequest::Shut),
        "the OS close asks first"
    );
    assert_eq!(
        runtime.take_close_request(),
        None,
        "nothing is requested while the question is up"
    );
    runtime
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");

    assert_eq!(
        runtime.take_close_request(),
        Some(window),
        "Discard re-requests this window's close"
    );
    assert_eq!(
        runtime.take_close_request(),
        None,
        "and the request is spent by the taking"
    );
}

/// One application with two ordinary windows, `1` and `2`, so that closing either is a window
/// going and not the run ending; window `1`'s question is up, asking about `request`.
fn two_windows_asking(tag: &str, request: restore::GateRequest) -> HeadlessApplication {
    let folio = HeadlessFolio::with_tabs(tag, vec![ringing_tab(1, 1)], 0);
    let second = headless_window(
        &folio.app,
        HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![ringing_tab(2, 1)],
        0,
    );
    let mut application = HeadlessApplication::of(folio);
    application.folio.windows.insert(WindowId::from(2), second);
    application.runtime().window.dirty_gate.open(request);
    application
}

/// Whether the application has told window `id` to go.
fn is_leaving(application: &mut HeadlessApplication, id: WindowId) -> bool {
    application
        .folio
        .windows
        .get_mut(id)
        .is_some_and(|window| window.leaving.is_some())
}

/// RED (T-SUMMON-DIRTY-PREVIEW) — **the event loop spends a re-requested close on the window it
/// names**: answered `Discard`, a window's own shut closes that window at the tail of the next
/// event it dispatches; the run's end answered in one window closes the *other* window it names,
/// and the answering window stays.
///
/// MUTATION: drop the `runtime.take_close_request()` call from the tail of
/// `FolioApp::on_window_event` (`let requested = None;`) — the first case's first assertion goes
/// red; match nothing in place of `requested.filter(|closing| *closing != window_id)` — the
/// second case's first assertion goes red.
#[test]
fn the_dispatcher_closes_the_window_a_close_request_names() {
    let one = WindowId::from(1);
    let two = WindowId::from(2);

    // Its own close.
    let mut application = two_windows_asking("close-tail-self", restore::GateRequest::Shut);
    application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");
    application.window_event(WindowEvent::Focused(true));
    assert!(
        is_leaving(&mut application, one),
        "the window whose shut was answered goes"
    );
    assert!(
        !is_leaving(&mut application, two),
        "and the other window stays"
    );

    // Another window's close, re-run from the window where it was answered.
    let mut application = two_windows_asking(
        "close-tail-other",
        restore::GateRequest::ShutWithTheRun(two),
    );
    application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");
    application.window_event(WindowEvent::Focused(true));
    assert!(
        is_leaving(&mut application, two),
        "the window the answer names goes"
    );
    assert!(
        !is_leaving(&mut application, one),
        "and the window that answered stays"
    );
}

// ── a close that waits for the saves on their way (S-6b, T-CLOSE-GATE-WAITS) ──

/// **A window whose tabs each hold one preview of a real file typed into**, its saves handed to
/// a storage lane whose queue the test serves (`persist::StorageLane::scripted`: the real lane,
/// the test the worker), beside a second window — so that closing the first is a window going
/// and not the run ending.
struct Saving {
    application: HeadlessApplication,
    jobs: crate::persist::ScriptedJobs,
    /// The preview seat of each tab, in tab order.
    seats: Vec<bt_layout::SeatId>,
    /// The file behind each tab's buffer, in tab order.
    paths: Vec<std::path::PathBuf>,
    dir: std::path::PathBuf,
}

/// The body every file starts with, and what is typed into each.
const READ: &str = "第一行 first line\n";
const TYPED: &str = "第二行 typed by hand\n";

impl Saving {
    /// One tab per name, each with its buffer typed into and nothing sent yet.
    fn open(tag: &str, names: &[&str]) -> Self {
        let dir = crate::test_support::disk_scratch(&format!("close-gate-{tag}"));
        let mut tabs = Vec::new();
        let mut seats = Vec::new();
        let mut paths = Vec::new();
        for (at, name) in names.iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, READ).expect("the file is written");
            let mut buffer = crate::test_support::buffer_read_from(&path);
            assert!(buffer.edit_content(|body| {
                body.push_str(TYPED);
                true
            }));
            assert!(buffer.dirty(), "there is unsaved work in {name}");
            let (tab, seat) = tab_with_a_preview(at as u64 + 1, vec![buffer]);
            tabs.push(tab);
            seats.push(seat);
            paths.push(path);
        }
        let mut folio = HeadlessFolio::with_tabs(tag, tabs, 0);
        let (lane, jobs) = crate::persist::StorageLane::scripted();
        folio.app.storage_on(crate::persist::SessionStore::at_on(
            dir.join("session.json"),
            dir.join("session.lock"),
            lane,
        ));
        let other = headless_window(
            &folio.app,
            HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
            vec![ringing_tab(9, 1)],
            0,
        );
        let mut application = HeadlessApplication::of(folio);
        application.folio.windows.insert(WindowId::from(2), other);
        Self {
            application,
            jobs,
            seats,
            paths,
            dir,
        }
    }

    /// The surface tab `at`'s preview pane is.
    fn surface(&self, at: usize) -> crate::PreviewSurface {
        crate::test_support::seat_of(crate::TabId(at as u64 + 1), self.seats[at])
    }

    /// `Ctrl+S` on tab `at`'s pane: the save handed to the storage worker, as the press hands it.
    fn press_save(&mut self, at: usize) {
        let surface = self.surface(at);
        let mut runtime = self.application.runtime();
        let crate::Runtime { app, window } = &mut runtime;
        let pool = &mut window.tabs[at].preview_pool;
        let source = pool
            .buffers()
            .next()
            .expect("the tab's buffer")
            .source()
            .clone();
        let buffer = pool.get_mut(&source).expect("the tab's buffer");
        assert_eq!(
            buffer.request_save(&mut app.preview_saves, surface),
            crate::preview::SaveAsked::Sent,
            "the save is handed to the worker"
        );
    }

    /// Type into tab `at`'s buffer once more.
    fn type_again(&mut self, at: usize) {
        let runtime = self.application.runtime();
        let pool = &mut runtime.window.tabs[at].preview_pool;
        let source = pool
            .buffers()
            .next()
            .expect("the tab's buffer")
            .source()
            .clone();
        let buffer = pool.get_mut(&source).expect("the tab's buffer");
        assert!(buffer.edit_content(|body| {
            body.push_str("又一行 once more\n");
            true
        }));
    }

    /// **The worker serves the next save**, `crossing` written into the file under it.
    fn serve(&self, crossing: Option<&str>) {
        let job = crate::test_support::next_document(&self.jobs);
        let _ = crate::test_support::serve_on_a_worker(
            job,
            crossing.map(|bytes| bytes.as_bytes().to_vec()),
        );
    }

    /// **The worker ends** with every save it holds unanswered: the test lets its queue go, and
    /// the lane's ledger ends what is owed `WorkerGone`.
    fn end_the_worker(&mut self) {
        let (_, unserved) = crate::persist::StorageLane::scripted();
        drop(std::mem::replace(&mut self.jobs, unserved));
    }

    /// **One turn after the worker's wake**: the answers heard by the buffers
    /// (`AppEvent::DocumentsAnswered`), then the turn's look at every waiting close, at `now`.
    fn turn_at(&mut self, now: Instant) {
        self.application
            .folio
            .take_document_answers()
            .expect("the answers are heard");
        self.application
            .folio
            .settle_close_waits(&self.application.event_loop, now)
            .expect("the waiting closes are looked at");
    }

    fn turn(&mut self) {
        self.turn_at(Instant::now());
    }

    /// The question up in the first window, if one is.
    fn asked(&mut self) -> Option<restore::GateRequest> {
        self.application
            .runtime()
            .window
            .dirty_gate
            .request()
            .cloned()
    }

    /// Whether a close waits in the first window.
    fn waits(&mut self) -> bool {
        self.application
            .runtime()
            .window
            .dirty_gate
            .waiting()
            .is_some()
    }

    /// Whether tab `at`'s preview pane is still in its tree.
    fn pane_stands(&mut self, at: usize) -> bool {
        let seat = self.seats[at];
        self.application.runtime().window.tabs[at]
            .seats
            .tree()
            .find_seat(seat)
            .is_some()
    }

    /// What tab `at`'s pane says, if anything.
    fn pane_says(&mut self, at: usize) -> Option<String> {
        let surface = self.surface(at);
        self.application
            .runtime()
            .preview_pane(surface)
            .and_then(|pane| pane.notice().map(|(said, _)| said.clone()))
    }

    /// What the file behind tab `at` holds.
    fn file(&self, at: usize) -> String {
        std::fs::read_to_string(&self.paths[at]).expect("the file reads back")
    }

    /// Whether window `id` has been told to go.
    fn leaving(&mut self, id: u64) -> bool {
        is_leaving(&mut self.application, WindowId::from(id))
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// RED (S-6b) — **closing a pane right after `Ctrl+S` asks nothing while the save is landing,
/// and closes once it has.**
///
/// The pane's close is asked with the save of the very body on the worker: the gate waits
/// instead of asking — no question, the pane still there. The worker writes the file; on the
/// turn its answer wakes, the buffer is clean and the close is re-run from the top, finds nothing
/// to ask, and the pane goes. The file holds what was typed.
///
/// MUTATION: in `raise_dirty_gate_over`, drop the wait (`close_wait_over` never consulted) — the
/// first assertion goes red: the close asks "discard?" while the save is landing.
#[test]
fn a_close_while_its_save_is_landing_asks_nothing_and_closes_when_it_lands() {
    let mut saving = Saving::open("lands", &["笔记 notes.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert_eq!(
        saving.asked(),
        None,
        "nothing is asked while the save is landing"
    );
    assert!(saving.waits(), "the close waits for the save's answer");
    assert!(saving.pane_stands(0), "and the pane stays meanwhile");

    saving.serve(None);
    saving.turn();
    assert_eq!(saving.asked(), None, "nothing is asked once it has landed");
    assert!(!saving.waits(), "the wait is over");
    assert!(
        !saving.pane_stands(0),
        "the save landed: the pane is closed"
    );
    assert_eq!(
        saving.file(0),
        format!("{READ}{TYPED}"),
        "and what was typed is in the file"
    );
}

/// RED (S-6b) — **a save that meets another writer's bytes leaves the close to the conflict's own
/// road: the pane stays and says the conflict, and nothing is asked.**
///
/// The close waits; the worker finds the file changed under the save (`Restore` puts the other
/// writer's bytes back and answers the conflict). Asking "discard?" over a file the person has not
/// looked at again would ask them to throw work away blind, so the close is withdrawn: the pane
/// says the conflict, the other writer's bytes are in the file, and the buffer still holds the
/// edit.
///
/// MUTATION: in `Runtime::settle_close_wait`, drop the `Conflict` arm (the close re-run like a
/// refusal) — the first assertion goes red: the question is put over the conflict.
#[test]
fn a_save_that_meets_a_conflict_withdraws_the_close_and_the_pane_says_so() {
    let mut saving = Saving::open("conflict", &["对照 compare.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert!(saving.waits());

    let theirs = "别人写的 by another writer\n";
    saving.serve(Some(theirs));
    saving.turn();
    assert_eq!(saving.asked(), None, "the conflict asks nothing");
    assert!(!saving.waits(), "the close is withdrawn");
    assert!(
        saving.pane_stands(0),
        "the pane stays for the person to look"
    );
    assert_eq!(
        saving.pane_says(0).as_deref(),
        Some(crate::preview::preview_conflict_notice()),
        "and it says the conflict"
    );
    assert_eq!(
        saving.file(0),
        theirs,
        "the other writer's bytes are in the file"
    );
}

/// RED (S-6b) — **the worker gone before the save was answered: the question, the pane having said
/// once that the file could not be written.**
///
/// The close waits; the storage worker ends with the save unanswered (the test lets its queue go:
/// the ledger ends the request `WorkerGone`). The pane says it the one time, in the words every
/// unwritten save says it ("Not saved — the file could not be written"); the close is re-run, the
/// buffer is still dirty, and the question is put as it always was — its lines the file's name and
/// nothing else, the reason not said a second time on the card.
///
/// MUTATION: in `Runtime::settle_close_wait`, withdraw on `NotSaved` as on a conflict — the first
/// assertion goes red: nothing is asked, and the close is dropped over unsaved work.
#[test]
fn the_worker_gone_puts_the_question_the_pane_having_said_it_once() {
    let mut saving = Saving::open("gone", &["日志 log.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert!(saving.waits());

    saving.end_the_worker();
    saving.turn();
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::ClosePane(seat)),
        "the save did not land: the close asks"
    );
    assert_eq!(
        saving.pane_says(0),
        Some(crate::i18n::not_saved(
            crate::i18n::Text::PreviewSaveNotStarted.text()
        )),
        "the pane said why, once"
    );
    {
        let runtime = saving.application.runtime();
        let names = runtime.gate_dirty_names(&restore::GateRequest::ClosePane(seat));
        assert_eq!(
            runtime.window.dirty_gate.lines(&names),
            restore::GateRequest::ClosePane(seat).lines(&names),
            "and the card is the question as it always was"
        );
    }
    assert_eq!(saving.file(0), READ, "nothing was written");
}

/// RED (S-6b) — **past the bound the close asks, saying once that a save is still on its way; the
/// late landing reaches the sink.**
///
/// The worker holds the save past `restore::CLOSE_WAITS_FOR_A_SAVE` (the turn is taken at the
/// bound: the clock is the turn's, never waited for). The question is put as it always was, with
/// one more line — a save is still on its way — said once. Answered *Discard*, the pane goes with
/// its pool; the save the person made still lands, and its answer, addressed to a buffer no pool
/// holds, is recorded by the sink (S-6a's pin, held).
///
/// MUTATION: in `Runtime::settle_close_wait`, put the question with `open` for
/// `open_after_the_wait` — the line assertion goes red (the sentence is missing).
#[test]
fn past_the_bound_the_close_asks_saying_a_save_is_still_on_its_way() {
    let mut saving = Saving::open("bound", &["慢盘 slow.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    saving.turn();
    assert!(saving.waits(), "within the bound the close waits");

    saving.turn_at(Instant::now() + restore::CLOSE_WAITS_FOR_A_SAVE);
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::ClosePane(seat)),
        "at the bound the close asks"
    );
    {
        let mut runtime = saving.application.runtime();
        let names = runtime.gate_dirty_names(&restore::GateRequest::ClosePane(seat));
        let lines = runtime.window.dirty_gate.lines(&names);
        let still = restore::gate_save_still_on_its_way_text();
        assert_eq!(
            lines.iter().filter(|line| line.as_str() == still).count(),
            1,
            "saying, once, that a save is still on its way: {lines:?}"
        );
        runtime
            .answer_dirty_gate(restore::GateAnswer::Discard)
            .expect("the answer is spent");
    }
    assert!(!saving.pane_stands(0), "Discard: the pane goes");

    saving.serve(None);
    saving.turn();
    let sunk = saving
        .application
        .folio
        .app
        .as_ref()
        .expect("the application")
        .preview_saves
        .sunk();
    assert_eq!(sunk, 1, "the late landing reached the sink");
    assert_eq!(
        saving.file(0),
        format!("{READ}{TYPED}"),
        "and the save the person made is in the file"
    );
}

/// RED (S-6b) — **an edit while the close waits withdraws it, once; the next close asks.**
///
/// The close waits for the save of the body pressed; the person types again. On the next turn the
/// close is withdrawn — nothing asked, the pane still there. The save then lands for the older
/// body: the buffer is dirty, with nothing on its way, and the next close asks.
///
/// MUTATION: in `PreviewBuffer::at_the_close`, drop the `Edited` arm — the first assertion goes
/// red: the edit is read as a save that did not land and the close asks there and then.
#[test]
fn an_edit_while_the_close_waits_withdraws_it_and_the_next_close_asks() {
    let mut saving = Saving::open("edited", &["草稿 draft.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert!(saving.waits());

    saving.type_again(0);
    saving.turn();
    assert_eq!(
        saving.asked(),
        None,
        "the edit withdraws the close: nothing is asked"
    );
    assert!(!saving.waits(), "and nothing waits");
    assert!(saving.pane_stands(0), "the pane stays");

    saving.serve(None);
    saving.turn();
    assert!(
        saving.pane_stands(0),
        "the landing of the older body closes nothing"
    );
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked again");
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::ClosePane(seat)),
        "the next close asks: the newer body is on no save"
    );
}

/// RED (S-6b) — **a window's close over two tabs, each with its save on the way, waits for both:
/// one wait, one bound, and the window goes once both have landed.**
///
/// The OS close finds both buffers' saves on the worker and waits. The first landing leaves the
/// other on its way: the window stays, nothing is asked, and it is the same wait — its bound has
/// not started again. The second landing re-runs the OS close from the top, which finds nothing to
/// ask: the window goes, and the other window stays.
///
/// MUTATION: in `Runtime::settle_close_wait`, decide once any buffer is decided (the wait goes on
/// only while every buffer is on its way) — the first landing re-runs the close, which waits again
/// under a new bound: the bound assertion goes red.
#[test]
fn a_window_close_over_two_saves_waits_for_both_and_goes() {
    let mut saving = Saving::open("two", &["甲 first.md", "乙 second.md"]);
    saving.press_save(0);
    saving.press_save(1);
    saving.application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        saving.asked(),
        None,
        "nothing is asked while both saves are landing"
    );
    let bound = saving.application.runtime().window.dirty_gate.waits_until();
    assert!(bound.is_some(), "the shut waits");

    saving.serve(None);
    saving.turn();
    assert_eq!(
        saving.asked(),
        None,
        "one landed, one on its way: still nothing asked"
    );
    assert!(!saving.leaving(1), "the window stays");
    assert_eq!(
        saving.application.runtime().window.dirty_gate.waits_until(),
        bound,
        "the same wait, under the same bound"
    );

    saving.serve(None);
    saving.turn();
    assert!(saving.leaving(1), "both landed: the window goes");
    assert!(!saving.leaving(2), "and the other window stays");
    for at in 0..2 {
        assert_eq!(
            saving.file(at),
            format!("{READ}{TYPED}"),
            "tab {at}: what was typed is in the file"
        );
    }
}

/// RED (S-6b) — **`Save all` on a window's question hands the saves to the worker and waits: the
/// window thread writes nothing, and the window goes once they have landed.**
///
/// No save is out when the window is closed, so the question is put; *Save all* sends the buffer's
/// save and holds the shut — the file still holds what was read, nothing is closed. The worker
/// writes it; on the turn its answer wakes, every save has landed and the window goes.
///
/// MUTATION: in `Runtime::answer_exit`, answer *Save all* by writing each dirty body on the
/// window thread (the synchronous writer S-6c removed) — the "nothing written" assertion goes red:
/// the window thread wrote the file.
#[test]
fn save_all_on_a_windows_question_waits_for_the_saves_and_goes() {
    let mut saving = Saving::open("save-all", &["全部 all.md"]);
    saving.application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::Shut),
        "nothing is out: it asks"
    );
    saving
        .application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Save)
        .expect("the answer is spent");
    assert_eq!(
        saving.file(0),
        READ,
        "nothing is written on the window thread"
    );
    assert!(saving.waits(), "the shut waits for the save");
    assert!(!saving.leaving(1));

    saving.serve(None);
    saving.turn();
    assert!(saving.leaving(1), "the save landed: the window goes");
    assert_eq!(
        saving.file(0),
        format!("{READ}{TYPED}"),
        "with what was typed in the file"
    );
}

// ── round 2: a clean buffer whose save has not landed (the coordinator's ruling on R1) ──

impl Saving {
    /// Undo tab `at`'s edit, back to the body the file held when it was read: the buffer is clean.
    fn undo(&mut self, at: usize) {
        let runtime = self.application.runtime();
        let pool = &mut runtime.window.tabs[at].preview_pool;
        let source = pool
            .buffers()
            .next()
            .expect("the tab's buffer")
            .source()
            .clone();
        let buffer = pool.get_mut(&source).expect("the tab's buffer");
        assert!(buffer.undo_edit().is_some(), "the edit is undone");
        assert!(!buffer.dirty(), "back to the file's own body: clean");
    }

    /// Press save on tab `at`, then undo the edit: a clean buffer whose save is on the worker.
    fn press_save_then_undo(&mut self, at: usize) {
        self.press_save(at);
        self.undo(at);
    }

    /// The title the question up in the first window is drawn with.
    fn asked_title(&mut self) -> &'static str {
        let runtime = self.application.runtime();
        let request = runtime
            .window
            .dirty_gate
            .request()
            .cloned()
            .expect("a question is up");
        crate::gate_title_over(&runtime.window.tabs, runtime.window.active_tab, &request)
    }
}

/// RED (S-6b round 2, R1) — **a clean buffer whose save is still on the worker holds the close
/// until the save lands; the landing leaves the file holding the body pressed, and the close then
/// asks about the body undone since.**
///
/// The person saves and undoes back to the file's own body: the buffer is clean, and its save is
/// on its way. Closing the pane would leave nobody to say how that save ended, so the close waits
/// — no question, the pane still there. The save lands: the file holds the body pressed and the
/// pane the body undone to, which is now in no file (S-6a's B1: the saved position is the one the
/// body was sent from). The close is re-run from the top and asks, in the edits' own words —
/// asking nothing would lose the undone body unasked.
///
/// MUTATION: in `PreviewBuffer::a_close_loses_something`, count only a dirty buffer — the
/// "waits" assertion goes red: the pane closes at once over the save on its way.
#[test]
fn a_clean_buffer_whose_save_is_out_holds_the_close_until_it_lands() {
    let mut saving = Saving::open("clean-lands", &["撤回 undone.md"]);
    saving.press_save_then_undo(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert_eq!(saving.asked(), None, "nothing is asked");
    assert!(
        saving.waits(),
        "the close waits for the clean buffer's save"
    );
    assert!(saving.pane_stands(0), "and the pane stays meanwhile");

    saving.serve(None);
    saving.turn();
    assert_eq!(
        saving.file(0),
        format!("{READ}{TYPED}"),
        "the save landed: the body pressed is in the file"
    );
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::ClosePane(seat)),
        "and the body undone since is in none: the re-run close asks"
    );
    assert_eq!(
        saving.asked_title(),
        restore::gate_title_text(),
        "about unsaved changes, which it now is"
    );
    assert!(saving.pane_stands(0), "the pane stays for the answer");
}

/// RED (S-6b round 2, R1) — **a clean buffer's save that meets another writer's bytes withdraws the
/// close, and the pane says the conflict.**
///
/// The close waits — and still waits on a turn before the answer — then the worker finds the file
/// changed under the save. The close is withdrawn: nothing is asked, the pane stays and says the
/// conflict, and the other writer's bytes are in the file.
///
/// MUTATION: in `PreviewBuffer::at_the_close`, honour an unanswered conflict only for a buffer
/// dirty at the close (`asked.dirty && …`) — the clean buffer's conflict reads as a save that did
/// not land, the re-run close asks, and the "asks nothing" assertion goes red.
#[test]
fn a_clean_buffers_save_that_meets_a_conflict_withdraws_the_close_and_says_so() {
    let mut saving = Saving::open("clean-conflict", &["撤回对照 undone-compare.md"]);
    saving.press_save_then_undo(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    saving.turn();
    assert!(saving.waits(), "before the answer the close still waits");
    assert!(saving.pane_stands(0));

    let theirs = "别人写的 by another writer\n";
    saving.serve(Some(theirs));
    saving.turn();
    assert_eq!(saving.asked(), None, "the conflict asks nothing");
    assert!(!saving.waits(), "the close is withdrawn");
    assert!(saving.pane_stands(0), "the pane stays");
    assert_eq!(
        saving.pane_says(0).as_deref(),
        Some(crate::preview::preview_conflict_notice()),
        "and says the conflict"
    );
    assert_eq!(
        saving.file(0),
        theirs,
        "the other writer's bytes are in the file"
    );
}

/// RED (S-6b round 2, R1) — **the worker gone under a clean buffer's save: the question, in words
/// that are true of it.**
///
/// The close waits; the worker ends with the save unanswered. The pane says it could not be
/// written; the re-run close asks — and its title is not "discard unsaved changes", which a clean
/// buffer has none of, but the fact: a save has not reached the disk. The file is named.
///
/// MUTATION: in `gate_title_over`, answer the request's own title always — the title assertion
/// goes red.
#[test]
fn the_worker_gone_under_a_clean_buffers_save_asks_in_words_that_are_true() {
    let mut saving = Saving::open("clean-gone", &["撤回日志 undone-log.md"]);
    saving.press_save_then_undo(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert!(saving.waits());

    saving.end_the_worker();
    saving.turn();
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::ClosePane(seat)),
        "the save did not land: the close asks"
    );
    assert_eq!(
        saving.asked_title(),
        restore::gate_save_not_landed_title(),
        "in words true of a clean buffer"
    );
    let names = saving
        .application
        .runtime()
        .gate_dirty_names(&restore::GateRequest::ClosePane(seat));
    assert_eq!(names.len(), 1, "naming its file: {names:?}");
    assert!(names[0].contains("undone-log.md"), "{names:?}");
    assert_eq!(
        saving.pane_says(0),
        Some(crate::i18n::not_saved(
            crate::i18n::Text::PreviewSaveNotStarted.text()
        )),
        "the pane said why, once"
    );
}

/// RED (S-6b round 2, R1; driven through the reaper in round 3) — **a tab whose shells have all
/// exited waits for its saves before the loop takes it away, and at the bound closes if only clean
/// buffers' saves are left; a late conflict is said once in `diagnostics.log`.**
///
/// Two tabs whose shells have exited (`PtySession::fake_exited`, long past the birth grace): the
/// first holds a clean buffer whose save is out, the second a dirty one whose save is out. The
/// loop's own cleanup (`Runtime::reap_exited_tabs`) takes the turn. Within the bound it closes
/// neither, and the loop will come back at the bound. At the bound the first closes and the second
/// stands — whether unsaved edits go is the reader's turn — with nothing left to come back for.
/// The first tab's save then meets another writer's bytes: its answer reaches the sink, which says
/// it once, naming the file.
///
/// MUTATION: in `ExitedTabWaits::ran_out`, close at once (`Some(_) =>` for
/// `Some(bound) if now >= bound =>`) — the first assertion goes red: the ended tab is torn down
/// with its save on the worker.
#[test]
fn an_ended_tab_waits_for_its_saves_and_closes_at_the_bound_when_only_clean_ones_are_left() {
    let mut saving = Saving::open("ended", &["终了 ended.md", "终了脏 ended-dirty.md"]);
    saving.press_save_then_undo(0);
    saving.press_save(1);
    {
        let runtime = saving.application.runtime();
        for tab in runtime.window.tabs.iter_mut() {
            for (_, leaf) in tab.leaves_mut() {
                leaf.life_for_test()
                    .land(Some(bt_pty::PtySession::fake_exited(
                        std::time::Duration::from_secs(60),
                        0,
                        b"",
                        false,
                    )));
            }
        }
    }
    let ids = |saving: &mut Saving| -> Vec<crate::TabId> {
        saving
            .application
            .runtime()
            .window
            .tabs
            .iter()
            .map(|tab| tab.id)
            .collect()
    };
    let start = Instant::now();
    saving
        .application
        .runtime()
        .reap_exited_tabs(start)
        .expect("the cleanup takes its turn");
    assert_eq!(
        ids(&mut saving),
        vec![crate::TabId(1), crate::TabId(2)],
        "within the bound neither ended tab is torn down"
    );
    let bound = saving
        .application
        .runtime()
        .window
        .exited_tab_waits
        .next_after(start)
        .expect("the loop comes back at the bound");
    assert!(bound >= start + restore::CLOSE_WAITS_FOR_A_SAVE);

    saving
        .application
        .runtime()
        .reap_exited_tabs(bound)
        .expect("the cleanup takes its turn at the bound");
    assert_eq!(
        ids(&mut saving),
        vec![crate::TabId(2)],
        "at the bound only the clean buffer's tab closes; the dirty one stands"
    );
    assert_eq!(
        saving
            .application
            .runtime()
            .window
            .exited_tab_waits
            .next_after(bound),
        None,
        "nothing is left to come back for"
    );

    saving.serve(Some("别人写的 by another writer\n"));
    saving.turn();
    let app = saving
        .application
        .folio
        .app
        .as_ref()
        .expect("the application");
    let said = app.preview_saves.sink_said();
    assert_eq!(said.len(), 1, "the late conflict is said once: {said:?}");
    assert!(said[0].contains("ended.md"), "naming its file: {said:?}");
}

/// RED (S-6b round 3, the review's blocker) — **`Save all` over a body undone since its save asks
/// before the window goes.**
///
/// One window, two tabs: the first's buffer was saved and then undone back to the file's own
/// body (clean, its save out), the second's is dirty with nothing sent. The window's close asks;
/// *Save all* sends the dirty one and waits for both. Both land: the file of the first now holds
/// the body pressed, and the body undone to is in no file. The shut is re-run from the top and asks
/// about it — the window stays, and nothing is lost unasked.
///
/// MUTATION: in `Runtime::settle_close_wait`'s `saving` branch, close whenever every save landed
/// (drop the `still_losing` re-run) — the "the window stays" assertion goes red: the window goes
/// and the undone body with it.
#[test]
fn save_all_over_a_body_undone_since_its_save_asks_before_the_window_goes() {
    let mut saving = Saving::open(
        "save-all-undone",
        &["撤回全部 undone-all.md", "脏 dirty.md"],
    );
    saving.press_save_then_undo(0);
    saving.application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::Shut),
        "the dirty buffer has nothing on its way: it asks"
    );
    saving
        .application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Save)
        .expect("the answer is spent");
    assert!(saving.waits(), "the shut waits for both saves");

    saving.serve(None);
    saving.serve(None);
    saving.turn();
    assert_eq!(
        saving.file(0),
        format!("{READ}{TYPED}"),
        "the first save landed"
    );
    assert_eq!(
        saving.file(1),
        format!("{READ}{TYPED}"),
        "and so did the second"
    );
    assert!(
        !saving.leaving(1),
        "the window stays: the body undone since the first save is in no file"
    );
    assert_eq!(
        saving.asked(),
        Some(restore::GateRequest::Shut),
        "the shut, re-run, asks about it"
    );
    assert_eq!(saving.asked_title(), restore::gate_title_text());
}

/// RED (S-6b round 4) — **a close's wait is not decided while a quit is under way; once the quit is
/// cancelled, the next turn decides it.**
///
/// The pane's close waits for its save. A quit begins: the quit's card is the one question, so the
/// save landing under it closes nothing — the wait stands and the pane stays. The quit is
/// cancelled; on the next turn the wait is decided, and the pane closes.
///
/// MUTATION: drop the quit guard at the head of `FolioApp::settle_close_waits` — the "the wait
/// stands" assertion goes red: the wait closes the pane mid-quit.
#[test]
fn a_close_wait_is_not_decided_while_a_quit_is_under_way() {
    let mut saving = Saving::open("under-a-quit", &["退出 quitting.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    assert!(saving.waits());
    saving
        .application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .quit = Some(crate::quit::Quit::begin(vec![
        "退出 quitting.md".to_owned(),
    ]));

    saving.serve(None);
    saving.turn();
    assert!(saving.waits(), "the wait stands under the quit");
    assert!(saving.pane_stands(0), "and no pane is closed mid-quit");

    saving
        .application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .quit = None;
    saving.turn();
    assert!(!saving.waits(), "the quit cancelled, the wait is decided");
    assert!(
        !saving.pane_stands(0),
        "the save had landed: the pane closes"
    );
}

/// RED (S-6b round 4) — **a close's bound joins the loop's wake-up only where the wait is decided:
/// never in a leaving window, never under a quit.**
///
/// A pane's close waits for its save, so its bound is the loop's next wake-up. Under a quit, or once
/// the window is leaving, the wait is not decided (`FolioApp::settle_close_waits`), so its bound
/// would be a wake-up in the past on every turn: it is left out.
///
/// MUTATION: in `FolioApp::close_waits_wake`, drop the quit check — the "under a quit" assertion
/// goes red; drop the `leaving.is_none()` filter — the "leaving" assertion goes red.
#[test]
fn a_close_bound_joins_the_wake_up_only_where_the_wait_is_decided() {
    let mut saving = Saving::open("wake", &["醒 wake.md"]);
    saving.press_save(0);
    let seat = saving.seats[0];
    saving
        .application
        .runtime()
        .close_pane(seat)
        .expect("the close is asked");
    let now = Instant::now();
    let bound = saving.application.folio.close_waits_wake(now);
    assert!(
        bound.is_some_and(|bound| bound > now),
        "the bound is the next wake-up"
    );

    let app = saving
        .application
        .folio
        .app
        .as_mut()
        .expect("the application");
    app.quit = Some(crate::quit::Quit::begin(vec!["醒 wake.md".to_owned()]));
    assert_eq!(
        saving.application.folio.close_waits_wake(now),
        None,
        "under a quit no close's bound wakes the loop"
    );
    saving
        .application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .quit = None;

    saving
        .application
        .folio
        .windows
        .get_mut(WindowId::from(1))
        .expect("the window")
        .leaving = Some(now);
    assert_eq!(
        saving.application.folio.close_waits_wake(now),
        None,
        "a leaving window's bound does not wake the loop"
    );
}

// ── the quit's `Save` and a stop that cannot ask, on the storage lane (S-6c) ─────────────────

/// **Two windows, each holding one tab with one preview of a real file typed into** — the first
/// window's tab `1`, the second's tab `2` — their saves handed to a storage lane whose queue the
/// test serves (`persist::StorageLane::scripted`: the real lane, the test the worker).
struct Quitting {
    application: HeadlessApplication,
    jobs: crate::persist::ScriptedJobs,
    /// The file behind each window's buffer: window 1's, then window 2's.
    paths: Vec<std::path::PathBuf>,
    /// The preview seat of each window's tab.
    seats: Vec<bt_layout::SeatId>,
    names: Vec<String>,
    dir: std::path::PathBuf,
    /// The instant every turn of the test is taken at, unless one names its own: the save
    /// step's bound is read against the turn's clock, so no test depends on how much real
    /// time passes between its turns.
    at: Instant,
}

impl Quitting {
    fn open(tag: &str, names: [&str; 2]) -> Self {
        let dir = crate::test_support::disk_scratch(&format!("quit-saves-{tag}"));
        let mut tabs = Vec::new();
        let mut seats = Vec::new();
        let mut paths = Vec::new();
        for (at, name) in names.iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, READ).expect("the file is written");
            let mut buffer = crate::test_support::buffer_read_from(&path);
            assert!(buffer.edit_content(|body| {
                body.push_str(TYPED);
                true
            }));
            let (tab, seat) = tab_with_a_preview(at as u64 + 1, vec![buffer]);
            tabs.push(tab);
            seats.push(seat);
            paths.push(path);
        }
        let second = tabs.pop().expect("the second tab");
        let mut folio = HeadlessFolio::with_tabs(tag, tabs, 0);
        let (lane, jobs) = crate::persist::StorageLane::scripted();
        folio.app.storage_on(crate::persist::SessionStore::at_on(
            dir.join("session.json"),
            dir.join("session.lock"),
            lane,
        ));
        let other = headless_window(
            &folio.app,
            HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
            vec![second],
            0,
        );
        let mut application = HeadlessApplication::of(folio);
        application.folio.windows.insert(WindowId::from(2), other);
        let names = names
            .iter()
            .map(|name| crate::files_row_display_name(&dir.join(name)))
            .collect();
        Self {
            application,
            jobs,
            paths,
            seats,
            names,
            dir,
            at: Instant::now(),
        }
    }

    /// Window `1` or `2`.
    fn runtime(&mut self, window: u64) -> crate::Runtime<'_, crate::headless::Headless> {
        self.application
            .folio
            .runtime(WindowId::from(window))
            .expect("the window is open")
    }

    fn app(&mut self) -> &mut crate::App<crate::headless::Headless> {
        self.application
            .folio
            .app
            .as_mut()
            .expect("the application")
    }

    /// **The quit, asked and answered `Save`**, and the loop's next look at it.
    fn quit_with_save(&mut self) {
        let names = self.names.clone();
        let app = self.app();
        let mut quit = crate::quit::Quit::begin(names);
        quit.answer(crate::quit::QuitAnswer::Save);
        app.quit = Some(quit);
        self.settle();
    }

    /// The loop's look at the quit (`FolioApp::settle_quit`), on the test's turn.
    fn settle(&mut self) {
        self.settle_at(self.at);
    }

    /// The loop's look at the quit on a turn taken at `now`: the clock is the turn's.
    fn settle_at(&mut self, now: Instant) {
        self.application
            .folio
            .settle_quit(&self.application.event_loop, now)
            .expect("the quit is spent");
    }

    /// **One turn after the worker's wake**: the answers heard by the buffers
    /// (`AppEvent::DocumentsAnswered`), then the turn's look at the quit.
    fn turn(&mut self) {
        self.application
            .folio
            .take_document_answers()
            .expect("the answers are heard");
        self.settle();
    }

    /// What the quit owes now, if one is under way.
    fn step(&mut self) -> Option<crate::quit::QuitStep> {
        self.app().quit.as_ref().map(crate::quit::Quit::step)
    }

    /// Whether the quit has photographed every window and written the session.
    fn went_on(&mut self) -> bool {
        self.app()
            .quit
            .as_ref()
            .is_some_and(crate::quit::Quit::document_is_written)
    }

    /// The cards on window `window`, by what they say.
    fn cards(&mut self, window: u64) -> Vec<String> {
        self.runtime(window)
            .window
            .toasts
            .toasts()
            .iter()
            .map(|toast| toast.body().to_owned())
            .collect()
    }

    /// Whether window `window`'s buffer is dirty.
    fn dirty(&mut self, window: u64) -> bool {
        self.runtime(window).window.tabs[0]
            .preview_pool
            .buffers()
            .next()
            .expect("the tab's buffer")
            .dirty()
    }

    /// Type into window `window`'s buffer once more.
    fn type_again(&mut self, window: u64) {
        let runtime = self.runtime(window);
        let pool = &mut runtime.window.tabs[0].preview_pool;
        let source = pool
            .buffers()
            .next()
            .expect("the tab's buffer")
            .source()
            .clone();
        let buffer = pool.get_mut(&source).expect("the tab's buffer");
        assert!(buffer.edit_content(|body| {
            body.push_str("once more\n");
            true
        }));
    }

    /// What window `window`'s pane says, if anything.
    fn pane_says(&mut self, window: u64) -> Option<String> {
        let at = window as usize - 1;
        let surface = crate::test_support::seat_of(crate::TabId(window), self.seats[at]);
        self.runtime(window)
            .preview_pane(surface)
            .and_then(|pane| pane.notice().map(|(said, _)| said.clone()))
    }

    /// What the file behind window `window`'s buffer holds.
    fn file(&self, window: u64) -> String {
        std::fs::read_to_string(&self.paths[window as usize - 1]).expect("the file reads back")
    }

    /// **The worker serves the next save**, `crossing` written into the file under it.
    fn serve(&self, crossing: Option<&str>) {
        let job = crate::test_support::next_document(&self.jobs);
        let _ = crate::test_support::serve_on_a_worker(
            job,
            crossing.map(|bytes| bytes.as_bytes().to_vec()),
        );
    }

    /// **The worker ends** with every save it holds unanswered.
    fn end_the_worker(&mut self) {
        let (_, unserved) = crate::persist::StorageLane::scripted();
        drop(std::mem::replace(&mut self.jobs, unserved));
    }

    /// The copies in the test's `recovered` folder, by what they hold.
    fn copies(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.dir.join(crate::preview::RECOVERED_FOLDER)) else {
            return Vec::new();
        };
        let mut held: Vec<String> = entries
            .map(|entry| {
                std::fs::read_to_string(entry.expect("an entry").path()).expect("the copy reads")
            })
            .collect();
        held.sort();
        held
    }
}

impl Drop for Quitting {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// RED (S-6c) — **the quit's `Save` over two windows writes nothing on the window thread: both
/// saves go to the storage worker, the quit waits for them, its bound in the loop's wake-up, and
/// once both have landed it goes on to the session write.**
///
/// MUTATION: in `Runtime::hand_over_every_save`, write each dirty body on the window thread in
/// place of `save_every_dirty_preview` (the synchronous writer put back) — the "nothing is
/// written" assertion goes red; in `quit::Quit::deadline`, drop the save step's arm — the bound
/// assertion goes red.
#[test]
fn a_quits_save_hands_both_windows_saves_to_the_worker_and_goes_on_when_they_land() {
    let mut quitting = Quitting::open("lands", ["one.md", "two.md"]);
    quitting.quit_with_save();
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned()),
        "nothing is written on the window thread"
    );
    assert_eq!(
        quitting.step(),
        Some(crate::quit::QuitStep::Save),
        "the quit waits for its saves"
    );
    let bound = quitting
        .app()
        .quit
        .as_ref()
        .and_then(crate::quit::Quit::deadline);
    assert_eq!(
        bound,
        Some(quitting.at + crate::quit::QUIT_WAITS_FOR_ITS_SAVES),
        "its bound, from the turn's clock, is the loop's next wake-up"
    );

    quitting.serve(None);
    quitting.turn();
    assert_eq!(
        quitting.step(),
        Some(crate::quit::QuitStep::Save),
        "one has landed: it still waits"
    );
    quitting.serve(None);
    quitting.turn();
    assert!(
        quitting.went_on(),
        "both landed: the quit went on to the session write"
    );
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (format!("{READ}{TYPED}"), format!("{READ}{TYPED}")),
        "with what was typed in both files"
    );
}

/// RED (S-6c) — **a conflict withdraws the quit: the pane says it, nothing is written over the
/// other writer's bytes, the other window's save lands, and the card names the one that did not.**
///
/// MUTATION: in `FolioApp::settle_the_quits_saves`, go on whenever every save has answered (the
/// `left.is_empty()` check answering `true`) — the "withdrawn" assertion goes red.
#[test]
fn a_conflict_withdraws_the_quit_and_its_pane_says_it() {
    let mut quitting = Quitting::open("conflict", ["one.md", "two.md"]);
    quitting.quit_with_save();
    let theirs = "another writer\n";
    quitting.serve(Some(theirs));
    quitting.serve(None);
    quitting.turn();
    assert_eq!(quitting.step(), None, "the quit is withdrawn");
    assert_eq!(
        quitting.pane_says(1).as_deref(),
        Some(crate::preview::preview_conflict_notice()),
        "the pane says the conflict"
    );
    assert_eq!(quitting.file(1), theirs, "their bytes are in the file");
    assert!(quitting.dirty(1), "and the edit is still in the window");
    assert_eq!(
        quitting.file(2),
        format!("{READ}{TYPED}"),
        "the other window's save landed"
    );
    assert_eq!(
        quitting.cards(1),
        [crate::i18n::quit_not_saved(&quitting.names[0])],
        "the window's card names the one that did not"
    );
    assert_eq!(quitting.cards(2), Vec::<String>::new(), "and only that one");
}

/// RED (S-6c) — **the worker gone with both saves unanswered: the quit is withdrawn, and each
/// window's card names its own buffer.**
///
/// MUTATION: in `FolioApp::settle_the_quits_saves`, say the cards on the first window named only
/// (`break` after the first `say_the_quits_saves`) — the second window's assertion goes red.
#[test]
fn the_worker_gone_withdraws_the_quit_and_each_card_names_its_buffer() {
    let mut quitting = Quitting::open("gone", ["one.md", "two.md"]);
    quitting.quit_with_save();
    quitting.end_the_worker();
    quitting.turn();
    assert_eq!(quitting.step(), None, "the quit is withdrawn");
    assert_eq!(
        quitting.cards(1),
        [crate::i18n::quit_not_saved(&quitting.names[0])]
    );
    assert_eq!(
        quitting.cards(2),
        [crate::i18n::quit_not_saved(&quitting.names[1])]
    );
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned())
    );
}

/// RED (S-6c) — **at the bound with the saves still out, the quit is withdrawn saying, once, that
/// they are still on their way; their late landing is heard by their buffers, and says nothing
/// more.**
///
/// The turn is taken at the bound: the clock is the turn's, never waited for.
///
/// MUTATION: in `restore::SavesFound::of`, never find the bound (`OnTheirWay` whatever `now`) —
/// the "withdrawn" assertion goes red: the quit waits for ever.
#[test]
fn at_the_bound_the_quit_says_its_saves_are_still_on_their_way() {
    let mut quitting = Quitting::open("bound", ["one.md", "two.md"]);
    quitting.quit_with_save();
    quitting.settle_at(quitting.at + crate::quit::QUIT_WAITS_FOR_ITS_SAVES);
    assert_eq!(
        quitting.step(),
        None,
        "the bound decides: the quit is withdrawn"
    );
    for window in [1, 2] {
        let name = quitting.names[window as usize - 1].clone();
        assert_eq!(
            quitting.cards(window),
            [crate::i18n::quit_save_on_its_way(&name)],
            "window {window}: in true words"
        );
    }

    quitting.serve(None);
    quitting.serve(None);
    quitting.turn();
    assert!(
        !quitting.dirty(1) && !quitting.dirty(2),
        "the late landings are heard by their buffers"
    );
    assert_eq!(quitting.cards(1).len(), 1, "and nothing more is said");
}

/// RED (S-6c) — **an edit while the quit waits supersedes its save: the quit is withdrawn at once,
/// saying so once; the next quit asks again.**
///
/// MUTATION: in `restore::SavesFound::of`, drop the `Edited` arm — the "withdrawn" assertion goes
/// red: the quit goes on waiting for the other window's save.
#[test]
fn an_edit_while_the_quit_waits_withdraws_it_and_the_next_quit_asks() {
    let mut quitting = Quitting::open("edited", ["one.md", "two.md"]);
    quitting.quit_with_save();
    quitting.type_again(1);
    quitting.settle();
    assert_eq!(quitting.step(), None, "the quit is withdrawn");
    assert_eq!(
        quitting.cards(1),
        [crate::i18n::quit_not_saved(&quitting.names[0])],
        "said once"
    );

    quitting.serve(None);
    quitting.serve(None);
    quitting.turn();
    assert!(
        quitting.dirty(1),
        "the body sent landed; the new one is not saved"
    );
    assert!(!quitting.dirty(2));
    assert_eq!(quitting.cards(1).len(), 1, "and nothing more is said");

    quitting.app().ask_to_quit();
    quitting.settle();
    let app = quitting.app();
    let asking = app.quit.as_ref().expect("a quit is asked");
    assert!(asking.is_asking(), "the next quit asks");
    assert_eq!(
        asking.names().len(),
        1,
        "about the edited buffer: {:?}",
        asking.names()
    );
}

/// RED (S-6c) — **a quit's saves pending while a close's question is up: the question stays, a
/// second close meets a busy gate, and the quit goes on once its saves land.**
///
/// MUTATION: in `restore::DirtyGate::is_busy`, answer only for a close that waits
/// (`self.waiting.is_some()`) — the busy assertion goes red.
#[test]
fn a_quit_pending_beside_a_closes_question_leaves_the_question_alone() {
    let mut quitting = Quitting::open("busy", ["one.md", "two.md"]);
    quitting
        .runtime(1)
        .window
        .dirty_gate
        .open(restore::GateRequest::CloseTab(0));
    quitting.quit_with_save();
    let raised = {
        let runtime = quitting.runtime(1);
        let window = &mut *runtime.window;
        crate::raise_dirty_gate_over(
            &mut window.dirty_gate,
            &window.tabs,
            window.active_tab,
            restore::GateRequest::Shut,
        )
    };
    assert_eq!(
        raised,
        restore::GateRaise::Busy,
        "a second close meets a busy gate"
    );
    assert_eq!(
        quitting.runtime(1).window.dirty_gate.request(),
        Some(&restore::GateRequest::CloseTab(0)),
        "and the question up is the one that was"
    );

    quitting.serve(None);
    quitting.serve(None);
    quitting.turn();
    assert!(quitting.went_on(), "the saves landed: the quit went on");
}

/// RED (S-6c) — **a stop that cannot ask hands its saves to the storage worker: the window thread
/// writes nothing over a file, and once the worker has served its queue only what did not land
/// is copied into `recovered`.**
///
/// Both windows are stopped (`FolioApp::stop_every_window`, into this test's own folder): the two
/// saves are on the lane and neither file has changed. The worker serves them before its end —
/// the first lands, the second meets another writer's bytes — and the stop's second half
/// (`App::finish`, after the session's close) keeps the second edit as a copy, never over their
/// file.
///
/// MUTATION: in `Runtime::keep_unsaved_edits`, hand nothing over (drop the
/// `save_every_dirty_preview` call, holding the pools only) — the test's own worker finds no save
/// on the lane to serve: `test_support::next_document` panics, "a document's write is on the
/// lane".
#[test]
fn a_stop_hands_its_saves_to_the_worker_and_copies_only_what_did_not_land() {
    let mut quitting = Quitting::open("stop", ["one.md", "two.md"]);
    let recovery = quitting.dir.join(crate::preview::RECOVERED_FOLDER);
    quitting
        .application
        .folio
        .stop_every_window_keeping_in(&recovery)
        .expect("the windows stop");
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned()),
        "nothing is written on the window thread"
    );
    let theirs = "another writer\n";
    quitting.serve(None);
    quitting.serve(Some(theirs));
    quitting.app().finish();
    assert_eq!(
        quitting.file(1),
        format!("{READ}{TYPED}"),
        "the first landed"
    );
    assert_eq!(quitting.file(2), theirs, "their bytes stay in the second");
    assert_eq!(
        quitting.copies(),
        [format!("{READ}{TYPED}")],
        "and only the second edit is copied"
    );
}

/// RED (S-6c) — **a save the worker never answers before the stop leaves is kept as a copy too.**
///
/// The worker is let go at its bound with both saves on its queue (the test serves none). The
/// file may yet take them; the copies keep both edits whatever it does.
///
/// MUTATION: in `PreviewPool::kept_after_the_stop`, keep nothing of a buffer whose save is still
/// out (`if buffer.on_disk.is_out() { continue; }`) — no copy is made.
#[test]
fn a_stop_whose_saves_are_still_out_keeps_both_edits_in_copies() {
    let mut quitting = Quitting::open("stop-out", ["one.md", "two.md"]);
    let recovery = quitting.dir.join(crate::preview::RECOVERED_FOLDER);
    quitting
        .application
        .folio
        .stop_every_window_keeping_in(&recovery)
        .expect("the windows stop");
    quitting.app().finish();
    assert_eq!(
        quitting.copies(),
        [format!("{READ}{TYPED}"), format!("{READ}{TYPED}")],
        "both edits are kept"
    );
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned())
    );
}

/// RED (S-6c; review N5) — **on the shared lane, the stop's one bounded wait is what serves its
/// saves: `SessionStore::close` waits for the worker's end, which comes after the preview saves
/// queued before the session's last write.** (Both of its waits serve them: the session's last
/// write, row 16, is queued behind them, and the worker's end, row 16b, after it.)
///
/// The application's session store and its preview saves are on one storage lane, as the
/// product's are (`PreviewSaves::on(session_store.lane())`), its worker the suite's, held at its
/// gate. The stop hands both saves over: neither file has changed. The gate is let go and the
/// stop's second half runs (`App::finish`): the close waits for the worker to end, which serves
/// the two saves first, so both files carry their edits and nothing is copied.
///
/// MUTATION: in `SessionStore::close`, wait for nothing (`return` before its flush, row 16, and
/// the writer's close, row 16b) — the second half reads before the answers come back, and the
/// edits are copied ("and nothing is copied" goes red).
#[test]
fn the_stops_one_bounded_wait_serves_the_saves_queued_on_the_shared_lane() {
    let mut quitting = Quitting::open("stop-shared", ["one.md", "two.md"]);
    let gate = std::sync::Arc::new(crate::lane::Gate::default());
    gate.hold();
    let lane = crate::persist::StorageLane::with_a_worker_started_by(
        crate::lane::Executor::scripted(std::sync::Arc::clone(&gate)),
        || {},
    );
    let dir = quitting.dir.clone();
    {
        let mut store = crate::persist::SessionStore::at_on(
            dir.join("session.json"),
            dir.join("session.lock"),
            lane,
        );
        store.set_save_budget(crate::lane::PATIENCE);
        quitting.app().storage_on(store);
    }
    let recovery = dir.join(crate::preview::RECOVERED_FOLDER);
    quitting
        .application
        .folio
        .stop_every_window_keeping_in(&recovery)
        .expect("the windows stop");
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned()),
        "the worker is held: nothing is written yet"
    );

    gate.release();
    quitting.app().finish();
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (format!("{READ}{TYPED}"), format!("{READ}{TYPED}")),
        "the close's wait served both saves"
    );
    assert_eq!(
        quitting.copies(),
        Vec::<String>::new(),
        "and nothing is copied"
    );
}

// ── The system's end of the session keeps the edits (T-ENDSESSION-SAVES) ──────────────────────
//
// The `Quitting` harness's two windows, one dirty preview each, and the system's question asked
// through the window procedure's own seam (`test_support::the_system_asks`); the turn it wakes is
// `FolioApp::settle_session_end`, here with this test's own `recovered` folder. No clock: a wait
// that must run out has a budget of zero, and one that must not has the suite's patience.

impl Quitting {
    /// **The application's storage on one lane this test serves** (`App::storage_on`), as the
    /// product's is on one storage worker: every job is taken by the test, in the order the
    /// worker would serve it, and none is answered — the document's wait has `budget` to run out
    /// in. The store's sentinel stands.
    fn on_one_scripted_lane(&mut self, budget: std::time::Duration) {
        let (lane, jobs) = crate::persist::StorageLane::scripted();
        let dir = self.dir.clone();
        let mut store = crate::persist::SessionStore::at_on(
            dir.join("session.json"),
            dir.join("session.lock"),
            lane,
        )
        .armed();
        store.set_save_budget(budget);
        self.app().storage_on(store);
        self.jobs = jobs;
    }

    /// **The application's storage on one working storage worker** (`App::storage_on`), as the
    /// product's is: it writes the files and answers, and the document's wait has the suite's
    /// patience. The store's sentinel stands.
    fn on_one_working_lane(&mut self) {
        let dir = self.dir.clone();
        let mut store = crate::persist::SessionStore::at_waking(
            dir.join("session.json"),
            dir.join("session.lock"),
            || {},
        )
        .armed();
        store.set_save_budget(crate::lane::PATIENCE);
        self.app().storage_on(store);
    }

    /// The test's own `recovered` folder.
    fn recovery(&self) -> std::path::PathBuf {
        self.dir.join(crate::preview::RECOVERED_FOLDER)
    }

    /// **The turn the system's news wakes**, keeping in the test's folder.
    fn settle_the_systems_end(&mut self) -> Vec<crate::preview::Kept> {
        let recovery = self.recovery();
        self.application
            .folio
            .settle_session_end_keeping_in(&self.application.event_loop, &recovery)
    }

    /// What the test's worker was handed, in the order it would serve it, each job named by its
    /// asker: a document store's by its file, a preview save as `preview`, the session's
    /// document as `document`.
    fn handed(&self) -> Vec<&'static str> {
        std::iter::from_fn(|| self.jobs.next())
            .map(|job| match job {
                crate::persist::ScriptedJob::Document(job) => [
                    (crate::persist::SETTINGS_FILE_NAME, "settings"),
                    (crate::persist::KEYBINDINGS_FILE_NAME, "keybindings"),
                    (crate::persist::PROFILES_FILE_NAME, "profiles"),
                    (crate::pins::PINS_FILE_NAME, "pins"),
                ]
                .into_iter()
                .find(|(file, _)| job.which.ends_with(file))
                .map_or("preview", |(_, asker)| asker),
                crate::persist::ScriptedJob::Session => "document",
                _ => "other",
            })
            .collect()
    }

    /// Whether the run's sentinel stands.
    fn sentinel_stands(&self) -> bool {
        self.dir.join("session.lock").exists()
    }

    /// The names of the copies in the test's `recovered` folder.
    fn copy_names(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.recovery()) else {
            return Vec::new();
        };
        entries
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }
}

/// RED (T-ENDSESSION-SAVES) — **the system's end hands every window's save to the storage worker
/// ahead of the session document**, and tears nothing down.
///
/// On one lane, as the product's: the worker serves its queue in order, so the document's
/// landing is what says the saves ahead of it were served — its one wait is the drain.
///
/// MUTATION: in `FolioApp::settle_session_end_keeping_in`, hand the saves over after
/// `session_end::settle` (move the `hand_over_for_the_systems_end` call below it) — the worker is
/// handed `document, preview, preview`.
#[test]
fn the_systems_end_hands_every_save_to_the_worker_ahead_of_the_document() {
    let _news = crate::test_support::EndSessionHome::new("end-order");
    let mut quitting = Quitting::open("end-order", ["one.md", "two.md"]);
    quitting.on_one_scripted_lane(std::time::Duration::ZERO);
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let _ = quitting.settle_the_systems_end();
    assert_eq!(
        quitting.handed(),
        ["preview", "preview", "document"],
        "both saves, then the document behind them"
    );
    assert_eq!(
        quitting.application.folio.windows.len(),
        2,
        "nothing is torn down"
    );
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned()),
        "and the window thread wrote nothing over a file"
    );
}

/// RED (T-ENDSESSION-SAVES) — **the document's one wait serves the saves queued ahead of it:
/// both files carry their edits, the document lands, the sentinel goes, and nothing is copied.**
///
/// The shipped defect: in 0.4.6 and 0.4.7 this road wrote only the document, and the system
/// ended the process over both edits.
///
/// MUTATION: in `Runtime::hand_over_for_the_systems_end`, hand nothing over (answer
/// `preview::HandedOver::default()`) — both files are as they were read, and both edits copied.
#[test]
fn the_systems_end_saves_every_edit_before_the_document_lands() {
    let _news = crate::test_support::EndSessionHome::new("end-saved");
    let mut quitting = Quitting::open("end-saved", ["one.md", "two.md"]);
    quitting.on_one_working_lane();
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let kept = quitting.settle_the_systems_end();
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (format!("{READ}{TYPED}"), format!("{READ}{TYPED}")),
        "both edits are in their files"
    );
    assert!(
        kept.iter()
            .all(|one| matches!(one, crate::preview::Kept::Saved { .. }))
            && kept.len() == 2,
        "both said saved: {kept:?}"
    );
    assert_eq!(quitting.copies(), Vec::<String>::new(), "nothing is copied");
    assert!(
        !quitting.sentinel_stands(),
        "the document landed: the run claims its clean exit"
    );
    assert!(!quitting.dirty(1) && !quitting.dirty(2));
    assert_eq!(quitting.application.folio.windows.len(), 2);
}

/// RED (T-RESTART-REGISTRATION) — **the Restart Manager's close is the question and then a
/// leaving: both edits and the layout are written first, and then the loop is asked to exit with
/// every window let go.**
///
/// `ENDSESSION_CLOSEAPP`: an installer or the system's servicing needs a file Folio holds. The
/// session goes on, so nobody ends the process; before this ticket the question wrote the
/// layout, `WM_ENDSESSION(TRUE)` was heard as nothing, and Folio stayed — its document held for
/// the rest of the run, and the installer told the file was in use.
///
/// MUTATION: in `FolioApp::settle_session_end_keeping_in`, answer `Settled::Closed` with
/// `closed = false` — both windows stay and the loop is never asked to exit.
#[test]
fn the_restart_managers_close_saves_then_leaves() {
    let _news = crate::test_support::EndSessionHome::new("end-closed");
    let mut quitting = Quitting::open("end-closed", ["one.md", "two.md"]);
    quitting.on_one_working_lane();
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let _ = quitting.settle_the_systems_end();
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (format!("{READ}{TYPED}"), format!("{READ}{TYPED}")),
        "both edits are in their files"
    );
    assert!(!quitting.sentinel_stands(), "and the layout landed");
    assert_eq!(
        quitting.application.folio.windows.len(),
        2,
        "nothing is gone yet"
    );
    let _ = quitting.application.event_loop.ledger.take();

    assert_eq!(
        bt_platform::session_end::answer(
            bt_platform::session_end::WM_ENDSESSION,
            1,
            bt_platform::session_end::ENDSESSION_CLOSEAPP,
            &crate::session_end::hear
        ),
        Some(0),
        "the close is processed"
    );
    let kept = quitting.settle_the_systems_end();
    assert_eq!(kept, Vec::new(), "nothing more was owed");
    assert_eq!(
        quitting.application.folio.windows.len(),
        0,
        "every window is let go"
    );
    assert!(
        quitting
            .application
            .event_loop
            .ledger
            .take()
            .contains(&crate::headless::WindowEffect::Exit),
        "and the loop is asked to exit, so the process leaves by itself"
    );
    assert_eq!(quitting.copies(), Vec::<String>::new(), "nothing is copied");
    assert!(!quitting.sentinel_stands(), "the run's clean exit stands");
}

/// RED (T-ENDSESSION-SAVES) — **a save that had not landed when the document's wait ran out is
/// copied into `recovered`, never over its file, and the sentinel stands.**
///
/// The worker is handed both saves and the document and serves none before the bound (here a
/// budget of zero): the files may yet take them; the copies keep both edits whatever they do.
///
/// MUTATION: in `FolioApp::keep_what_the_systems_end_did_not_save`, drop the
/// `Runtime::keep_what_the_systems_end_did_not_save` call — no copy is made.
#[test]
fn the_systems_end_copies_what_had_not_landed_at_the_bound() {
    let _news = crate::test_support::EndSessionHome::new("end-bound");
    let mut quitting = Quitting::open("end-bound", ["one.md", "two.md"]);
    quitting.on_one_scripted_lane(std::time::Duration::ZERO);
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let kept = quitting.settle_the_systems_end();
    assert_eq!(
        quitting.copies(),
        [format!("{READ}{TYPED}"), format!("{READ}{TYPED}")],
        "both edits are kept"
    );
    assert!(
        kept.iter()
            .all(|one| matches!(one, crate::preview::Kept::Copied { .. }))
            && kept.len() == 2,
        "both said copied: {kept:?}"
    );
    assert_eq!(
        (quitting.file(1), quitting.file(2)),
        (READ.to_owned(), READ.to_owned()),
        "never over the files"
    );
    assert!(
        quitting.sentinel_stands(),
        "the document did not land: the sentinel stands"
    );
}

/// RED (T-ENDSESSION-SAVES) — **a session taken back finds every window as it was: the buffer
/// whose save landed clean, the one whose save met another writer's bytes still dirty, its edit
/// also copied.**
///
/// The second file is changed under its buffer before the system asks, so its save meets
/// another writer's bytes; the first lands. Then `WM_ENDSESSION(FALSE)`.
///
/// MUTATION: in `FolioApp::hand_over_for_the_systems_end`, hand over the stop's way
/// (`Runtime::keep_unsaved_edits`, which takes the pools out of the tabs) — the tabs hold no
/// pool to keep from: nothing is said saved or copied ("the first saved, the second copied"
/// goes red), and the edits are no longer in their windows.
#[test]
fn a_session_taken_back_finds_every_window_and_every_edit_as_it_was() {
    let _news = crate::test_support::EndSessionHome::new("end-back");
    let mut quitting = Quitting::open("end-back", ["one.md", "two.md"]);
    quitting.on_one_working_lane();
    let theirs = "another writer\n";
    std::fs::write(&quitting.paths[1], theirs).expect("another writer writes the second file");
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let kept = quitting.settle_the_systems_end();
    assert!(
        matches!(
            kept.as_slice(),
            [
                crate::preview::Kept::Saved { .. },
                crate::preview::Kept::Copied { .. }
            ]
        ),
        "the first saved, the second copied: {kept:?}"
    );
    assert_eq!(
        bt_platform::session_end::answer(
            bt_platform::session_end::WM_ENDSESSION,
            0,
            0,
            &crate::session_end::hear
        ),
        Some(0),
        "the shutdown is taken back"
    );
    assert_eq!(quitting.settle_the_systems_end(), Vec::new());
    assert_eq!(quitting.application.folio.windows.len(), 2, "both windows");
    assert!(
        !quitting.dirty(1),
        "the save that landed left its buffer clean"
    );
    assert!(
        quitting.dirty(2),
        "the one that did not left its buffer holding the edit"
    );
    assert_eq!(quitting.file(1), format!("{READ}{TYPED}"));
    assert_eq!(quitting.file(2), theirs, "their bytes stay in the second");
    assert_eq!(quitting.copies(), [format!("{READ}{TYPED}")]);
    assert!(quitting.sentinel_stands(), "the run is running again");
    assert!(!crate::session_end::holds_the_document());
}

/// RED (T-ENDSESSION-SAVES) — **an owed hand-editable document goes to the worker ahead of
/// everything, and is copied into `recovered` when it had not landed at the bound.**
///
/// A change of the terminal face is on its way to `settings.json` when the system asks; nothing
/// answers it before the document's wait runs out. The copy is said in `diagnostics.log` only:
/// the road has no box to raise (`IntoTheLog`).
///
/// MUTATION: in `FolioApp::keep_what_the_systems_end_did_not_save`, drop the
/// `keep_owed_documents_over` call — no `settings.json` copy is made.
#[test]
fn the_systems_end_keeps_an_owed_document_beside_the_edits() {
    let _news = crate::test_support::EndSessionHome::new("end-documents");
    let mut quitting = Quitting::open("end-documents", ["one.md", "two.md"]);
    quitting.on_one_scripted_lane(std::time::Duration::ZERO);
    let app = quitting.app();
    assert!(app.settings_store.store(bt_persist::SettingsV1 {
        terminal_font_family: "关机 Shutdown Mono".to_owned(),
        ..bt_persist::SettingsV1::default()
    }));
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let _ = quitting.settle_the_systems_end();
    assert_eq!(
        quitting.handed(),
        ["settings", "preview", "preview", "document"],
        "the owed document first, then the saves, then the session"
    );
    let names = quitting.copy_names();
    assert_eq!(
        names
            .iter()
            .filter(|name| name.ends_with(crate::persist::SETTINGS_FILE_NAME))
            .count(),
        1,
        "the owed change is kept: {names:?}"
    );
    assert_eq!(names.len(), 3, "beside the two edits: {names:?}");
}

/// RED (T-ENDSESSION-SAVES, review N3) — **a quit in its documents phase keeps the documents
/// its own**: the system's end neither hands them over again (`quit_begin` would reset the quit's
/// own recovery) nor copies them; the quit's recovery phase does.
///
/// MUTATION: in `FolioApp::settle_session_end_keeping_in`, take `documents` as true whatever the
/// quit holds — a `settings.json` copy is made beside the edits.
#[test]
fn the_systems_end_leaves_a_quits_documents_to_the_quit() {
    let _news = crate::test_support::EndSessionHome::new("end-quit-documents");
    let mut quitting = Quitting::open("end-quit-documents", ["one.md", "two.md"]);
    quitting.on_one_scripted_lane(std::time::Duration::ZERO);
    let app = quitting.app();
    assert!(app.settings_store.store(bt_persist::SettingsV1 {
        terminal_font_family: "退出 Quitting Mono".to_owned(),
        ..bt_persist::SettingsV1::default()
    }));
    let quit = crate::quit::Quit::begin(Vec::new());
    assert!(
        quit.holds_the_storage_worker(),
        "the quit is in its documents phase"
    );
    app.quit = Some(quit);
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let _ = quitting.settle_the_systems_end();
    assert_eq!(
        quitting.handed(),
        ["settings", "preview", "preview", "document"],
        "the quit's write stays the one on the worker: nothing sends it again"
    );
    let names = quitting.copy_names();
    assert!(
        !names
            .iter()
            .any(|name| name.ends_with(crate::persist::SETTINGS_FILE_NAME)),
        "the quit's document is left to the quit: {names:?}"
    );
    assert_eq!(names.len(), 2, "the two edits are kept: {names:?}");
}

/// RED (T-ENDSESSION-SAVES) — **the question is settled once per span**: the system sends it to
/// every top-level window, and the second window's question hands nothing over again, writes no
/// second document and copies nothing twice.
///
/// MUTATION: drop the once-per-span guard (in `session_end::owes_the_write`, the
/// `!SETTLED.with(Cell::get)` term, and `settle`'s `AlreadySaved` arm) — the worker is handed a
/// second document (`preview, preview, document, document`), and each edit is copied twice.
#[test]
fn the_systems_question_to_every_window_is_settled_once() {
    let _news = crate::test_support::EndSessionHome::new("end-once");
    let mut quitting = Quitting::open("end-once", ["one.md", "two.md"]);
    quitting.on_one_scripted_lane(std::time::Duration::ZERO);
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    assert_eq!(crate::test_support::the_system_asks(), Some(1));
    let _ = quitting.settle_the_systems_end();
    assert_eq!(quitting.handed(), ["preview", "preview", "document"]);
    assert_eq!(quitting.copies().len(), 2, "each edit copied once");
}

// ── The window's doors to the system, driven (T-NATIVE-HANDLE-BEHIND-THE-SEAM) ──────────────────
//
// One test per group of the doors that replaced the window's platform handle: the window's place
// on the desktop (read), its dress (told), the keyboard and the foreground, attention, the taskbar
// button, the system's news, and a page's place for the web engine. Each drives the runtime's own
// code over a headless window, whose questions answer what the test scripts
// (`headless::PlatformAnswers`) and whose instructions land on its ledger.

/// One headless window holding a single terminal tab, its ledger emptied.
fn one_window(tag: &str) -> HeadlessFolio {
    HeadlessFolio::with_tabs(tag, vec![tab_holding(leaf_saying("门 door"))], 0)
}

/// The window's questions answering `answers`.
fn answering(folio: &HeadlessFolio, answers: PlatformAnswers) {
    folio.window.window.answers.set(answers);
}

const RECT: bt_platform::WindowRect = bt_platform::WindowRect {
    left: 100,
    top: 50,
    right: 900,
    bottom: 650,
};

/// RED — **where the window is on the desktop is read through its own doors**: iconic and
/// cloaked each make the turn's reading hidden, a covered window reads unexposed, the snapshot
/// measures the rectangle the window door names, the work area is the display's as the door names
/// it, the glass under a point and the pointer are the door's answers.
///
/// MUTATION: make `window_is_hidden` read `false` instead of `window.is_iconic() ||
/// window.is_cloaked()` — the first two readings go red; make `window_snapshot` measure nothing
/// (`measured = None`) — the bounds go red; take the door out of `refresh_work_area` — the work
/// area stays unknown.
#[test]
fn the_windows_place_is_read_through_its_doors() {
    let mut folio = one_window("seam-door-place");
    answering(
        &folio,
        PlatformAnswers {
            iconic: true,
            ..PlatformAnswers::default()
        },
    );
    folio.runtime().observe_window_place();
    assert!(
        folio.window.observed_place.hidden,
        "an iconic window is hidden"
    );
    assert!(folio.runtime().window_is_iconic());

    answering(
        &folio,
        PlatformAnswers {
            cloaked: true,
            ..PlatformAnswers::default()
        },
    );
    folio.runtime().observe_window_place();
    assert!(
        folio.window.observed_place.hidden,
        "a cloaked window is hidden"
    );

    answering(
        &folio,
        PlatformAnswers {
            exposed: false,
            outer_rect: Some(RECT),
            work_area: Some(RECT),
            glass: crate::GlassHere::Theirs,
            pointer: Some((12, 34)),
            ..PlatformAnswers::default()
        },
    );
    folio.runtime().observe_window_place();
    let place = folio.window.observed_place;
    assert!(
        !place.hidden && !place.exposed,
        "a covered window is on the screen and unexposed: {place:?}"
    );
    let snapshot = folio.runtime().window_snapshot();
    assert_eq!(
        snapshot.placement.bounds,
        crate::persisted_window_bounds(RECT, 1.0),
        "the snapshot measures the rectangle the window door names"
    );
    folio.runtime().refresh_work_area();
    assert_eq!(
        folio.window.work_area,
        bt_layout::WorkAreaHint::Known(bt_layout::LogicalSize::px(800, 600)),
        "the work area is the display's, as the window door names it"
    );
    assert_eq!(
        folio.runtime().glass_here(PhysicalPosition::new(5.0, 6.0)),
        crate::GlassHere::Theirs
    );
    assert_eq!(
        folio.runtime().platform_pointer_now(),
        Some(PhysicalPosition::new(12.0, 34.0))
    );
}

/// RED — **the window's dress is told through its doors, with its arguments**: always-on-top,
/// the system backdrop, the frame's dark plate and the class background each land as the effect
/// the window would have had.
///
/// MUTATION: drop the `set_topmost` call from `apply_always_on_top` — `Topmost(true)` is missing;
/// make `install_theme_class_background` tell `None` — the background's colour goes red.
#[test]
fn the_windows_dress_is_told_through_its_doors() {
    let mut folio = one_window("seam-door-dress");
    folio.app.acrylic_available = true;
    folio.window.dwm_dark_mode = None;
    let mut runtime = folio.runtime();
    runtime
        .apply_always_on_top(true)
        .expect("the row is answered");
    runtime.apply_acrylic(true).expect("the row is answered");
    runtime
        .apply_window_dark_mode()
        .expect("the plate is answered");
    crate::install_theme_class_background(&folio.window.window);
    let dark = !bt_render::background_is_light(bt_render::background_rgb());
    let opaque = bt_render::window_ground().alpha >= 1.0;
    let effects = folio.ledger.take();
    let told: Vec<&WindowEffect> = effects
        .iter()
        .filter(|effect| {
            matches!(
                effect,
                WindowEffect::Topmost(_)
                    | WindowEffect::Backdrop(_)
                    | WindowEffect::DarkMode(_)
                    | WindowEffect::ClassBackground(_)
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            &WindowEffect::Topmost(true),
            &WindowEffect::Backdrop(true),
            &WindowEffect::DarkMode(dark),
            &WindowEffect::ClassBackground(opaque.then(crate::background_rgb)),
        ],
        "every instruction, in the order it was given: {effects:?}"
    );
}

/// RED — **a raised window is restored before it takes the foreground**, and the keyboard, the
/// close and a page's keyboard all go through the window's doors.
///
/// MUTATION: swap `restore_minimized_window(window)?` below the foreground in
/// `bring_owned_window_forward` — the order goes red; make `take_owned_keyboard_focus` answer `Ok`
/// without `window.take_foreground()` — `ForegroundTaken` is missing and the refusal is not said.
#[test]
fn a_raised_window_is_restored_before_it_takes_the_foreground() {
    let folio = one_window("seam-door-foreground");
    answering(
        &folio,
        PlatformAnswers {
            minimized: Some(true),
            ..PlatformAnswers::default()
        },
    );
    crate::bring_owned_window_forward(&folio.window.window).expect("the system lets it");
    assert_eq!(
        folio.ledger.take(),
        [
            WindowEffect::Minimized(false),
            WindowEffect::ForegroundTaken
        ],
        "restored, then given the foreground"
    );
}

/// RED — **the keyboard is taken through the foreground door**, and a refusal from the system is
/// said; the close is asked through the window's door; a page's find report takes the keyboard
/// back into the window while the capsule's field is focused.
///
/// MUTATION: make `take_owned_keyboard_focus` answer `Ok(())` — the refusal goes red; drop the
/// `take_keyboard_focus` call from `web_find_reported` — `KeyboardFocusTaken` is missing.
#[test]
fn the_keyboard_is_taken_through_the_foreground_door() {
    let mut folio = one_window("seam-door-keyboard");
    folio
        .runtime()
        .give_foreground_with_retry()
        .expect("the system lets it");
    assert_eq!(folio.ledger.take(), [WindowEffect::ForegroundTaken]);
    answering(
        &folio,
        PlatformAnswers {
            takes_the_foreground: false,
            ..PlatformAnswers::default()
        },
    );
    assert!(
        folio.runtime().give_foreground_with_retry().is_err(),
        "a window the system would not give the keyboard says so"
    );
    folio
        .runtime()
        .request_window_close(bt_platform::close_road::OwnCloseRoad::CaptionButton)
        .expect("asked");
    assert_eq!(
        folio.ledger.take(),
        [
            WindowEffect::ForegroundTaken,
            WindowEffect::CloseRequested(bt_platform::close_road::OwnCloseRoad::CaptionButton)
        ]
    );
    let seat = folio.window.tabs[0].seats.identity();
    folio
        .runtime()
        .open_search(seat)
        .expect("the capsule opens");
    folio.ledger.take();
    folio
        .runtime()
        .web_find_reported(1, 1)
        .expect("the engine's count is taken");
    assert!(
        folio
            .ledger
            .take()
            .contains(&WindowEffect::KeyboardFocusTaken),
        "the keyboard comes back into the window while the field is focused"
    );
}

/// RED — **a flash for attention goes to the window's own button**: a delivery whose reach is the
/// taskbar flashes it, once for the turn's deliveries.
///
/// MUTATION: drop `self.window.window.flash()` from `raise_attention` — `Flashed` is missing.
#[test]
fn a_flash_for_attention_goes_through_the_windows_door() {
    let mut folio = one_window("seam-door-attention");
    let tab = folio.window.tabs[0].id;
    let seat = folio.window.tabs[0].seats.identity();
    let delivery = |title: &str| crate::AttentionDelivery {
        tab,
        seat,
        reach: crate::attention::Reach::Flash,
        why: crate::attention::Why::Awaiting,
        title: title.to_owned(),
        body: None,
    };
    folio
        .runtime()
        .raise_attention(vec![delivery("等你 waiting"), delivery("second")])
        .expect("the deliveries are answered");
    let effects = folio.ledger.take();
    assert_eq!(
        effects
            .iter()
            .filter(|effect| **effect == WindowEffect::Flashed)
            .count(),
        1,
        "one flash for the turn's deliveries: {effects:?}"
    );
}

/// RED — **the taskbar button is told each new progress through the window's door**, once, and
/// never the reading it already shows.
///
/// MUTATION: make `TaskbarMirror::show` build no button (`self.refused = true`) — nothing is told.
#[test]
fn the_taskbar_button_is_told_through_the_windows_door() {
    let folio = one_window("seam-door-taskbar");
    let mut mirror = crate::TaskbarMirror::default();
    let half = bt_platform::TaskbarProgress {
        state: bt_platform::TaskbarProgressState::Normal,
        value: Some((50, 100)),
    };
    for wanted in [bt_platform::TaskbarProgress::CLEARED, half, half] {
        mirror.show(&folio.window.window, wanted);
    }
    assert_eq!(folio.ledger.take(), [WindowEffect::TaskbarProgress(half)]);
}

/// RED — **a window is born listening to the system** through its own doors: the preference
/// broadcasts, the end-of-session question and UI Automation's questions (T-UIA-SKELETON) are
/// each asked for once, as the window is built.
///
/// MUTATION: drop the `watch_session_end` call from `new_window_runtime` — `SessionEndWatched` is
/// missing.
#[test]
fn a_window_is_born_listening_to_the_system() {
    let folio = one_window("seam-door-news");
    let ledger = Ledger::default();
    let parts = HeadlessParts::new(&folio.app.gpu, 2, (800, 600), 1.0, &ledger);
    let window = headless_window(
        &folio.app,
        parts,
        vec![tab_holding(leaf_saying("新 new"))],
        0,
    );
    let effects = ledger.take();
    for asked in [
        WindowEffect::SystemSettingsWatched,
        WindowEffect::SessionEndWatched,
        WindowEffect::UiAutomationAnswered,
    ] {
        assert_eq!(
            effects.iter().filter(|effect| **effect == asked).count(),
            1,
            "{asked:?} once: {effects:?}"
        );
    }
    drop(window);
}

/// RED — **a page is opened on the place the window door names**: the page's own name in this
/// window is asked of the window, and a window that hosts no engine answers the open with its
/// refusal.
///
/// MUTATION: open the seat without asking the window for the page's place — `PageAddressed` is
/// missing.
#[test]
fn a_page_is_opened_on_the_place_the_window_door_names() {
    let mut folio = one_window("seam-door-page");
    let leaf = crate::LeafId {
        tab: folio.window.tabs[0].id,
        seat: folio.window.tabs[0].seats.identity(),
    };
    let refused = folio
        .runtime()
        .open_web_page_on(leaf, "https://example.com/页", crate::webnav::Mint::Nothing)
        .expect_err("a headless window hosts no web engine");
    assert!(
        refused.to_string().contains("no web engine"),
        "the window's own refusal: {refused:#}"
    );
    assert_eq!(
        folio.ledger.take(),
        [WindowEffect::PageAddressed(bt_platform::PageVisual {
            tab: leaf.tab.0,
            seat: leaf.seat.0,
        })]
    );
}

// ── the storage lane's answers, heard in the order they were asked (T-STORAGE-LANE-ORDER-BY-CONSTRUCTION) ──

/// **Two windows, each with one tab holding a preview of a real file typed into**, their saves
/// handed to one storage lane whose queue the test serves (`persist::StorageLane::scripted`).
/// Every asker of the application asks on that lane — the session store, the preview desk and
/// the four documents' stores, in a scratch folder — as the product's all share one, so the
/// drain's mark and every asker's identities come from one ledger.
struct TwoWindowsSaving {
    application: HeadlessApplication,
    jobs: crate::persist::ScriptedJobs,
    /// Each window's id and the surface its tab's preview pane is, in window order.
    windows: [(WindowId, crate::PreviewSurface); 2],
    dir: std::path::PathBuf,
}

impl TwoWindowsSaving {
    fn open(tag: &str) -> Self {
        let dir = crate::test_support::disk_scratch(&format!("storage-order-{tag}"));
        let typed = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, READ).expect("the file is written");
            let mut buffer = crate::test_support::buffer_read_from(&path);
            assert!(buffer.edit_content(|body| {
                body.push_str(TYPED);
                true
            }));
            buffer
        };
        let (first_tab, first_seat) = tab_with_a_preview(1, vec![typed("一 first.txt")]);
        let mut folio = HeadlessFolio::with_tabs(tag, vec![first_tab], 0);
        let (lane, jobs) = crate::persist::StorageLane::scripted();
        folio.app.storage_on(crate::persist::SessionStore::at_on(
            dir.join("session.json"),
            dir.join("session.lock"),
            lane,
        ));
        let (second_tab, second_seat) = tab_with_a_preview(2, vec![typed("二 second.txt")]);
        let other = headless_window(
            &folio.app,
            HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
            vec![second_tab],
            0,
        );
        let mut application = HeadlessApplication::of(folio);
        let first = application.id;
        let second = WindowId::from(2);
        application.folio.windows.insert(second, other);
        Self {
            application,
            jobs,
            windows: [
                (
                    first,
                    crate::test_support::seat_of(crate::TabId(1), first_seat),
                ),
                (
                    second,
                    crate::test_support::seat_of(crate::TabId(2), second_seat),
                ),
            ],
            dir,
        }
    }

    /// `Ctrl+S` on window `at`'s pane: the save handed to the storage worker, as the press hands
    /// it.
    fn press_save(&mut self, at: usize) {
        let (id, surface) = self.windows[at];
        let mut runtime = self
            .application
            .folio
            .runtime(id)
            .expect("the window is open");
        let crate::Runtime { app, window } = &mut runtime;
        let pool = &mut window.tabs[0].preview_pool;
        let source = pool
            .buffers()
            .next()
            .expect("the tab's buffer")
            .source()
            .clone();
        let buffer = pool.get_mut(&source).expect("the tab's buffer");
        assert_eq!(
            buffer.request_save(&mut app.preview_saves, surface),
            crate::preview::SaveAsked::Sent,
            "the save is handed to the worker"
        );
    }

    /// **The worker serves the next save on drive 7, which cannot exchange two files in one
    /// step**: the save lands by an ordinary write.
    fn serve_on_drive_seven(&self) {
        let job = crate::test_support::next_document(&self.jobs);
        let _ = crate::test_support::serve_on_a_volume(
            job,
            crate::test_support::NoExchangeDrive {
                drive: 7,
                seen: std::sync::Arc::default(),
            },
            None,
        );
    }

    /// What window `at`'s pane says about its last save.
    fn notice(&mut self, at: usize) -> Option<String> {
        let (id, surface) = self.windows[at];
        let runtime = self
            .application
            .folio
            .runtime(id)
            .expect("the window is open");
        runtime
            .preview_pane(surface)
            .and_then(|pane| pane.notice())
            .map(|(notice, _)| notice.clone())
    }
}

impl Drop for TwoWindowsSaving {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// RED (T-STORAGE-LANE-ORDER-BY-CONSTRUCTION, plan row 104, T2) — **the storage lane's answers
/// are heard in the order they were asked, across the windows**: the second window's save is
/// asked first and the first window's second, both land on a drive that cannot exchange two
/// files in one step, and both have ended before the one wake's turn
/// (`AppEvent::DocumentsAnswered`). The sentence of a save by an ordinary write is said once per
/// drive (`PreviewSaves::saved`), so it belongs to the save asked first — the second window's —
/// and the first window's pane says "Saved". No timing decides it: every answer is in before the
/// drain.
///
/// Red on the base (`b31af5d89`): the preview's answers were heard window by window, so the first
/// window's — asked second — took the drive's one sentence.
#[test]
fn the_storage_lanes_answers_are_heard_in_the_order_they_were_asked_across_the_windows() {
    let mut saving = TwoWindowsSaving::open("across-windows");
    saving.press_save(1);
    saving.press_save(0);
    saving.serve_on_drive_seven();
    saving.serve_on_drive_seven();
    saving
        .application
        .folio
        .take_document_answers()
        .expect("the answers are heard");
    assert_eq!(
        saving.notice(1).as_deref(),
        Some(crate::preview::preview_saved_ordinarily_notice()),
        "the save asked first says the drive's one sentence"
    );
    assert_eq!(
        saving.notice(0).as_deref(),
        Some(crate::preview::preview_saved_notice()),
        "the save asked second says Saved"
    );
}

/// RED (T-STORAGE-LANE-ORDER-BY-CONSTRUCTION, plan row 104, T2) — **one drain hears every
/// asker's answers in the order the lane admitted them**: a preview save in the second window, a
/// `settings.json` write, and a preview save in the first window, asked in that order on one
/// storage lane and all ended before the wake's turn, are heard preview, settings, preview — not
/// asker by asker, nor window by window.
///
/// MUTATION: in `App::storage_answers`, hand the askers' answers on one asker after another
/// instead of merging them (`lane::in_admission_order`) — the drain hears settings first.
#[test]
fn one_drain_hears_every_askers_answers_in_the_order_the_lane_admitted_them() {
    let mut saving = TwoWindowsSaving::open("across-askers");
    saving.press_save(1);
    assert!(
        saving
            .application
            .folio
            .app
            .as_mut()
            .expect("the application")
            .settings_store
            .store(bt_persist::SettingsV1 {
                terminal_font_size: 19,
                ..bt_persist::SettingsV1::default()
            }),
        "the setting is handed to the worker"
    );
    saving.press_save(0);
    saving.serve_on_drive_seven();
    let settings = crate::test_support::next_document(&saving.jobs);
    let _ = crate::test_support::serve_on_a_worker(settings, None);
    saving.serve_on_drive_seven();
    let _ = crate::runtime::storage::take_heard();
    saving
        .application
        .folio
        .take_document_answers()
        .expect("the answers are heard");
    assert_eq!(
        crate::runtime::storage::take_heard(),
        ["preview", "settings", "preview"],
        "heard in the order asked"
    );
    assert_eq!(
        saving.notice(1).as_deref(),
        Some(crate::preview::preview_saved_ordinarily_notice()),
        "the save asked first says the drive's one sentence"
    );
}

// ── One storage lane, as the product's (T-HEADLESS-HARNESS-ONE-STORAGE-LANE, plan row 123) ────

/// RED (T-HEADLESS-HARNESS-ONE-STORAGE-LANE, plan row 123) — **a save on the default headless
/// application lands, and the one drain hears it**: the application's storage is the product's
/// (one working lane, the session store's, and every asker on it), so `Ctrl+S` hands the edited
/// file to that lane's worker, the worker writes it, and the drain, reading its one mark from the
/// session store's lane, takes the answer from the ledger the save was admitted to and hears it
/// on the pane.
///
/// Red on the base (`9ac40b223`): the preview saves were on a lane no worker served, so the save
/// was refused at the door and the file kept its old bytes. With the session store moved to one
/// lane and the preview saves left on another working lane (the half-move), the take panics on
/// the mark of another ledger (`lane::Request::is_marked_by`).
#[test]
fn a_save_on_the_default_headless_application_lands_and_its_drain_hears_it() {
    let dir = crate::test_support::disk_scratch("one-storage-lane-save");
    let path = dir.join("一 one.md");
    std::fs::write(&path, READ).expect("the file is written");
    let mut buffer = crate::test_support::buffer_read_from(&path);
    assert!(buffer.edit_content(|body| {
        body.push_str(TYPED);
        true
    }));
    let (tab, seat) = tab_with_a_preview(1, vec![buffer]);
    let mut application = HeadlessApplication::of(HeadlessFolio::with_tabs(
        "one-storage-lane-save",
        vec![tab],
        0,
    ));
    let surface = crate::test_support::seat_of(crate::TabId(1), seat);
    application
        .runtime()
        .save_preview_on(surface)
        .expect("the verb runs");
    let _ = crate::runtime::storage::take_heard();
    let mut heard = Vec::new();
    crate::lane::wait_until("the save's answer, heard by the drain", || {
        application
            .folio
            .take_document_answers()
            .expect("the answers are heard");
        heard.extend(crate::runtime::storage::take_heard());
        !heard.is_empty()
    });
    assert_eq!(heard, ["preview"], "the drain heard the save");
    assert_eq!(
        std::fs::read_to_string(&path).expect("the file reads"),
        format!("{READ}{TYPED}"),
        "the worker wrote the edit"
    );
    assert_eq!(
        application
            .runtime()
            .preview_pane(surface)
            .and_then(|pane| pane.notice())
            .map(|(notice, _)| notice.clone())
            .as_deref(),
        Some(crate::preview::preview_saved_notice()),
        "and the pane says Saved"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED (T-HEADLESS-HARNESS-ONE-STORAGE-LANE, plan row 123) — **the close and quit harnesses keep
/// every storage asker on the session store's lane**: each lane a harness makes its own
/// (`Saving`'s and `Quitting`'s scripted lane, the scripted lane of `on_one_scripted_lane`, the
/// working one of `on_one_working_lane`) carries the session store and the five other askers, as
/// the product's one lane does.
///
/// Red on the base (`9ac40b223`): each moved the session store and the preview saves and left the
/// settings, keybindings, profiles and pins stores on the default application's lane.
#[test]
fn the_close_and_quit_harnesses_keep_every_storage_asker_on_one_lane() {
    let saving = Saving::open("one-lane", &["一 one.md"]);
    assert_eq!(
        crate::headless::askers_off_the_storage_lane(
            saving
                .application
                .folio
                .app
                .as_ref()
                .expect("the application")
        ),
        Vec::<&str>::new(),
        "the close harness"
    );
    let mut quitting = Quitting::open("one-lane", ["one.md", "two.md"]);
    let off =
        |quitting: &mut Quitting| crate::headless::askers_off_the_storage_lane(quitting.app());
    assert_eq!(off(&mut quitting), Vec::<&str>::new(), "the quit harness");
    quitting.on_one_scripted_lane(std::time::Duration::ZERO);
    assert_eq!(
        off(&mut quitting),
        Vec::<&str>::new(),
        "on one scripted lane"
    );
    quitting.on_one_working_lane();
    assert_eq!(
        off(&mut quitting),
        Vec::<&str>::new(),
        "on one working lane"
    );
}

// ── a window's close says which window and how (0.4.10 plan row 103) ──

/// What the close witness saw of a request that came from another program, `road` by
/// `delivery`, with the window not in front and the pointer `pointer`.
fn foreign_close(
    road: bt_platform::close_road::CloseRoad,
    delivery: bt_platform::close_road::CloseDelivery,
    pointer: bt_platform::close_road::ClosePointer,
) -> bt_platform::close_road::CloseArrival {
    bt_platform::close_road::CloseArrival {
        road,
        delivery: Some(delivery),
        foreground: Some(false),
        pointer,
    }
}

/// The close witness hands window `id` `arrival`, as its hooks would when the message reached it.
fn arrives(
    application: &mut HeadlessApplication,
    id: u64,
    arrival: bt_platform::close_road::CloseArrival,
) {
    application
        .folio
        .runtime(WindowId::from(id))
        .expect("the window is open")
        .window
        .window
        .closes
        .borrow_mut()
        .push_back(arrival);
}

/// One window event to window `id`, dispatched as the loop dispatches it.
fn event_to(application: &mut HeadlessApplication, id: u64, event: WindowEvent) {
    application
        .folio
        .on_window_event(&application.event_loop, WindowId::from(id), event);
}

/// **How a close of the run's last visible window begins its line on this host** (0.4.10 plan
/// row 103): `last window closed — ` where the run ends with it, and `window closed — ` where the
/// application outlives its last window (macOS), so the same close ends nothing
/// (`a_run_ends_with_its_last_visible_window`).
fn closing_the_last_window_begins() -> &'static str {
    if bt_platform::host_platform().an_application_outlives_its_last_window() {
        "Folio: window closed — "
    } else {
        "Folio: last window closed — "
    }
}

/// The whole line a close of the run's last visible window writes on this host: `body` after
/// [`closing_the_last_window_begins`], and `; windows left=0` where the close ends nothing.
fn closing_the_last_window_says(body: &str) -> String {
    let tail = if bt_platform::host_platform().an_application_outlives_its_last_window() {
        "; windows left=0"
    } else {
        ""
    };
    format!("{}{body}{tail}", closing_the_last_window_begins())
}

/// The close lines said since the ledger was last read, in order; the ledger is emptied.
fn close_lines(application: &HeadlessApplication) -> Vec<String> {
    application
        .event_loop
        .ledger
        .take()
        .into_iter()
        .filter_map(|effect| match effect {
            WindowEffect::Noted(line)
                if line.starts_with("Folio: window closed")
                    || line.starts_with("Folio: last window closed") =>
            {
                Some(line)
            }
            _ => None,
        })
        .collect()
}

/// The own roads Folio's requests carried since the ledger was last read; the ledger is emptied.
fn own_requests(ledger: &Ledger) -> Vec<bt_platform::close_road::OwnCloseRoad> {
    ledger
        .take()
        .into_iter()
        .filter_map(|effect| match effect {
            WindowEffect::CloseRequested(road) => Some(road),
            _ => None,
        })
        .collect()
}

/// **The first point, scanning the caption band, whose chrome target `wanted` accepts**.
fn chrome_point(
    runtime: &mut crate::Runtime<'_, crate::headless::Headless>,
    wanted: impl Fn(crate::seats::ChromeTarget) -> bool,
) -> PhysicalPosition<f64> {
    (0..40)
        .flat_map(|row| (0..600).map(move |column| (column, row)))
        .map(|(column, row)| {
            PhysicalPosition::new(1199.0 - f64::from(column) * 2.0, f64::from(row) * 2.0 + 1.0)
        })
        .find(|at| runtime.chrome_target_at(*at).is_some_and(&wanted))
        .expect("the caption band holds the target")
}

/// A one-tab window holding an edited file, asked nothing yet — so its close is gate ③'s.
fn one_dirty_window(tag: &str) -> HeadlessApplication {
    let path = host_spelling(r"C:\w\closing.md");
    let mut buffer = buffer_saying(&path, "closing.md", "one\n");
    let mut caret = preview_edit::EditCaret::default();
    let body = buffer.content().cloned().expect("the head landed");
    caret.place(&body, 4, false);
    assert!(
        buffer.edit_by_caret(&mut caret, |content, caret| {
            preview_edit::insert(content, caret, "typed by hand")
        }),
        "the keystroke landed"
    );
    let (tab, _) = tab_with_a_preview(1, vec![buffer]);
    HeadlessApplication::of(the_close_switch_off(HeadlessFolio::with_tabs(
        tag,
        vec![tab],
        0,
    )))
}

/// **The close switch off** (`close_keeps_running`, 0.4.10 plan row 87, part 87a): the run's last
/// ordinary window's close ends the run, as the close lines these tests read are said for; with
/// the switch on, as a new run's settings have it, that close puts the window away instead.
fn the_close_switch_off(mut folio: HeadlessFolio) -> HeadlessFolio {
    let mut settings = folio.app.settings_store.loaded().clone();
    settings.close_keeps_running = false;
    assert!(
        folio.app.settings_store.store(settings),
        "the switch is off"
    );
    folio
}

/// Two ordinary windows, `1` and `2`, nothing asked in either.
fn two_open_windows(tag: &str) -> HeadlessApplication {
    let folio = HeadlessFolio::with_tabs(tag, vec![ringing_tab(1, 2)], 0);
    let second = headless_window(
        &folio.app,
        HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![ringing_tab(2, 1)],
        0,
    );
    let mut application = HeadlessApplication::of(folio);
    application.folio.windows.insert(WindowId::from(2), second);
    application.event_loop.ledger.take();
    application
}

/// RED (mutation: `ChromeTarget::CloseWindow` asking as `OwnCloseRoad::FinalTab`) — **the
/// caption `×` asks the window's close as the caption button**: a real pointer press on the
/// chrome's close target. What the close then says is
/// `an_own_request_with_nothing_to_ask_ends_the_run_saying_its_road`'s claim, and the windows
/// left are `a_close_that_does_not_end_the_run_says_the_windows_left`'s (review N10).
#[test]
fn the_caption_close_button_asks_as_itself() {
    use winit::event::{DeviceId, ElementState, MouseButton};
    let mut application = two_open_windows("close-road-caption");
    let at = chrome_point(&mut application.runtime(), |target| {
        target == crate::seats::ChromeTarget::CloseWindow
    });
    for event in [
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: at,
        },
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        },
    ] {
        event_to(&mut application, 1, event);
    }
    assert_eq!(
        own_requests(&application.event_loop.ledger),
        [bt_platform::close_road::OwnCloseRoad::CaptionButton],
        "the press asks the close by the caption road"
    );
}

/// RED (mutation: `close_tab` asking as `OwnCloseRoad::CaptionButton`) — **closing a window's
/// only tab asks the window's close as the final tab**.
#[test]
fn closing_the_only_tab_asks_as_the_final_tab() {
    let mut folio = HeadlessFolio::with_tabs("close-road-final-tab", vec![ringing_tab(1, 1)], 0);
    folio.runtime().close_tab(0).expect("the tab closes");
    assert_eq!(
        own_requests(&folio.ledger),
        [bt_platform::close_road::OwnCloseRoad::FinalTab]
    );
}

/// RED (mutation: the reaper closing the final tab with `close_tab`) — **a window whose only
/// tab's shells have all exited asks its close as the shells' exit**: the road rides in the
/// request, where the deleted bit rode beside it.
#[test]
fn a_final_tab_whose_shells_exited_asks_as_the_shells_exit() {
    let mut leaf = crate::test_support::leaf_saying("终了 ended");
    leaf.session
        .life_for_test()
        .land(Some(bt_pty::PtySession::fake_exited(
            std::time::Duration::from_secs(60),
            23,
            b"",
            false,
        )));
    let mut folio = HeadlessFolio::with_tabs(
        "close-road-shells-exited",
        vec![crate::test_support::tab_holding(leaf)],
        0,
    );
    folio
        .runtime()
        .reap_exited_tabs(Instant::now())
        .expect("the reaper takes its turn");
    assert_eq!(
        own_requests(&folio.ledger),
        [bt_platform::close_road::OwnCloseRoad::ShellsExited]
    );
}

/// RED (mutation: `exited_tabs_the_loop_may_close` passing every exited tab) — **a final tab whose
/// shells exited beside unsaved edits is never the shells' close**: the loop leaves it standing,
/// asking nothing and requesting nothing, and the close that ends it is the person's own, asked
/// through the gate and said as the final tab (0.4.10 plan row 103). The shells' road never meets
/// the tab's question, which is why `GateRequest::CloseTab` carries no road; the window's own
/// close, gate ③, keeps the road that asked (R7).
#[test]
fn a_final_tab_whose_shells_exited_beside_unsaved_edits_closes_only_as_the_persons() {
    let mut application = one_dirty_window("close-road-exited-dirty");
    {
        let mut runtime = application.runtime();
        for (_, leaf) in runtime.window.tabs[0].leaves_mut() {
            leaf.life_for_test()
                .land(Some(bt_pty::PtySession::fake_exited(
                    std::time::Duration::from_secs(60),
                    23,
                    b"",
                    false,
                )));
        }
        runtime
            .reap_exited_tabs(Instant::now())
            .expect("the reaper takes its turn");
    }
    assert!(
        own_requests(&application.event_loop.ledger).is_empty(),
        "the loop asks no close of a tab whose close would ask"
    );
    assert_eq!(
        application.runtime().window.dirty_gate.request(),
        None,
        "the loop puts no question"
    );
    assert_eq!(application.runtime().window.tabs.len(), 1, "the tab stands");
    application
        .runtime()
        .close_tab(0)
        .expect("the person's close asks");
    assert_eq!(
        application.runtime().window.dirty_gate.request(),
        Some(&restore::GateRequest::CloseTab(0)),
        "the person's close asks first"
    );
    application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");
    assert_eq!(
        own_requests(&application.event_loop.ledger),
        [bt_platform::close_road::OwnCloseRoad::FinalTab]
    );
    application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        close_lines(&application),
        [closing_the_last_window_says(
            "the person closed it; window=ordinary 1; \
          road=final-tab; delivery=posted; foreground=yes; pointer=unread; tabs=1; panes=2"
        )]
    );
}

/// RED (mutation: `FolioApp::close` saying `ClosedHow::Asked` with no arrival) — **Folio's own
/// request, nothing to ask, ends the run on one line that names its road and delivery**.
#[test]
fn an_own_request_with_nothing_to_ask_ends_the_run_saying_its_road() {
    let mut application = HeadlessApplication::of(the_close_switch_off(HeadlessFolio::with_tabs(
        "close-road-own",
        vec![ringing_tab(1, 1)],
        0,
    )));
    application
        .runtime()
        .request_window_close(bt_platform::close_road::OwnCloseRoad::CaptionButton)
        .expect("asked");
    application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        close_lines(&application),
        [closing_the_last_window_says(
            "the person closed it; window=ordinary 1; \
          road=caption-button; delivery=posted; foreground=yes; pointer=unread; tabs=1; panes=1"
        )]
    );
}

/// RED (mutation: `closed_cause` answering `the person closed it` for `CloseRoad::CloseMessage`)
/// — **a close message from another program is not the person**: it says a close message, posted,
/// and where the pointer was.
#[test]
fn another_programs_close_message_says_so() {
    let mut application = HeadlessApplication::of(the_close_switch_off(HeadlessFolio::with_tabs(
        "close-road-foreign",
        vec![ringing_tab(1, 1)],
        0,
    )));
    arrives(
        &mut application,
        1,
        foreign_close(
            bt_platform::close_road::CloseRoad::CloseMessage,
            bt_platform::close_road::CloseDelivery::Posted,
            bt_platform::close_road::ClosePointer::Outside,
        ),
    );
    application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        close_lines(&application),
        [closing_the_last_window_says(
            "a close message; window=ordinary 1; road=close-message; \
          delivery=posted; foreground=no; pointer=outside; tabs=1; panes=1"
        )]
    );
}

/// RED (mutation: an unwitnessed request read as the person's) — **a close request nothing
/// witnessed says so, and reads its unknowns as unread**.
#[test]
fn a_close_request_nothing_witnessed_says_unmarked() {
    let mut application = HeadlessApplication::of(the_close_switch_off(HeadlessFolio::with_tabs(
        "close-road-unmarked",
        vec![ringing_tab(1, 1)],
        0,
    )));
    application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        close_lines(&application),
        [closing_the_last_window_says(
            "an unmarked close request; window=ordinary 1; \
          road=unmarked; delivery=unread; foreground=unread; pointer=unread; tabs=1; panes=1"
        )]
    );
}

/// RED (mutation: `FolioApp::close` reading the arrival afresh, `take_close_arrival`, instead of
/// the one held) — **a close held by gate ③ and answered `Discard` says the road of the request
/// that started it (R7)**.
#[test]
fn a_close_held_by_the_question_keeps_the_road_that_asked() {
    let mut application = one_dirty_window("close-road-held");
    arrives(
        &mut application,
        1,
        foreign_close(
            bt_platform::close_road::CloseRoad::SystemClose(
                bt_platform::close_road::SystemCloseFrom::Keyboard,
            ),
            bt_platform::close_road::CloseDelivery::SentHere,
            bt_platform::close_road::ClosePointer::Outside,
        ),
    );
    application.window_event(WindowEvent::CloseRequested);
    assert_eq!(
        application.runtime().window.dirty_gate.request(),
        Some(&restore::GateRequest::Shut),
        "the close asks first"
    );
    assert!(close_lines(&application).is_empty(), "nothing has closed");
    application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");
    application.window_event(WindowEvent::Focused(true));
    assert_eq!(
        close_lines(&application),
        [closing_the_last_window_says(
            "the system's close command; window=ordinary 1; \
          road=system-close (keyboard); delivery=sent here; foreground=no; pointer=outside; \
          tabs=1; panes=2"
        )]
    );
}

/// RED (mutation: drop the `close_rerun` marker in `FolioApp::settle_close_waits`) — **the wait's
/// re-run of a held close is not a new request**: the window goes saying the road of the request
/// that started the wait, not an unmarked one.
#[test]
fn the_waits_rerun_keeps_the_road_of_the_close_it_reruns() {
    let mut saving = Saving::open("close-road-rerun", &["等 wait.md"]);
    saving.press_save(0);
    arrives(
        &mut saving.application,
        1,
        foreign_close(
            bt_platform::close_road::CloseRoad::CloseMessage,
            bt_platform::close_road::CloseDelivery::SentFromAnotherThread,
            bt_platform::close_road::ClosePointer::Outside,
        ),
    );
    saving.application.window_event(WindowEvent::CloseRequested);
    assert!(saving.waits(), "the shut waits for the save");
    saving.application.event_loop.ledger.take();
    saving.serve(None);
    saving.turn();
    assert!(saving.leaving(1), "the save landed: the window goes");
    assert_eq!(
        close_lines(&saving.application),
        [
            "Folio: window closed — a close message; window=ordinary 1; road=close-message; \
          delivery=sent from another thread; foreground=no; pointer=outside; tabs=1; panes=2; \
          windows left=1"
        ]
    );
}

/// RED (mutation: `Runtime::note_close_arrival` keeping a held arrival over a new one) — **a held
/// close that was cancelled does not lend its road to the next request**: the next one says its
/// own.
#[test]
fn a_cancelled_close_does_not_lend_its_road_to_the_next() {
    let mut application = one_dirty_window("close-road-cancelled");
    arrives(
        &mut application,
        1,
        foreign_close(
            bt_platform::close_road::CloseRoad::CloseMessage,
            bt_platform::close_road::CloseDelivery::Posted,
            bt_platform::close_road::ClosePointer::Outside,
        ),
    );
    application.window_event(WindowEvent::CloseRequested);
    application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Cancel)
        .expect("the answer is spent");
    application
        .runtime()
        .request_window_close(bt_platform::close_road::OwnCloseRoad::CaptionButton)
        .expect("asked");
    application.window_event(WindowEvent::CloseRequested);
    application
        .runtime()
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");
    application.window_event(WindowEvent::Focused(true));
    let lines = close_lines(&application);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with(&format!(
            "{}the person closed it; window=ordinary 1; road=caption-button; ",
            closing_the_last_window_begins()
        )),
        "{lines:?}"
    );
}

/// RED (mutation: `FolioApp::close` taking the held arrival before
/// `the_summon_lets_the_run_end`) — **a close the summoned terminal held while its own question
/// was answered says the road of the request that started it (R7)**.
///
/// Not on macOS (CONVENTIONS H1 rule 2): the summoned terminal is asked only by a close that ends
/// the run, and there the application outlives its last window, so no close ends it and none is
/// held; that arm is `a_run_ends_with_its_last_visible_window`'s, pinned by
/// `only_a_mac_keeps_an_application_standing_with_no_window_left` in `main.rs`.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_close_the_summon_held_keeps_the_road_that_asked() {
    let path = host_spelling(r"C:\w\summoned.md");
    let mut buffer = buffer_saying(&path, "summoned.md", "one\n");
    let mut caret = preview_edit::EditCaret::default();
    let body = buffer.content().cloned().expect("the head landed");
    caret.place(&body, 4, false);
    assert!(buffer.edit_by_caret(&mut caret, |content, caret| {
        preview_edit::insert(content, caret, "typed by hand")
    }));
    let (summoned_tab, _) = tab_with_a_preview(2, vec![buffer]);
    let folio = the_close_switch_off(HeadlessFolio::with_tabs(
        "close-road-summon-held",
        vec![ringing_tab(1, 1)],
        0,
    ));
    let summoned = headless_window(
        &folio.app,
        HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![summoned_tab],
        0,
    );
    let mut application = HeadlessApplication::of(folio);
    application
        .folio
        .windows
        .insert(WindowId::from(2), summoned);
    application
        .folio
        .runtime(WindowId::from(2))
        .expect("the summoned terminal is open")
        .settle_seat_set_change()
        .expect("its tab takes its layout");
    application.runtime().app.quake.adopt(WindowId::from(2));
    arrives(
        &mut application,
        1,
        foreign_close(
            bt_platform::close_road::CloseRoad::CloseMessage,
            bt_platform::close_road::CloseDelivery::Posted,
            bt_platform::close_road::ClosePointer::Outside,
        ),
    );
    event_to(&mut application, 1, WindowEvent::CloseRequested);
    assert!(
        !is_leaving(&mut application, WindowId::from(1)),
        "the summoned terminal's question holds the close"
    );
    assert!(close_lines(&application).is_empty(), "nothing has closed");
    application
        .folio
        .runtime(WindowId::from(2))
        .expect("the summoned terminal is open")
        .answer_dirty_gate(restore::GateAnswer::Discard)
        .expect("the answer is spent");
    event_to(&mut application, 2, WindowEvent::Focused(true));
    assert!(
        is_leaving(&mut application, WindowId::from(1)),
        "the run ends"
    );
    let lines = close_lines(&application);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with(
            "Folio: last window closed — a close message; window=ordinary 1; road=close-message; "
        ),
        "{lines:?}"
    );
}

/// RED (mutation: `closed_facts` answering `ClosedWindow::Ordinary` for every window) — **a
/// close message to the hidden summoned terminal closes it alone, saying it was the summon, and
/// the run goes on (R4)**.
#[test]
fn a_close_message_to_the_hidden_summon_closes_it_alone_and_says_so() {
    let mut application = two_open_windows("close-road-hidden-summon");
    application.runtime().app.quake.adopt(WindowId::from(2));
    arrives(
        &mut application,
        2,
        foreign_close(
            bt_platform::close_road::CloseRoad::CloseMessage,
            bt_platform::close_road::CloseDelivery::Posted,
            bt_platform::close_road::ClosePointer::Outside,
        ),
    );
    event_to(&mut application, 2, WindowEvent::CloseRequested);
    assert_eq!(
        close_lines(&application),
        [
            "Folio: window closed — a close message; window=summon 2; road=close-message; \
          delivery=posted; foreground=no; pointer=outside; tabs=1; panes=1; windows left=1"
        ]
    );
    assert!(is_leaving(&mut application, WindowId::from(2)));
    assert!(
        !is_leaving(&mut application, WindowId::from(1)),
        "the run goes on"
    );
}

/// RED (mutation: drop the spend from the showing summon's arm) — **the showing summoned
/// terminal's `×` is a hide: it spends the witness's record of the request and says nothing**,
/// so the next close of that window reads its own.
#[test]
fn the_showing_summons_close_spends_its_record_and_says_nothing() {
    let mut application = two_open_windows("close-road-showing-summon");
    {
        let runtime = application.runtime();
        runtime.app.quake.adopt(WindowId::from(2));
        runtime.app.quake.shown_over(None);
    }
    arrives(
        &mut application,
        2,
        foreign_close(
            bt_platform::close_road::CloseRoad::SystemClose(
                bt_platform::close_road::SystemCloseFrom::Pointer,
            ),
            bt_platform::close_road::CloseDelivery::SentHere,
            bt_platform::close_road::ClosePointer::OnCloseButton,
        ),
    );
    event_to(&mut application, 2, WindowEvent::CloseRequested);
    assert!(
        close_lines(&application).is_empty(),
        "a hide is not a close"
    );
    assert!(!is_leaving(&mut application, WindowId::from(2)));
    assert!(
        application.runtime().app.quake.take_press(),
        "the × set the chord's own bit"
    );
    assert!(
        application
            .folio
            .runtime(WindowId::from(2))
            .expect("the summoned terminal is open")
            .window
            .window
            .closes
            .borrow()
            .is_empty(),
        "the witness's record is spent"
    );
}

/// RED (mutation: `note_close_arrival` mapping every point in the window to `Window`) — **the
/// pointer is named by the window's own chrome**: on the caption `×` it is the close button, on
/// another part of the chrome it is the chrome, on a pane it is the window, and off the window it
/// is outside.
#[test]
fn the_pointer_at_a_close_is_named_by_the_windows_chrome() {
    let mut folio = HeadlessFolio::with_tabs("close-road-pointer", vec![ringing_tab(1, 1)], 0);
    let mut runtime = folio.runtime();
    let on_close = chrome_point(&mut runtime, |target| {
        target == crate::seats::ChromeTarget::CloseWindow
    });
    let on_chrome = chrome_point(&mut runtime, |target| {
        target != crate::seats::ChromeTarget::CloseWindow
    });
    let on_pane = PhysicalPosition::new(600.0, 500.0);
    assert_eq!(
        runtime.chrome_target_at(on_pane),
        None,
        "a pane, not chrome"
    );
    let at = |position: PhysicalPosition<f64>| bt_platform::close_road::ClosePointer::InWindow {
        x: position.x as i32,
        y: position.y as i32,
    };
    for (pointer, named) in [
        (
            at(on_close),
            crate::exit_diagnostics::PointerAtClose::CloseButton,
        ),
        (
            at(on_chrome),
            crate::exit_diagnostics::PointerAtClose::Chrome,
        ),
        (at(on_pane), crate::exit_diagnostics::PointerAtClose::Window),
        (
            bt_platform::close_road::ClosePointer::OnCloseButton,
            crate::exit_diagnostics::PointerAtClose::CloseButton,
        ),
        (
            bt_platform::close_road::ClosePointer::Outside,
            crate::exit_diagnostics::PointerAtClose::Outside,
        ),
        (
            bt_platform::close_road::ClosePointer::Unread,
            crate::exit_diagnostics::PointerAtClose::Unread,
        ),
    ] {
        runtime
            .window
            .window
            .closes
            .borrow_mut()
            .push_back(foreign_close(
                bt_platform::close_road::CloseRoad::CloseMessage,
                bt_platform::close_road::CloseDelivery::Posted,
                pointer,
            ));
        runtime.note_close_arrival();
        assert_eq!(
            runtime.window.close_asked.map(|asked| asked.pointer),
            Some(named),
            "{pointer:?}"
        );
    }
}

/// RED (mutation: drop `gone.window.unwatch_closes()` from `FolioApp::reap_leaving_windows`) —
/// **a closed window leaves the close witness's book when it is reaped** (review P2-3): the
/// witness forgets it, once, and the window is gone from the registry.
#[test]
fn a_reaped_window_leaves_the_close_witness() {
    let mut application = two_open_windows("close-road-reaped");
    event_to(&mut application, 2, WindowEvent::CloseRequested);
    assert!(is_leaving(&mut application, WindowId::from(2)));
    application.event_loop.ledger.take();
    let after =
        Instant::now() + crate::quit::PAGE_TEARDOWN_DEADLINE + std::time::Duration::from_secs(1);
    application
        .folio
        .reap_leaving_windows(&application.event_loop, after)
        .expect("the reap takes its turn");
    assert!(
        !application.folio.windows.contains(WindowId::from(2)),
        "reaped"
    );
    assert_eq!(
        application
            .event_loop
            .ledger
            .take()
            .into_iter()
            .filter(|effect| *effect == WindowEffect::ClosesUnwatched)
            .count(),
        1,
        "the witness forgets the reaped window, once"
    );
}

/// RED (mutation: drop the `say_window_closed` call from `FolioApp::transfer_tab`) — **a window
/// emptied by its last tab moving out says so on its close line** (R4, row 14; review P2-4), with
/// what it holds as it shuts, after the move took its tab (`tabs=0; panes=0`; re-review R-N4),
/// and the window the run goes on with.
#[test]
fn a_window_whose_last_tab_moved_out_says_so() {
    let mut application = two_open_windows("close-road-moved-out");
    let tab = application
        .folio
        .windows
        .get_mut(WindowId::from(2))
        .map(|window| window.tabs[0].id)
        .expect("window 2 holds a tab");
    let moved = application
        .folio
        .transfer_tab(tab, WindowId::from(1))
        .expect("the move is answered");
    assert!(
        matches!(moved, crate::TransferOutcome::Moved(_)),
        "the tab moved"
    );
    assert_eq!(
        close_lines(&application),
        [
            "Folio: window closed — the last tab moved to another window; window=ordinary 2; \
          road=tab-moved-out; delivery=unread; foreground=unread; pointer=unread; tabs=0; \
          panes=0; windows left=1"
        ]
    );
}

/// RED (mutation: `end_capture` reading the tab in front through the facade again, `Some(self.id)`
/// — a panic) — **a refused tear-out shuts the window it opened, which nothing arrived in, without
/// a fault, and the close witness forgets it** (re-review R-N2). `FolioApp::settle_tear_out`
/// empties that window (`abandon_a_window_nothing_arrived_in`) and shuts it through
/// `close_window`, the road the tabless crash also sat on. The refusal here is the tab gone before
/// the settle (`TransferRefusal::NoSuchTab`): `PageKept` needs a live page's handover refused,
/// which no headless window holds, and every refusal takes the same road after `transfer_tab`.
#[test]
fn a_refused_tear_out_shuts_its_empty_window_and_the_witness_forgets_it() {
    let mut application = two_open_windows("close-road-refused-tear-out");
    application
        .folio
        .settle_tear_out(
            crate::TearOut {
                tab: crate::TabId(99),
                from: WindowId::from(1),
                promoted: false,
                at: None,
            },
            WindowId::from(2),
        )
        .expect("the refusal is settled");
    assert!(
        !application.folio.windows.contains(WindowId::from(2)),
        "the window nothing arrived in is gone"
    );
    assert_eq!(
        application
            .event_loop
            .ledger
            .take()
            .into_iter()
            .filter(|effect| *effect == WindowEffect::ClosesUnwatched)
            .count(),
        1,
        "the witness forgets it, once"
    );
}
