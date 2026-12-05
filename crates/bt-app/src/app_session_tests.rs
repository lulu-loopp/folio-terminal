//! **The crate root: a pane's session and the child it shows** (C1, T-05-SESSION-REGISTRY) — the
//! application half of the note's acceptance cases (`docs/plans/design/
//! session-identity-2026-12-03.md` §5): the roads that bear, land, move and end a terminal pane,
//! asked what the registry (`bt_workbench::session`, whose own tests hold the state machine's
//! half) answers about it afterwards. Written in the crate root's scope (`use super::*`), with
//! their shared fixtures from [`crate::test_support`].

use super::*;
use crate::test_support::{
    BOTH_NOTIFICATION_ROWS_ON, ReapedPane, admit_fixture, admit_session, cross_metrics,
    cross_solve, cross_tab, fixture_registry, leaf_saying, on_a_screen, tab_holding,
};
use bt_workbench::session::{AttentionCap, ChildPhase, ChildPurpose};

/// One Claude Code hook line, spoken with `capability`.
fn line(capability: AttentionCap, event: &str) -> attention_wire::Message {
    attention_wire::Message {
        capability: capability.to_string(),
        family: attention_map::CLAUDE_CODE.to_owned(),
        event: event.to_owned(),
        id: None,
        text: None,
        resume: None,
        another_client: false,
        ended: None,
        command: None,
        sent: None,
    }
}

/// The decision a birth below lands: the default profile, as asked, nowhere in particular.
fn decision() -> BirthDecision {
    BirthDecision {
        started: Started::AsAsked,
        spawn_profile: profiles::fallback_profile_id().to_owned(),
        spawn_place: None,
        at_shell_home: false,
        named: false,
        program: Some(PathBuf::from("壳 shell")),
        program_kind: profiles::ShellProgram::Native,
        unless_gone: None,
    }
}

/// A real, quiet shell asked of `bt-pty-birth` through the test-shell door, already answered. Its
/// hygiene goes to `kept`, to be dropped after the pane.
fn a_quiet_birth(kept: mpsc::Sender<bt_pty::test_shell::Hygiene>) -> pty_door::ShellBirth {
    let (said, heard) = mpsc::sync_channel(8);
    let wake: bt_pty::OutputWake = Arc::new(move || {
        let _ = said.try_send(());
    });
    let shell = pty_door::request(
        move |_| {
            crate::test_support::a_quiet_shell(bt_pty::PtySize::cells(
                std::num::NonZeroU16::new(80).expect("nonzero"),
                std::num::NonZeroU16::new(24).expect("nonzero"),
            ))
            .map(|(session, hygiene)| {
                let _ = kept.send(hygiene);
                session
            })
        },
        wake,
    )
    .expect("the birth worker starts");
    while !shell.answered() {
        crate::lane::receive(&heard, "the birth's wake");
    }
    shell
}

/// The attention pass of one window over `tabs`, the user elsewhere: what `registry` resolves
/// `lines` to, delivered.
fn deliver(
    tabs: &mut [TabState],
    registry: &mut SessionRegistry,
    lines: Vec<attention_wire::Message>,
) {
    let arrivals = resolve_attention(registry, lines);
    deliver_arrived(tabs, registry, &arrivals);
}

/// Arrivals already resolved, delivered to `tabs` with the user elsewhere.
fn deliver_arrived(
    tabs: &mut [TabState],
    registry: &mut SessionRegistry,
    arrivals: &[AttentionArrival],
) {
    deliver_attention(
        tabs,
        registry,
        usize::MAX,
        on_a_screen(false),
        BOTH_NOTIFICATION_ROWS_ON,
        &mut attention::Places::default(),
        arrivals,
        &attention_map::installed_rows(attention_map::ROWS, attention_map::CLAUDE_CODE, |_| true),
        Instant::now(),
        None,
        &mut Vec::new(),
    );
}

/// What the ledger of the child the pane in `seat` of `tab` shows holds — `Idle` for a pane that
/// shows no child, which holds no ledger.
fn state_of(tab: &TabState, registry: &SessionRegistry, seat: SeatId) -> attention::State {
    tab.sessions[&seat]
        .child_attention(registry)
        .map_or(attention::State::Idle, |attention| {
            attention.held_ledger().state()
        })
}

/// RED (T-05-SESSION-REGISTRY, the note's invariant I1) — **a moved pane keeps its session, its
/// incarnation and its capability**: torn out of its tab into a tab of its own, and that tab carried
/// into another window, the pane is the same session showing the same child, its hooks' lines
/// reach it where it stands now, and no road on the way ended it.
///
/// MUTATION: end the session of a pane `moving` names in `end_leaves_of` (drop the `!moves` guard
/// on `registry.end`), or give a moved pane a fresh session, and the registry's answer about the
/// pane's capability goes; route an arrival by the seat it was sent from and the torn pane misses
/// it.
#[test]
fn a_moved_pane_keeps_its_session_its_incarnation_and_its_capability() {
    // Within a window: the pane torn into a tab of its own.
    let mut registry = fixture_registry();
    let mut source = cross_tab(1, &["A", "B"]);
    let leaving = source.seats.terminals()[1];
    let pane = source.sessions.get_mut(&leaving).expect("B");
    let capability = admit_fixture(&mut registry, pane);
    let before = pane.child_key();
    let mut torn = tear_pane_into_tab(
        &mut source,
        &cross_metrics(),
        leaving,
        TabId(9),
        Instant::now(),
        Motion::Full,
        cross_solve,
    )
    .expect("a terminal pane may become a tab");
    // The cross-window road's own ending step, with the pane as its cargo: nothing ends.
    end_leaves_of(
        [(1, &mut torn)],
        &mut registry,
        None,
        Some(&DragSource::Tab(TabId(9))),
        |_| attention::Reach::Flash,
        &mut attention::Places::default(),
        Instant::now(),
        None,
    );
    let arrived = torn.seats.terminals()[0];
    assert_eq!(
        torn.sessions[&arrived].child_key(),
        before,
        "the same child"
    );
    assert!(registry.is_live(before.session), "and the session goes on");
    let mut tabs = [source, torn];
    deliver(
        &mut tabs,
        &mut registry,
        vec![line(capability, "PermissionRequest")],
    );
    assert_eq!(
        state_of(&tabs[1], &registry, arrived),
        attention::State::Requested(1),
        "its hooks reach it where it stands now"
    );

    // Across windows: a tab carried by `FolioApp::transfer_tab` keeps its panes' sessions, which
    // are the application's and not the window's.
    let folio = crate::headless::HeadlessFolio::with_tabs(
        "session-moved",
        vec![cross_tab(1, &["A"]), cross_tab(3, &["B"])],
        0,
    );
    let second = crate::headless::headless_window(
        &folio.app,
        crate::headless::HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![cross_tab(2, &["C"])],
        0,
    );
    let mut application = crate::headless::HeadlessApplication::of(folio);
    let into = WindowId::from(2);
    application.folio.windows.insert(into, second);
    let (capability, before) = {
        let runtime = application.runtime();
        let tab = runtime
            .window
            .tabs
            .iter_mut()
            .find(|tab| tab.id == TabId(3))
            .expect("tab 3");
        let pane = tab.sessions.values_mut().next().expect("B");
        (
            admit_fixture(&mut runtime.app.session_registry, pane),
            pane.child_key(),
        )
    };
    application
        .folio
        .transfer_tab(TabId(3), into)
        .expect("the move is answered");
    let runtime = application.folio.runtime(into).expect("window 2 is open");
    let tab = runtime
        .window
        .tabs
        .iter()
        .find(|tab| tab.id == TabId(3))
        .expect("the tab stands in window 2");
    let pane = tab.sessions.values().next().expect("B");
    assert_eq!(pane.child_key(), before, "the same session and child");
    let found = runtime
        .app
        .session_registry
        .by_attention(capability)
        .expect("its capability still names it");
    assert_eq!(
        (found.session, Some(found.incarnation), found.phase),
        (before.session, before.incarnation, ChildPhase::Current)
    );
}

/// RED (T-05-SESSION-REGISTRY, the note's cases 4 and 5, application half) — **a restarted or
/// handed-back shell answers nothing to its predecessor's capability**: the successor is a new
/// child of the same session, reserved with its own capability; while it is born the predecessor
/// still answers and the successor's early lines wait; once it lands, the predecessor's capability
/// names nothing, the successor's names the pane, and the early lines are handed back in order.
///
/// MUTATION: reuse the predecessor's capability for the successor, or
/// skip `commit_child` in `land_shell_birth`, and the predecessor's line still resolves after the
/// landing; deliver a reserved child's line at once instead of parking it and the replay is empty.
#[test]
fn a_restarted_shell_answers_nothing_to_its_predecessors_capability() {
    for purpose in [ChildPurpose::Spawn, ChildPurpose::HandBack] {
        let (kept, hygiene) = mpsc::channel();
        let mut registry = fixture_registry();
        let mut pane = ReapedPane(leaf_saying("前一个 predecessor"));
        let before = admit_fixture(&mut registry, &mut pane);
        // Borne as `Runtime::bear_successor` bears it: the same session's next child.
        let token = registry
            .reserve_child(
                pane.identity,
                purpose,
                crate::tool_credential::mint_child_credentials(None).fresh,
                bt_workbench::session::ChildProgram::Shell,
                None,
            )
            .expect("a running session takes its next child");
        let after = registry
            .attention_of(&token)
            .expect("the reserved child has its own capability");
        assert_ne!(after, before, "{purpose:?}: never the predecessor's");
        let mut successor = leaf_saying("");
        successor.identity = pane.identity;
        successor.child = PaneChild::Reserved(token);
        successor
            .session
            .await_shell(a_quiet_birth(kept), decision(), &LeafSeed::default());
        pane.await_successor(Box::new(successor));

        let early = line(after, "UserPromptSubmit");
        let while_borne = resolve_attention(
            &mut registry,
            vec![line(before, "PostToolUse"), early.clone()],
        );
        assert_eq!(
            while_borne
                .iter()
                .map(|arrival| arrival.message.event.as_str())
                .collect::<Vec<_>>(),
            ["PostToolUse"],
            "{purpose:?}: the predecessor answers while its successor is born, whose line waits"
        );

        let SuccessorLanding::Landed(landed, replay) =
            runtime::panes::land_successor(&mut pane, &mut registry, |line| {
                panic!("nothing is said: {line}")
            })
            .expect("the landing")
        else {
            panic!("{purpose:?}: the successor's shell was born");
        };
        let landed = ReapedPane(*landed);
        assert_eq!(
            replay,
            [early],
            "{purpose:?}: the early line, handed back once"
        );
        assert!(
            resolve_attention(&mut registry, vec![line(before, "Stop")]).is_empty(),
            "{purpose:?}: the predecessor's capability names nothing now"
        );
        let now = resolve_attention(&mut registry, vec![line(after, "Stop")]);
        assert_eq!(
            now.iter()
                .map(|arrival| (arrival.session, Some(arrival.incarnation)))
                .collect::<Vec<_>>(),
            [(landed.identity, landed.child.incarnation())],
            "{purpose:?}: the successor's names the landed pane"
        );
        assert!(landed.child.incarnation() > pane.child.incarnation());
        drop((landed, pane));
        drop(hygiene);
    }
}

/// RED (T-05-SESSION-REGISTRY, the note's case 2, application half) — **a pane closed while its
/// shell is born ends its session, and the late landing installs nothing**: the ending step every
/// closing road takes ends the session, so the reservation the pane held is stale; the shell that
/// answers afterwards is retired through the door and the landing says why.
///
/// MUTATION: drop `registry.end` from `end_leaves_of` and the landing commits the child of a
/// closed pane; install the shell before the commit in `land_shell_birth` and the pane holds it.
#[test]
fn a_pane_closed_before_its_shell_lands_installs_nothing() {
    let (kept, hygiene) = mpsc::channel();
    let mut registry = fixture_registry();
    let mut tab = tab_holding(leaf_saying(""));
    let seat = tab.seats.terminals()[0];
    let pane = tab.sessions.get_mut(&seat).expect("the pane");
    admit_session(&mut registry, pane);
    let session = pane.identity;
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            crate::tool_credential::mint_child_credentials(None).fresh,
            bt_workbench::session::ChildProgram::Shell,
            None,
        )
        .expect("a new session takes its first child");
    let capability = registry.attention_of(&token).expect("reserved");
    pane.child = PaneChild::Reserved(token);
    pane.session
        .await_shell(a_quiet_birth(kept), decision(), &LeafSeed::default());

    end_leaves_of(
        [(0, &mut tab)],
        &mut registry,
        Some(seat),
        None,
        |_| attention::Reach::Flash,
        &mut attention::Places::default(),
        Instant::now(),
        None,
    );
    assert!(!registry.is_live(session), "the close ended the session");
    assert!(registry.by_attention(capability).is_none());

    let mut pane = ReapedPane(tab.sessions.remove(&seat).expect("the pane"));
    let landed = runtime::panes::land_shell_birth(&mut pane, &mut registry, |_| {})
        .expect("a stale landing is not this window's error");
    assert!(
        landed.refusal.is_some(),
        "the landing says it installed nothing"
    );
    assert!(
        pane.session.shell_life().pty().is_none(),
        "and installed nothing"
    );
    assert!(landed.replay.is_empty());
    drop(pane);
    drop(hygiene);
}

/// RED (T-05-SESSION-REGISTRY, the note's §3.3) — **a line from a session that has ended is
/// refused, and never routed to the pane now standing in its place**: a pane closed and another
/// opened in the same seat of the same tab, the old capability resolves to nothing; and an arrival
/// naming the old child, were one made, finds no pane, because a pane is found by the child it
/// shows and not by its seat.
///
/// MUTATION: look an arrival's pane up by tab and seat in `deliver_attention`, or let
/// `by_attention` answer an ended session's child, and the new pane rings.
#[test]
fn an_ended_sessions_line_never_reaches_the_pane_in_its_place() {
    let mut registry = fixture_registry();
    let mut tab = tab_holding(leaf_saying("旧 old"));
    let seat = tab.seats.terminals()[0];
    let pane = tab.sessions.get_mut(&seat).expect("the pane");
    let gone = admit_fixture(&mut registry, pane);
    let old = pane.child_key();
    end_leaves_of(
        [(0, &mut tab)],
        &mut registry,
        Some(seat),
        None,
        |_| attention::Reach::Flash,
        &mut attention::Places::default(),
        Instant::now(),
        None,
    );
    // Another pane, in the same seat.
    let mut next = leaf_saying("新 new");
    let _ = admit_fixture(&mut registry, &mut next);
    tab.sessions.insert(seat, next);

    assert!(
        resolve_attention(&mut registry, vec![line(gone, "PermissionRequest")]).is_empty(),
        "the ended session's capability names nothing"
    );
    let mut tabs = [tab];
    deliver_arrived(
        &mut tabs,
        &mut registry,
        &[AttentionArrival {
            session: old.session,
            incarnation: old.incarnation.expect("the old child"),
            message: line(gone, "PermissionRequest"),
            program: bt_workbench::session::ChildProgram::Shell,
            owner: attention::WaitOwner::Pane,
            recorded: false,
        }],
    );
    assert_eq!(
        state_of(&tabs[0], &registry, seat),
        attention::State::Idle,
        "the pane in its place is not rung"
    );
}

// ---------------------------------------------------------------------------
// A3d: a saved pane's session, read back (the note's §2.5, §5 case 11)
// ---------------------------------------------------------------------------

/// A saved one-pane tab of PowerShell whose pane was written with `session`.
fn saved_with_session(session: Option<bt_workbench::session::SessionId>) -> TabV1 {
    let mut tab = crate::test_support::saved_tab("pwsh", r"C:\work", None, false);
    if let LayoutNodeV1::Leaf(LeafNodeV1::Term(leaf)) = &mut tab.root {
        leaf.session = session.map(|session| session.to_string());
    }
    tab
}

/// The one terminal seed a revived one-pane tab is made of, as a launch revives it.
fn revived(tab: &TabV1) -> LeafSeed {
    let (seats, _, leaves, _, _) = revive_plan(tab);
    leaves
        .get(&seats.identity())
        .cloned()
        .expect("the saved pane comes back as a terminal")
}

/// The session id the layout writes for the one pane of `tab` at the next save.
fn written_session(tab: &TabState, registry: &SessionRegistry) -> Option<String> {
    tab.term_leaf(registry, tab.seats.terminals()[0], false)
        .session
}

/// RED (A3d; the note's §2.5) — **a saved pane is its saved session again**: an id this process
/// never issued is read back off the file, readmitted by the registry, and is the session the
/// pane is and the layout writes. A pane saved without one is a new session.
///
/// MUTATION: build every pane `New` from fresh bits (ignore `saved_session` in
/// `readmitted_session`) and the pane is a session the file never named.
#[test]
fn a_saved_pane_never_issued_in_this_run_is_its_saved_session_again() {
    let mut registry = fixture_registry();
    let saved = bt_workbench::session::SessionId::parse("5ea55ed0000000000000000000000a3d")
        .expect("thirty-two hex digits");
    let seed = revived(&saved_with_session(Some(saved)));
    assert_eq!(seed.saved_session, Some(saved), "the reader keeps the id");
    let pane = crate::test_support::born_without_a_shell(&mut registry, &seed);
    assert_eq!(pane.identity, saved, "the pane is the saved session");
    assert!(registry.is_live(saved), "readmitted, live");
    let tab = tab_holding(pane);
    assert_eq!(
        written_session(&tab, &registry),
        Some(saved.to_string()),
        "and the next save writes it again"
    );

    let unnamed = revived(&saved_with_session(None));
    assert_eq!(unnamed.saved_session, None);
    let fresh = crate::test_support::born_without_a_shell(&mut registry, &unnamed);
    assert_ne!(fresh.identity, saved, "a pane saved without one is new");
}

/// RED (A3d; §5 case 11, the window's half) — **a same-boot restore after retirement remints**:
/// a pane's session ends, and its window is restored from the session file in the same process.
/// The id is a tombstone, so the restored pane is a new session — replaced in one step, said once
/// in `diagnostics.log` naming neither id in full, and written at the next save.
///
/// MUTATION: let `Registry::restore` answer `Kept` for a tombstone and the ended session's id
/// comes back to life in the restored pane.
#[test]
fn a_pane_restored_after_its_session_ended_is_reminted_and_written_anew() {
    let mut registry = fixture_registry();
    let first = crate::test_support::born_without_a_shell(
        &mut registry,
        &revived(&saved_with_session(None)),
    );
    let ended = first.identity;
    let mut tab = tab_holding(first);
    let written = written_session(&tab, &registry).expect("a pane's id is written");
    end_leaves_of(
        [(0, &mut tab)],
        &mut registry,
        None,
        None,
        |_| attention::Reach::Nothing,
        &mut attention::Places::default(),
        Instant::now(),
        None,
    );
    assert!(!registry.is_live(ended), "the fixture's own precondition");

    let seed = revived(&saved_with_session(
        bt_workbench::session::SessionId::parse(&written),
    ));
    let restored = crate::test_support::born_without_a_shell(&mut registry, &seed);
    assert_ne!(
        restored.identity, ended,
        "an ended session is not issued again"
    );
    assert!(registry.is_live(restored.identity), "the new one is live");
    assert!(!registry.is_live(ended), "and the old one stays ended");
    let line = reminted_line(ended, restored.identity);
    let (from, to) = (ended.to_string(), restored.identity.to_string());
    assert!(
        line.contains(&from[..8]) && line.contains(&to[..8]),
        "the line says which: {line}"
    );
    assert!(
        !line.contains(&from) && !line.contains(&to),
        "and names neither in full: {line}"
    );
    let restored_tab = tab_holding(restored);
    assert_eq!(
        written_session(&restored_tab, &registry),
        Some(to),
        "the next save writes the new id"
    );
}

/// RED (A3d; the note's §2.5) — **a restored id that is live in another pane is replaced, never
/// installed beside it**: one document restored twice, or a data directory copied, brings the
/// same id back while the first pane stands. The second pane is a session of its own; the first
/// is untouched, and its child still answers.
///
/// MUTATION: let `Registry::restore` answer `Kept` for a live id (the report's plant 3) and the
/// second pane takes the first one's session.
#[test]
fn a_restored_id_live_in_another_pane_is_replaced_and_the_live_one_stands() {
    let mut registry = fixture_registry();
    let mut live = leaf_saying("已在 live");
    let capability = admit_fixture(&mut registry, &mut live);
    let id = live.identity;
    let seed = revived(&saved_with_session(Some(id)));
    let second = crate::test_support::born_without_a_shell(&mut registry, &seed);
    assert_ne!(second.identity, id, "the collision is reminted");
    assert!(registry.is_live(id) && registry.is_live(second.identity));
    let resolved = registry
        .by_attention(capability)
        .expect("the live pane's child still answers");
    assert_eq!(
        (resolved.session, resolved.phase),
        (id, ChildPhase::Current),
        "the first pane keeps its session and its child"
    );
}

/// The session id each terminal pane of `document`'s first window is written under, in order.
fn first_window_sessions(document: &bt_persist::SessionV1) -> Vec<Option<String>> {
    fn leaves(node: &LayoutNodeV1, into: &mut Vec<Option<String>>) {
        match node {
            LayoutNodeV1::Split(split) => {
                for child in &split.children {
                    leaves(child, into);
                }
            }
            LayoutNodeV1::Leaf(LeafNodeV1::Term(leaf)) => into.push(leaf.session.clone()),
            LayoutNodeV1::Leaf(_) => {}
        }
    }
    let mut sessions = Vec::new();
    for tab in &document.windows[0].tabs {
        leaves(&tab.root, &mut sessions);
    }
    sessions
}

/// RED (A3d; review T-05-05C item 3) — **the first window's document names the id its pane was
/// reminted to, and a write is owed at once**: the launch seeds the first window's paragraph with
/// the file's own, and a pane revived from it whose saved session this run had already issued is
/// reminted as it is built. Dressing the window — the step both doors that open one take — takes
/// its picture from the panes it holds, so the assembled document names the new id and the store
/// owes the disk a write, with no resize or other edit to prompt one.
///
/// MUTATION: take `mark_session_dirty` out of `dress_new_window` (the first window keeps the
/// file's paragraph; the report's plant 8) and the document still names the duplicate id, with no
/// write owed.
#[test]
fn a_first_window_built_over_a_reminted_id_writes_the_new_one_at_once() {
    let mut folio = crate::headless::HeadlessFolio::with_tabs(
        "first-window-remint",
        vec![tab_holding(leaf_saying("PS> "))],
        0,
    );
    let seat = folio.window.tabs[0].seats.terminals()[0];
    let issued = folio.window.tabs[0].sessions[&seat].identity;
    // The file this window was built from names, for its one pane, an id this run has already
    // issued: the paragraph the launch seeds the document with.
    let opening = folio.runtime().window_snapshot();
    assert_eq!(
        first_window_sessions(&bt_persist::SessionV1 {
            windows: vec![opening.clone()],
            ..bt_persist::SessionV1::default()
        }),
        [Some(issued.to_string())],
        "the fixture's own precondition: the file names the issued id"
    );
    let seed = revived(&saved_with_session(Some(issued)));
    let reminted =
        crate::test_support::born_without_a_shell(&mut folio.app.session_registry, &seed);
    let to = reminted.identity;
    assert_ne!(
        to, issued,
        "the fixture's own precondition: the pane is reminted"
    );
    *folio.window.tabs[0]
        .sessions
        .get_mut(&seat)
        .expect("the window's one pane") = reminted;
    let id = folio.window.window.id();
    folio.app.window_pictures = vec![(id, opening)];
    let launched = folio.app.session_document();
    assert_eq!(
        first_window_sessions(&launched),
        [Some(issued.to_string())],
        "the fixture's own precondition: as launched, the document is the file's"
    );
    folio
        .app
        .session_store
        .record(launched, std::time::Instant::now());
    folio.app.session_store.flush();
    assert_eq!(
        folio.app.session_store.deadline(),
        None,
        "the fixture's own precondition: the store owes nothing"
    );
    folio
        .runtime()
        .dress_new_window()
        .expect("the window is dressed");
    assert_eq!(
        first_window_sessions(&folio.app.session_document()),
        [Some(to.to_string())],
        "the document names the id the pane holds"
    );
    assert!(
        folio.app.session_store.deadline().is_some(),
        "and the store owes the disk a write"
    );
}
