//! **The seven runtime pins of a pane's shell life** — the ownership contract's (b)2, (c)2 and (c)3
//! (`docs/plans/design/ownership-contract-2026-10-11.md`; ticket O-4b, ruling D13).
//!
//! The census pins in `bt-source` prove who may move a [`ShellLife`]'s phase; these prove what a
//! move does: each transition takes exactly the edges its doc names, the reaper takes them where
//! today's behaviour takes them, and a *Restart shell* replaces the pane's whole record from any
//! phase. Fixtures enter a phase through the product's own transitions (D17), with fake shells
//! (`PtySession::fake_exited`) and births the worker answers with one.

use crate::headless::HeadlessFolio;
use crate::lane::Hold;
use crate::test_support::{self, leaf_saying, tab_holding};
use crate::{
    BirthDeathFallback, BirthDecision, BirthWait, LeafSeed, PaneBirth, Phase, ShellLanding,
    ShellLife, Started, TerminalPane, pty_door,
};
use bt_pty::PtySession;
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The nine phases, Deciding and Bearing told apart by what their birth waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Name {
    Shellless,
    Deciding,
    Bearing,
    Live,
    ExitDraining,
    Exited,
    FallingBack,
    Kept,
    Released,
}

const EVERY: [Name; 9] = [
    Name::Shellless,
    Name::Deciding,
    Name::Bearing,
    Name::Live,
    Name::ExitDraining,
    Name::Exited,
    Name::FallingBack,
    Name::Kept,
    Name::Released,
];

fn name_of(life: &ShellLife) -> Name {
    match &life.phase {
        Phase::Shellless => Name::Shellless,
        Phase::InBirth(PaneBirth {
            waiting: BirthWait::Shell(_),
            ..
        }) => Name::Bearing,
        Phase::InBirth(_) => Name::Deciding,
        Phase::Live(_) => Name::Live,
        Phase::ExitDraining { .. } => Name::ExitDraining,
        Phase::Exited { .. } => Name::Exited,
        Phase::FallingBack(_) => Name::FallingBack,
        Phase::Kept => Name::Kept,
        Phase::Released => Name::Released,
    }
}

/// A shell that has exited, `age` after its start, having written `output`.
fn fake(age: Duration, output: &[u8], has_birth_fallback: bool) -> PtySession {
    PtySession::fake_exited(age, 23, output, has_birth_fallback)
}

fn waking() -> (bt_pty::OutputWake, mpsc::Receiver<()>) {
    let (said, heard) = mpsc::sync_channel(8);
    (
        Arc::new(move || {
            let _ = said.try_send(());
        }),
        heard,
    )
}

/// A shell asked of `bt-pty-birth`, whose worker answers with a fake shell once it has passed
/// `gate`: at once when the gate is not held, else at its release, or at the hold's cap, which
/// makes the release red (a call waited on the held birth).
fn asked(gate: Arc<Hold>) -> (pty_door::ShellBirth, mpsc::Receiver<()>) {
    let (wake, heard) = waking();
    let shell = pty_door::request(
        move |_| {
            gate.pass();
            Ok::<_, bt_pty::PtyError>(fake(
                Duration::from_secs(60),
                "第一 first".as_bytes(),
                false,
            ))
        },
        wake,
    )
    .expect("the birth worker starts");
    (shell, heard)
}

/// A shell asked of `bt-pty-birth` and already answered.
fn answered() -> pty_door::ShellBirth {
    let (shell, heard) = asked(Arc::new(Hold::default()));
    while !shell.answered() {
        crate::lane::receive(&heard, "the birth's wake");
    }
    shell
}

fn decision() -> BirthDecision {
    BirthDecision {
        started: Started::AsAsked,
        spawn_profile: crate::profiles::fallback_profile_id().to_owned(),
        spawn_place: None,
        at_shell_home: false,
        named: false,
        program: Some(PathBuf::from("壳 shell")),
        program_kind: crate::profiles::ShellProgram::Native,
        unless_gone: None,
    }
}

fn grid() -> crate::GridSize {
    crate::GridSize {
        columns: NonZeroU16::new(80).expect("nonzero"),
        rows: NonZeroU16::new(24).expect("nonzero"),
    }
}

fn landing(shell: pty_door::ShellBirth) -> ShellLanding {
    ShellLanding {
        shell,
        decision: decision(),
        born_grid: grid(),
        owed_physical: None,
    }
}

fn birth(waiting: BirthWait) -> PaneBirth {
    PaneBirth {
        seed: LeafSeed::default(),
        probe_input: None,
        typed: std::cell::RefCell::default(),
        waiting,
    }
}

fn pending(shell: pty_door::ShellBirth) -> BirthDeathFallback {
    BirthDeathFallback {
        landing: landing(shell),
        exit: crate::exit_diagnostics::ShellExit::unprobed(
            1,
            Some(23),
            Duration::from_millis(400),
            Some(PathBuf::from("壳 shell")),
            1,
            crate::exit_diagnostics::ShellExitDisposition::BirthDeathFellBack(
                bt_pty::LAST_RESORT_SHELL,
            ),
        ),
    }
}

/// A shell life in `name`, entered through the product's transitions.
fn life_in(name: Name) -> ShellLife {
    let mut life = ShellLife::shellless();
    let live = |life: &mut ShellLife| life.land(Some(fake(Duration::from_secs(60), b"", false)));
    match name {
        Name::Shellless => {}
        Name::Deciding => life.begin_birth(birth(BirthWait::Locale {
            purpose: bt_workbench::session::ChildPurpose::Spawn,
            approved: false,
        })),
        Name::Bearing => life.begin_birth(birth(BirthWait::Shell(landing(answered())))),
        Name::Live => live(&mut life),
        Name::ExitDraining => {
            live(&mut life);
            life.exit_draining(Duration::from_millis(400));
        }
        Name::Exited => {
            live(&mut life);
            assert!(life.exited(Duration::from_secs(60)));
        }
        Name::FallingBack => life.fall_back(pending(answered())),
        Name::Kept => life.keep_birth_death(),
        Name::Released => {
            live(&mut life);
            assert!(life.retire().is_some());
        }
    }
    assert_eq!(name_of(&life), name, "the fixture enters its phase");
    life
}

/// One transition, driven: what it answered (`true` when it handed something back or said a
/// line is owed).
type Drive = fn(&mut ShellLife) -> bool;

const TRANSITIONS: [(&str, Drive); 11] = [
    ("begin_birth", |life| {
        life.begin_birth(birth(BirthWait::Locale {
            purpose: bt_workbench::session::ChildPurpose::Spawn,
            approved: false,
        }));
        false
    }),
    ("take_birth", |life| life.take_birth().is_some()),
    ("land a shell", |life| {
        life.land(Some(fake(Duration::from_secs(60), b"", false)));
        false
    }),
    ("land none", |life| {
        life.land(None);
        false
    }),
    ("exit_draining", |life| {
        life.exit_draining(Duration::from_millis(400));
        false
    }),
    ("exited", |life| life.exited(Duration::from_secs(60))),
    ("release_dead_shell", |life| {
        life.release_dead_shell().is_some()
    }),
    ("fall_back", |life| {
        life.fall_back(pending(answered()));
        false
    }),
    ("take_fallback", |life| life.take_fallback().is_some()),
    ("keep_birth_death", |life| {
        life.keep_birth_death();
        false
    }),
    ("retire", |life| life.retire().is_some()),
];

/// The transitions that bring a payload into the pane. From a phase with a shell, a debug build
/// refuses them rather than drop the payload; a release build leaves the phase as it was.
const ENTRIES: [&str; 4] = ["begin_birth", "land a shell", "land none", "fall_back"];

/// The listed edges: (transition, from, to, answered). Every other pair but the refused
/// [`ENTRIES`] leaves the phase as it was and answers nothing.
const EDGES: [(&str, Name, Name, bool); 20] = [
    ("begin_birth", Name::Shellless, Name::Deciding, false),
    ("begin_birth", Name::Released, Name::Deciding, false),
    ("take_birth", Name::Deciding, Name::Shellless, true),
    ("take_birth", Name::Bearing, Name::Shellless, true),
    ("land a shell", Name::Shellless, Name::Live, false),
    ("land a shell", Name::Released, Name::Live, false),
    ("exit_draining", Name::Live, Name::ExitDraining, false),
    ("exited", Name::Live, Name::Exited, true),
    ("release_dead_shell", Name::Live, Name::Released, true),
    (
        "release_dead_shell",
        Name::ExitDraining,
        Name::Released,
        true,
    ),
    ("fall_back", Name::Shellless, Name::FallingBack, false),
    ("fall_back", Name::Released, Name::FallingBack, false),
    ("take_fallback", Name::FallingBack, Name::Released, true),
    ("keep_birth_death", Name::Shellless, Name::Kept, false),
    ("keep_birth_death", Name::Released, Name::Kept, false),
    ("retire", Name::Live, Name::Released, true),
    ("retire", Name::ExitDraining, Name::Released, true),
    ("retire", Name::Exited, Name::Released, true),
    // `exited` on an Exited shell: the line was said on the edge, so none is owed again.
    ("exited", Name::Exited, Name::Exited, false),
    ("land none", Name::Released, Name::Released, false),
];

/// What a phase answers: its pseudoconsole, its birth, its last-resort birth, its exit's age,
/// whether it keeps its tab, whether it has no shell.
fn reads(life: &ShellLife) -> [bool; 6] {
    [
        life.pty().is_some(),
        life.birth().is_some(),
        life.falling_back().is_some(),
        life.exit_age().is_some(),
        life.holds_its_tab(),
        life.has_no_shell(),
    ]
}

fn expected_reads(name: Name) -> [bool; 6] {
    match name {
        Name::Shellless | Name::Released => [false, false, false, false, false, true],
        Name::Deciding | Name::Bearing => [false, true, false, false, true, false],
        Name::Live => [true, false, false, false, false, false],
        Name::ExitDraining | Name::Exited => [true, false, false, true, false, false],
        Name::FallingBack => [false, false, true, false, true, false],
        Name::Kept => [false, false, false, false, true, false],
    }
}

/// RED (O-4b; the contract's (c)2) — **every life transition is one method and no other**: over
/// the nine phases, each transition takes exactly its listed edges, an entry transition is refused
/// (a debug build's panic) from a phase with a shell, and every other pair leaves the phase as it
/// was, answering nothing; each phase answers its reads; the owed size of a resize lands on the
/// pending landing of Bearing or FallingBack and nowhere else. Then the reaper, over a background
/// tab: an exit after the grace is Exited with its shell kept; a birth death whose reader still
/// holds bytes is ExitDraining and keeps its tab, and once drained (it had output) is Kept; a pane
/// in birth keeps the tab although it has no shell.
///
/// MUTATION: let `keep_birth_death` enter Kept from any phase — the table names it from Live;
/// skip the reaper's drained hold (drop `if !pty.output_is_drained() { .. }`) — the draining pane
/// is Kept on the first pass; drop `Phase::Kept` from `holds_its_tab` — the Kept row's reads
/// differ; drop the `debug_assert!` from `begin_birth`, `land` or `fall_back` — its call from
/// Live is not refused.
#[test]
fn every_life_transition_is_one_method_and_no_other() {
    test_support::on_the_window_thread();
    for from in EVERY {
        assert_eq!(
            reads(&life_in(from)),
            expected_reads(from),
            "{from:?} answers its reads"
        );
        for (transition, drive) in TRANSITIONS {
            let mut life = life_in(from);
            if ENTRIES.contains(&transition) && !matches!(from, Name::Shellless | Name::Released) {
                let refused =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drive(&mut life)));
                assert!(refused.is_err(), "`{transition}` from {from:?} is refused");
                continue;
            }
            let answer = drive(&mut life);
            let (to, answers) = EDGES
                .iter()
                .find(|(name, edge_from, _, _)| *name == transition && *edge_from == from)
                .map_or((from, false), |(_, _, to, answers)| (*to, *answers));
            assert_eq!(
                (name_of(&life), answer),
                (to, answers),
                "`{transition}` from {from:?}"
            );
        }
        let mut life = life_in(from);
        let physical = winit::dpi::PhysicalSize::new(777, 333);
        life.owe_landing_size(physical);
        assert_eq!(name_of(&life), from, "an owed size moves no phase");
        let owed = match &life.phase {
            Phase::InBirth(PaneBirth {
                waiting: BirthWait::Shell(landing),
                ..
            }) => landing.owed_physical,
            Phase::FallingBack(pending) => pending.landing.owed_physical,
            _ => None,
        };
        assert_eq!(
            owed.is_some(),
            matches!(from, Name::Bearing | Name::FallingBack),
            "{from:?} is owed the size only when a landing is pending"
        );
    }

    // The reaper, over a tab behind the one on screen, so no pane of it is closed as a pane.
    let mut tab = crate::test_support::cross_tab(2, &["终了 ended", "未尽 draining", "诞生 born"]);
    let seats = tab.seats.terminals();
    let (ended, draining, born) = (seats[0], seats[1], seats[2]);
    fn leaf(tab: &mut crate::TabState, seat: crate::SeatId) -> &mut TerminalPane {
        tab.sessions.get_mut(&seat).expect("the pane")
    }
    leaf(&mut tab, ended)
        .session
        .life_for_test()
        .land(Some(fake(Duration::from_secs(60), b"", true)));
    let unread = vec![b'x'; bt_pty::TERM_READ_QUANTUM.get() + 1];
    leaf(&mut tab, draining)
        .session
        .life_for_test()
        .land(Some(fake(Duration::from_millis(400), &unread, true)));
    leaf(&mut tab, born)
        .session
        .begin_shell_birth(birth(BirthWait::Locale {
            purpose: bt_workbench::session::ChildPurpose::Spawn,
            approved: false,
        }));
    let mut folio = HeadlessFolio::with_tabs(
        "life-reaper",
        vec![tab_holding(leaf_saying("在前 front")), tab],
        0,
    );
    let mut runtime = folio.runtime();
    let phases = |runtime: &crate::Runtime<'_, crate::headless::Headless>| {
        [ended, draining, born]
            .map(|seat| name_of(runtime.window.tabs[1].sessions[&seat].session.shell_life()))
    };
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper takes its turn");
    assert_eq!(
        phases(&runtime),
        [Name::Exited, Name::ExitDraining, Name::Deciding],
        "the first pass"
    );
    assert!(
        runtime.window.tabs[1].sessions[&ended]
            .session
            .shell_life()
            .pty()
            .is_some(),
        "an exited shell keeps its pseudoconsole"
    );
    let pane = &runtime.window.tabs[1].sessions[&draining];
    let pty = pane
        .session
        .shell_life()
        .pty()
        .expect("a draining shell keeps its pseudoconsole");
    while !pty.output_is_drained() {
        let _ = pty.read_output_slice();
    }
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper takes its second turn");
    assert_eq!(
        phases(&runtime),
        [Name::Exited, Name::Kept, Name::Deciding],
        "drained, a birth death that wrote something is kept with its face"
    );
    assert_eq!(runtime.window.tabs.len(), 2, "and the tab is not ended");
}

/// RED (O-4b; the contract's (c)2) — **an exited shell keeps its pseudoconsole until the tab ends**:
/// the reaper leaves an exit after the grace Exited, pass after pass, with its shell; the road that
/// ends the tab retires it (Released), and only then is it gone.
///
/// MUTATION: have `exited` enter Released and drop the shell — the second assertion is red.
#[test]
fn an_exited_shell_keeps_its_pty_until_the_tab_ends() {
    let mut tab = crate::test_support::cross_tab(2, &["终了 ended", "诞生 born"]);
    let seats = tab.seats.terminals();
    let (ended, born) = (seats[0], seats[1]);
    tab.sessions
        .get_mut(&ended)
        .expect("the pane")
        .session
        .life_for_test()
        .land(Some(fake(
            Duration::from_secs(60),
            "说过 said".as_bytes(),
            false,
        )));
    tab.sessions
        .get_mut(&born)
        .expect("the pane")
        .session
        .begin_shell_birth(birth(BirthWait::Locale {
            purpose: bt_workbench::session::ChildPurpose::Spawn,
            approved: false,
        }));
    let mut folio = HeadlessFolio::with_tabs(
        "life-exited",
        vec![tab_holding(leaf_saying("在前 front")), tab],
        0,
    );
    let mut runtime = folio.runtime();
    for pass in 0..3 {
        runtime
            .reap_exited_tabs(Instant::now())
            .expect("the reaper takes its turn");
        let life = &runtime.window.tabs[1].sessions[&ended].session.shell_life();
        assert_eq!(name_of(life), Name::Exited, "pass {pass}");
        assert!(life.pty().is_some(), "pass {pass}: the shell is kept");
    }
    runtime.window.tabs[1].retire_all_shells();
    let life = &runtime.window.tabs[1].sessions[&ended].session.shell_life();
    assert_eq!(name_of(life), Name::Released, "the tab's end retires it");
    assert!(life.pty().is_none());
}

/// RED (O-4b; the contract's (c)2, ruling D5) — **the exit line is said once across Exited,
/// FallingBack and Kept**: `exited` owes the line on the edge into Exited and never again, and
/// owes none in a phase the line was said for by another road (a birth death falling back or kept
/// says its own) or that has no shell.
///
/// MUTATION: answer `true` from Exited as well (`Phase::Exited { .. } => owed = true`) — the
/// second pass owes a second line.
#[test]
fn the_exit_line_is_said_once_across_exited_falling_back_and_kept() {
    test_support::on_the_window_thread();
    let mut life = life_in(Name::Live);
    let owed: Vec<bool> = (0..4)
        .map(|_| life.exited(Duration::from_secs(60)))
        .collect();
    assert_eq!(owed, [true, false, false, false], "said once on the edge");
    for name in [
        Name::FallingBack,
        Name::Kept,
        Name::Released,
        Name::Shellless,
    ] {
        let mut life = life_in(name);
        assert!(
            !life.exited(Duration::from_secs(60)),
            "{name:?} owes no ordinary exit line"
        );
        assert_eq!(name_of(&life), name);
    }
}

/// A pane in `name`, alone in the window's one tab.
fn window_with(tag: &str, name: Name) -> HeadlessFolio {
    let mut leaf = leaf_saying("旧壳 old shell");
    *leaf.session.life_for_test() = life_in(name);
    HeadlessFolio::with_tabs(tag, vec![tab_holding(leaf)], 0)
}

/// A replacement whose shell has answered: in birth for it (Bearing), what was typed held.
fn answered_successor() -> Box<crate::TerminalPane> {
    let mut next = leaf_saying("");
    next.session
        .await_shell(answered(), decision(), &LeafSeed::default());
    next.session
        .shell_life()
        .birth()
        .expect("in birth")
        .hold("dir 目录\r".as_bytes())
        .expect("held");
    Box::new(next)
}

/// **The pane's replacement, swapped for one whose shell has answered** ([`answered_successor`]),
/// standing for the child of the pane's session the restart reserved: the replacement the restart
/// asked for hands its reservation on, or — one still waiting for its rows, which reserves at
/// their landing — the session's next child is reserved now, as that landing would.
fn answered_in_place_of(registry: &mut crate::SessionRegistry, pane: &mut crate::TerminalPane) {
    let asked = pane
        .take_successor()
        .map(|mut asked| std::mem::take(&mut asked.child));
    let mut next = answered_successor();
    next.identity = pane.identity;
    next.child = match asked {
        Some(crate::PaneChild::Reserved(token)) => crate::PaneChild::Reserved(token),
        _ => crate::PaneChild::Reserved(
            registry
                .reserve_child(
                    pane.identity,
                    bt_workbench::session::ChildPurpose::Spawn,
                    crate::tool_credential::mint_child_credentials(None).fresh,
                    bt_workbench::session::ChildProgram::Shell,
                    None,
                )
                .expect("the pane's session takes its next child"),
        ),
    };
    pane.await_successor(next);
}

/// The pane in `seat` of the window's tab in view, and the application's registry beside it.
fn pane_and_registry<'r>(
    runtime: &'r mut crate::Runtime<'_, crate::headless::Headless>,
    seat: bt_layout::SeatId,
) -> (&'r mut crate::TerminalPane, &'r mut crate::SessionRegistry) {
    let active = runtime.window.active_tab;
    (
        runtime.window.tabs[active]
            .sessions
            .get_mut(&seat)
            .expect("the pane"),
        &mut runtime.app.session_registry,
    )
}

/// RED (O-4b; the contract's (c)3) — **a restart replaces the record from every phase**:
/// *Restart shell* is refused only while a restart is in flight, never by the phase — from each of
/// the nine it brings a replacement up beside the pane and leaves the pane's own phase as it was —
/// and a replacement whose shell answered lands over the pane in any phase, taking its place.
///
/// MUTATION: refuse the restart unless the pane has a shell (`if leaf.life.pty().is_none()`
/// beside `restart_in_flight`) — the shellless phases are refused.
#[test]
fn a_restart_replaces_the_record_from_every_phase() {
    for name in EVERY {
        let mut folio = window_with(&format!("life-restart-{name:?}"), name);
        let mut runtime = folio.runtime();
        let seat = runtime.seats.identity();
        runtime
            .restart_shell(seat)
            .expect("the restart is asked for");
        let pane = &runtime.sessions[&seat];
        assert!(
            pane.restart_in_flight(),
            "{name:?}: a restart is brought up"
        );
        assert_eq!(
            name_of(pane.session.shell_life()),
            name,
            "{name:?}: the pane stays as it was"
        );

        // Its landing, as `land_restart` takes it: the record's own landing answers the same in
        // every phase of the pane it replaces, and the replacement takes the seat.
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        assert!(pane.restart_in_flight(), "the replacement");
        answered_in_place_of(registry, pane);
        let born = pane.successor.as_deref().expect("waiting").child_key();
        let crate::SuccessorLanding::Landed(landed, _) =
            crate::runtime::panes::land_successor(pane, registry, |line| {
                panic!("nothing dropped: {line}")
            })
            .expect("the landing")
        else {
            panic!("{name:?}: the replacement lands over the pane");
        };
        assert_eq!(
            name_of(pane.session.shell_life()),
            name,
            "{name:?}: the landing leaves the pane as it was"
        );
        runtime
            .replace_restarted_shell(seat, *landed)
            .expect("the replacement takes the seat");
        let pane = &runtime.sessions[&seat];
        assert_eq!(
            pane.child_key(),
            born,
            "{name:?}: the replacement is the pane"
        );
        assert_eq!(
            name_of(pane.session.shell_life()),
            Name::Live,
            "{name:?}: with its shell"
        );
        assert!(!pane.restart_in_flight());
    }
}

/// RED (O-4b; the contract's (c)3) — **a kept pane restarts into a live shell**: a birth death kept
/// with its face has no shell, and *Restart shell* over it lands a shell that runs.
///
/// MUTATION: have `land_restart` keep the pane on screen (`Ok(())` for
/// `self.replace_restarted_shell(seat, *successor)`) — the seat stays Kept.
#[test]
fn a_kept_pane_restarts_into_a_live_shell() {
    let mut folio = window_with("life-kept-restart", Name::Kept);
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    assert!(pane.restart_in_flight(), "the replacement");
    answered_in_place_of(registry, pane);
    runtime.land_births().expect("the landing");
    let life = &runtime.sessions[&seat].session.shell_life();
    assert_eq!(
        name_of(life),
        Name::Live,
        "the kept pane runs a shell again"
    );
    assert!(life.pty().is_some());
}

/// RED (O-4b; the contract's (c)3) — **a second restart while one is in birth is ignored**: the
/// replacement being born stays the one, and the restart is still in flight.
///
/// MUTATION: drop `restart_shell`'s `if leaf.restart_in_flight() { return Ok(()) }` — the second
/// restart replaces the replacement.
#[test]
fn a_second_restart_while_one_is_in_birth_is_ignored() {
    let mut folio = window_with("life-second-restart", Name::Exited);
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let first = runtime.sessions[&seat]
        .successor
        .as_deref()
        .expect("in birth beside the pane")
        .child_key();
    runtime
        .restart_shell(seat)
        .expect("the second is asked for");
    let pane = &runtime.sessions[&seat];
    assert!(pane.restart_in_flight());
    assert_eq!(
        pane.successor.as_deref().expect("still beside").child_key(),
        first,
        "the replacement in birth is the one"
    );
}

/// RED (O-4b; the contract's (c)3) — **a restart over a pending birth abandons the old birth**: a
/// pane whose own shell is still being born (Bearing, its worker held) is replaced whole by a
/// replacement that landed, and the old birth's number is left abandoned in the mailbox, so its
/// answer is retired when it comes instead of reaching anything.
///
/// MUTATION: drop the abandonment from `ShellBirth::drop` (`births.abandoned.insert(..)`) — the
/// number is not held.
#[test]
fn a_restart_over_a_pending_birth_abandons_the_old_birth() {
    test_support::on_the_window_thread();
    let gate = Arc::new(Hold::default());
    gate.hold();
    let (shell, _heard) = asked(Arc::clone(&gate));
    let generation = shell.generation();
    let mut leaf = leaf_saying("诞生中 being born");
    leaf.session
        .begin_shell_birth(birth(BirthWait::Shell(landing(shell))));
    let mut folio = HeadlessFolio::with_tabs("life-pending-restart", vec![tab_holding(leaf)], 0);
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    answered_in_place_of(registry, pane);
    runtime.land_births().expect("the landing");
    assert_eq!(
        name_of(runtime.sessions[&seat].session.shell_life()),
        Name::Live
    );
    assert!(
        pty_door::holds(generation),
        "the old birth's number is abandoned, not forgotten"
    );
    gate.release();
}

/// RED (T-05-SESSION-REGISTRY; O-4b's rule under the registry) — **a restart borne over a birth
/// still pending supersedes it**: the session holds one reservation, so *Restart shell* gives up
/// the pane's own and its successor is the session's next child; the abandoned birth's capability
/// names nothing from then on, and its shell, when it answers, is retired through the door and
/// never installed — the pane waits with no shell for the successor, and nothing is said.
///
/// MUTATION: leave the pane's reservation standing in `Runtime::bear_successor` and the restart's
/// own reservation is refused (`Held`); install a shell `land_shell_birth` holds no reservation for
/// and the pane runs a child the registry never reserved.
#[test]
fn a_restart_over_a_reserved_birth_supersedes_it() {
    let mut folio = HeadlessFolio::with_tabs(
        "session-restart-over-birth",
        vec![tab_holding(leaf_saying("诞生中 being born"))],
        0,
    );
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    let abandoned = {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        let token = registry
            .reserve_child(
                pane.identity,
                bt_workbench::session::ChildPurpose::Spawn,
                crate::tool_credential::mint_child_credentials(None).fresh,
                bt_workbench::session::ChildProgram::Shell,
                None,
            )
            .expect("the pane's session takes its first child");
        let capability = registry.attention_of(&token).expect("reserved");
        pane.child = crate::PaneChild::Reserved(token);
        pane.session
            .begin_shell_birth(birth(BirthWait::Shell(landing(answered()))));
        capability
    };

    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    assert!(pane.restart_in_flight(), "the successor stands beside it");
    assert!(
        matches!(pane.child, crate::PaneChild::None),
        "the pane holds no reservation"
    );
    assert!(
        registry.by_attention(abandoned).is_none(),
        "the abandoned birth's capability names nothing"
    );

    let retired = bt_pty::sessions_retired_on_this_thread();
    let landed = crate::runtime::panes::land_shell_birth(pane, registry, |line| {
        panic!("nothing is said of an abandoned birth: {line}")
    })
    .expect("an abandoned birth is not this window's error");
    assert!(landed.refusal.is_none() && landed.replay.is_empty());
    assert!(pane.session.shell_life().pty().is_none(), "never installed");
    assert_eq!(
        bt_pty::sessions_retired_on_this_thread(),
        retired + 1,
        "retired through the door"
    );
}

// ── The registry under a restart (T-05-SESSION-REGISTRY fix round) ──────────────────────────

/// **The pane's child, committed running in the application's registry** — the pane as a landed
/// birth leaves it — and the capability that child was told. The child is what the pane's program
/// says it is.
fn commit_a_child(
    registry: &mut crate::SessionRegistry,
    pane: &mut TerminalPane,
) -> bt_workbench::session::AttentionCap {
    commit_a_child_resuming(registry, pane, None)
}

/// [`commit_a_child`], for a child reserved as `resume`.
fn commit_a_child_resuming(
    registry: &mut crate::SessionRegistry,
    pane: &mut TerminalPane,
    resume: Option<&crate::agent_resume::Resume>,
) -> bt_workbench::session::AttentionCap {
    let token = registry
        .reserve_child(
            pane.identity,
            bt_workbench::session::ChildPurpose::Spawn,
            crate::tool_credential::mint_child_credentials(None).fresh,
            pane.session.launch_facts().program.as_deref().map_or(
                bt_workbench::session::ChildProgram::Shell,
                crate::agent_resume::child_program,
            ),
            resume.map(crate::agent_resume::resume_as_seed),
        )
        .expect("the pane's session takes a child");
    let capability = registry.attention_of(&token).expect("reserved");
    let committed = registry
        .commit_child(token, bt_workbench::session::ChildLanding::Running)
        .expect("the token is the reservation");
    pane.child = crate::PaneChild::Committed(committed.incarnation);
    capability
}

/// Where `capability` stands in `registry`: its child's number and phase, or nothing.
fn standing(
    registry: &crate::SessionRegistry,
    capability: bt_workbench::session::AttentionCap,
) -> Option<(
    bt_workbench::session::Incarnation,
    bt_workbench::session::ChildPhase,
)> {
    registry
        .by_attention(capability)
        .map(|resolved| (resolved.incarnation, resolved.phase))
}

/// **The pane's replacement, swapped for one born of `shell`**, standing for the child the
/// restart reserved, as [`answered_in_place_of`] does for an answered one.
fn born_in_place_of(
    registry: &mut crate::SessionRegistry,
    pane: &mut TerminalPane,
    shell: pty_door::ShellBirth,
) {
    born_in_place_of_as(
        registry,
        pane,
        shell,
        bt_workbench::session::ChildPurpose::Spawn,
    );
}

/// [`born_in_place_of`], reserving the replacement's child as `purpose` when the one asked for
/// holds no reservation yet — the reservation a birth waiting on its rows makes when they answer
/// (`Construction::Rebuild`, which carries the birth's purpose).
fn born_in_place_of_as(
    registry: &mut crate::SessionRegistry,
    pane: &mut TerminalPane,
    shell: pty_door::ShellBirth,
    purpose: bt_workbench::session::ChildPurpose,
) {
    let asked = pane
        .take_successor()
        .map(|mut asked| std::mem::take(&mut asked.child));
    let mut next = leaf_saying("");
    next.session
        .await_shell(shell, decision(), &LeafSeed::default());
    next.identity = pane.identity;
    next.child = match asked {
        Some(crate::PaneChild::Reserved(token)) => crate::PaneChild::Reserved(token),
        _ => crate::PaneChild::Reserved(
            registry
                .reserve_child(
                    pane.identity,
                    purpose,
                    crate::tool_credential::mint_child_credentials(None).fresh,
                    bt_workbench::session::ChildProgram::Shell,
                    None,
                )
                .expect("the pane's session takes its next child"),
        ),
    };
    pane.await_successor(Box::new(next));
}

/// A shell asked of `bt-pty-birth` that the worker refuses, already answered.
fn refused() -> pty_door::ShellBirth {
    let (wake, heard) = waking();
    let shell = pty_door::request(
        |_| {
            Err::<PtySession, _>(bt_pty::PtyError::Backend(
                "拒绝 refused by the test".to_owned(),
            ))
        },
        wake,
    )
    .expect("the birth worker starts");
    while !shell.answered() {
        crate::lane::receive(&heard, "the birth's wake");
    }
    shell
}

/// RED (T-05-SESSION-REGISTRY fix round, review item 1) — ***Restart shell* leaves the committed
/// predecessor the pane's child** until a successor takes its seat, through the product's own
/// `restart_shell`: while the successor is born, and after it is refused, the pane still shows
/// its child and that child's capability still answers as current; a replacement with no child
/// that takes the seat ends the predecessor, whose capability then names nothing.
///
/// MUTATION (plant-05-05-P10): take the pane's child in `Runtime::bear_successor` whatever it is
/// (`std::mem::take(&mut pane.child)` before the `Reserved` match) — the predecessor is lost.
#[test]
fn a_restart_keeps_the_committed_predecessor_until_a_successor_takes_the_seat() {
    // Pending, then refused.
    let mut folio = window_with("session-restart-predecessor", Name::Live);
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    let (old, capability) = {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        let capability = commit_a_child(registry, pane);
        (pane.child_key(), capability)
    };
    let shown = old.incarnation.expect("a committed child");
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    assert!(pane.restart_in_flight(), "the successor is being born");
    assert_eq!(
        pane.child_key(),
        old,
        "the predecessor is still the pane's child"
    );
    assert_eq!(
        standing(registry, capability),
        Some((shown, bt_workbench::session::ChildPhase::Current)),
        "and its capability still answers while the successor is born"
    );
    born_in_place_of(registry, pane, refused());
    runtime
        .land_births()
        .expect("the refusal is said, not failed");
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    assert!(!pane.restart_in_flight(), "the refused successor is gone");
    assert_eq!(
        pane.child_key(),
        old,
        "a refused restart leaves the predecessor"
    );
    assert_eq!(
        standing(registry, capability),
        Some((shown, bt_workbench::session::ChildPhase::Current)),
        "still answering"
    );

    // A replacement with no child.
    let mut folio = window_with("session-restart-childless", Name::Live);
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    let capability = {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        commit_a_child(registry, pane)
    };
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let childless = {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        if let Some(crate::PaneChild::Reserved(token)) = pane
            .take_successor()
            .map(|mut asked| std::mem::take(&mut asked.child))
        {
            registry
                .abort_child(token)
                .expect("the restart's reservation");
        }
        let mut childless = leaf_saying("横幅 a banner");
        childless.identity = pane.identity;
        childless
    };
    runtime
        .replace_restarted_shell(seat, childless)
        .expect("the replacement takes the seat");
    let (_, registry) = pane_and_registry(&mut runtime, seat);
    assert_eq!(
        standing(registry, capability),
        None,
        "the predecessor a childless replacement retired names nothing"
    );
}

/// RED (T-05-SESSION-REGISTRY fix round, review item 3; the note's case 5) — **a predecessor that
/// ends while its successor is being born ends nothing else**: the reaper reports its exit, so its
/// capability names nothing from then on, but it neither closes the pane nor retires the tab, on
/// every pass; the successor, held at its worker's gate meanwhile, then lands under the
/// reservation the restart made.
///
/// MUTATION (plant-05-05-P11): drop the `restarting` arm of `Runtime::reap_exited_tabs` — the
/// exited predecessor closes its tab and the successor with it.
#[test]
fn a_predecessor_that_exits_while_its_successor_is_born_ends_nothing_else() {
    // Two panes, so an exited one is a pane the reaper could close on its own.
    let mut tab = test_support::ringing_tab(1, 2);
    let seat = tab.seats.terminals()[0];
    *tab.sessions
        .get_mut(&seat)
        .expect("the first pane")
        .session
        .life_for_test() = life_in(Name::Live);
    let mut folio = HeadlessFolio::with_tabs("session-predecessor-exits", vec![tab], 0);
    let mut runtime = folio.runtime();
    let tab = runtime.window.tabs[runtime.window.active_tab].id;
    let (old, capability) = {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        let capability = commit_a_child(registry, pane);
        (pane.child_key(), capability)
    };
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let gate = Arc::new(Hold::default());
    gate.hold();
    let (shell, heard) = asked(Arc::clone(&gate));
    {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        born_in_place_of(registry, pane, shell);
    }
    for pass in 0..2 {
        runtime
            .reap_exited_tabs(Instant::now())
            .expect("the reaper's pass");
        assert_eq!(
            runtime
                .window
                .tabs
                .iter()
                .map(|tab| tab.id)
                .collect::<Vec<_>>(),
            [tab],
            "pass {pass}: the tab stays"
        );
        assert!(
            runtime.sessions.contains_key(&seat),
            "pass {pass}: the pane is not closed"
        );
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        assert!(
            pane.restart_in_flight(),
            "pass {pass}: the pane waits for its successor"
        );
        assert_eq!(
            standing(registry, capability),
            None,
            "pass {pass}: the predecessor's exit is reported"
        );
    }
    gate.release();
    loop {
        let answered = runtime.sessions[&seat]
            .successor
            .as_deref()
            .is_some_and(|successor| successor.session.shell_answered());
        if answered {
            break;
        }
        crate::lane::receive(&heard, "the successor's wake");
    }
    runtime.land_births().expect("the successor lands");
    let pane = &runtime.sessions[&seat];
    assert!(!pane.restart_in_flight(), "the successor took the seat");
    assert!(
        matches!(pane.child, crate::PaneChild::Committed(_)) && pane.child_key() != old,
        "under the reservation the restart made: {:?}",
        pane.child_key()
    );
}

/// RED (T-05-SESSION-REGISTRY second pass) — **a resumed agent that ends while its pane's successor
/// is born leaves the saved session**: its end asks for a hand-back, which the restart on its way
/// already answers, but the end has cleared the pane's agent record, so the reaper schedules the
/// save — the document stops naming the agent, and a crash while the successor waits does not
/// resume it.
///
/// MUTATION (plant-05-05-P12): take only a `Cleared` end as a change in the restarting arm of
/// `reap_exited_tabs` — the document keeps the ended agent and no save is due.
#[test]
fn a_resumed_predecessor_that_ends_while_its_successor_is_born_leaves_the_saved_session() {
    let resume_id = "6d1f0c2e-8a7b-4e3d-9c5b-1a2f3e4d5c6b";
    let resume = crate::agent_resume::Resume {
        record: bt_persist::AgentRecordV1 {
            vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
            resume_id: resume_id.to_owned(),
            cwd: r"C:\work\resume".to_owned(),
            home: None,
            launch: None,
        },
        hand_back: Some(crate::profiles::fallback_profile_id().to_owned()),
    };
    // Two panes, so an exited one is a pane the reaper could close on its own.
    let mut tab = test_support::ringing_tab(1, 2);
    let seat = tab.seats.terminals()[0];
    {
        let leaf = tab.sessions.get_mut(&seat).expect("the first pane");
        // `fake`: exited, code 23 — an end that is not the system's.
        *leaf.session.life_for_test() = life_in(Name::Live);
        leaf.session.launch_for_test().program = Some(PathBuf::from("claude.exe"));
    }
    let mut folio = HeadlessFolio::with_tabs("session-predecessor-hands-back", vec![tab], 0);
    let mut runtime = folio.runtime();
    {
        // The pane's child is the resume (C1, A3c: the registry keeps what the child was born as).
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        commit_a_child_resuming(registry, pane, Some(&resume));
    }
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let gate = Arc::new(Hold::default());
    gate.hold();
    let (shell, _heard) = asked(Arc::clone(&gate));
    {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        born_in_place_of(registry, pane, shell);
    }
    let names_the_agent = |runtime: &crate::Runtime<'_, crate::headless::Headless>| {
        format!("{:?}", runtime.app.session_store.loaded()).contains(resume_id)
    };
    let before = Instant::now();
    runtime.mark_session_dirty(before);
    assert!(
        names_the_agent(&runtime),
        "the fixture's own precondition: the saved session holds the resumed agent"
    );
    let due = runtime.app.session_store.deadline();
    runtime
        .reap_exited_tabs(before + Duration::from_secs(1))
        .expect("the reaper's pass");
    assert!(
        runtime.sessions[&seat].restart_in_flight(),
        "the pane still waits for its successor"
    );
    assert!(
        runtime.sessions[&seat]
            .agent_record(&runtime.app.session_registry)
            .is_none(),
        "the predecessor's end cleared the pane's agent record"
    );
    assert!(
        !names_the_agent(&runtime),
        "the saved session no longer holds the agent that ended"
    );
    assert_ne!(
        runtime.app.session_store.deadline(),
        due,
        "and its write is scheduled from the reaper's pass"
    );
    gate.release();
}

/// RED (T-05-SESSION-REGISTRY fix round, review item 2; the note's case 3) — **a child dead at its
/// landing replays nothing it parked**: a resumed Claude Code pane's `SessionStart`, sent while its
/// child was being born and parked in the reservation, is dropped when the landing finds the child
/// exited — the end the commit computed cleared the record, and no replayed start writes it
/// again, at the landing or on any reaper pass after it.
///
/// MUTATION (plant-05-05-P9): hand a dead child's parked lines back at `Registry::commit_child` —
/// the replayed start records the agent again.
#[test]
fn a_child_dead_at_its_landing_replays_no_start_it_parked() {
    let resume = crate::agent_resume::Resume {
        record: bt_persist::AgentRecordV1 {
            vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
            resume_id: "0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d".to_owned(),
            cwd: r"C:\work\resume".to_owned(),
            home: None,
            launch: None,
        },
        hand_back: Some(crate::profiles::fallback_profile_id().to_owned()),
    };
    let mut leaf = leaf_saying("");
    leaf.session.launch_for_test().program = Some(PathBuf::from("claude.exe"));
    let mut folio = HeadlessFolio::with_tabs("session-dead-replay", vec![tab_holding(leaf)], 0);
    let mut runtime = folio.runtime();
    let seat = runtime.seats.identity();
    {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        // Reserved as the resume `create_leaf_session` asks for (C1, A3c).
        let token = registry
            .reserve_child(
                pane.identity,
                bt_workbench::session::ChildPurpose::Spawn,
                crate::tool_credential::mint_child_credentials(None).fresh,
                crate::agent_resume::child_program(std::path::Path::new("claude.exe")),
                Some(crate::agent_resume::resume_as_seed(&resume)),
            )
            .expect("the pane's session takes its child");
        let capability = registry.attention_of(&token).expect("reserved");
        pane.child = crate::PaneChild::Reserved(token);
        // The child is already dead when the worker answers (`fake`: exited, code 23), and the
        // birth started Claude Code, so a hook from it is the pane's agent's.
        let mut started = landing(answered());
        started.decision.program = Some(PathBuf::from("claude.exe"));
        pane.session
            .begin_shell_birth(birth(BirthWait::Shell(started)));
        let start = crate::attention_wire::message_for(
            capability.to_string(),
            crate::attention_map::CLAUDE_CODE,
            "SessionStart",
            Some(&serde_json::json!({
                "session_id": "0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d",
                "transcript_path": r"C:\work\resume\0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d.jsonl",
                "cwd": r"C:\work\resume",
                "hook_event_name": "SessionStart",
                "source": "resume",
            })),
        );
        assert!(
            crate::resolve_attention(registry, vec![start]).is_empty(),
            "the start waits in the reservation"
        );
        assert!(pane.agent_record(registry).is_some(), "the resume's record");
    }
    // The landing, and its replay delivered as `Runtime::replay_attention` delivers it — here with
    // Claude Code's hook rows installed, as on a machine whose agent can speak.
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    let landed = crate::runtime::panes::land_shell_birth(pane, registry, |_| {})
        .expect("the dead child lands");
    let crate::PaneChild::Committed(incarnation) = pane.child else {
        panic!("committed, ended: {:?}", pane.child_key());
    };
    let session = pane.identity;
    let replayed = landed.replay.len();
    let arrivals = crate::hear_attention(registry, session, incarnation, landed.replay);
    let active = runtime.window.active_tab;
    crate::deliver_attention(
        &mut runtime.window.tabs,
        &mut runtime.app.session_registry,
        active,
        test_support::on_a_screen(false),
        test_support::BOTH_NOTIFICATION_ROWS_ON,
        &mut crate::attention::Places::default(),
        &arrivals,
        &crate::attention_map::installed_rows(
            crate::attention_map::ROWS,
            crate::attention_map::CLAUDE_CODE,
            |_| true,
        ),
        Instant::now(),
        None,
        &mut Vec::new(),
    );
    assert_eq!(
        runtime.sessions[&seat].agent_record(&runtime.app.session_registry),
        None,
        "the end cleared the record, and the parked start did not write it again"
    );
    assert_eq!(replayed, 0, "a dead child replays nothing");
    for pass in 0..2 {
        runtime
            .reap_exited_tabs(Instant::now())
            .expect("the reaper's pass");
        if let Some(pane) = runtime.sessions.get(&seat) {
            assert_eq!(
                pane.agent_record(&runtime.app.session_registry),
                None,
                "pass {pass}"
            );
        }
    }
}

// ── A shell the system ends is not an edit (plan row 191) ─────────────────────────────────────
//
// The owner's three shutdowns of 2026-11-02 (0.4.8): every pane's shell ended with
// `DBG_TERMINATE_PROCESS` one reaper turn after another, before the system asked Folio's window
// anything, and each exit closed its tab — pinned or not — into Recent; the question then wrote
// what was left. Here the window holds single-pane tabs whose shells the test ends with a code,
// the reaper takes its turns, and the system's question is asked through the window procedure's
// own seam and settled by the application's own turn, writing through a working storage worker.

/// `pinned.len()` single-pane tabs, tab `n` (from 1) pinned as `pinned[n - 1]` says, the layout
/// recorded as it stands — what every change before the shutdown left in the store — on a
/// working storage lane in `home`.
fn a_window_of(tag: &str, home: &test_support::EndSessionHome, pinned: &[bool]) -> Application {
    let tabs = pinned
        .iter()
        .enumerate()
        .map(|(at, pin)| {
            let mut tab = test_support::ringing_tab(at as u64 + 1, 1);
            tab.pinned = *pin;
            // A name of its own, so a retired tab is a row Recent keeps (`Seed::names_itself`).
            tab.manual_name = Some(format!("tab {}", at + 1));
            tab
        })
        .collect();
    let mut folio = HeadlessFolio::with_tabs(tag, tabs, 0);
    let mut store =
        crate::persist::SessionStore::at_waking(home.session(), home.sentinel(), || {}).armed();
    store.set_save_budget(crate::lane::PATIENCE);
    folio.app.storage_on(store);
    let mut application = Application::of(folio);
    application.runtime().mark_session_dirty(Instant::now());
    application
}

type Application = crate::headless::HeadlessApplication;

/// The system ends the shell of tab `id` with `code`, and the reaper takes its turn.
fn ends(application: &mut Application, id: u64, code: u32) {
    let mut runtime = application.runtime();
    let tab = runtime
        .window
        .tabs
        .iter_mut()
        .find(|tab| tab.id == crate::TabId(id))
        .unwrap_or_else(|| panic!("tab {id} is still in the window"));
    for (_, leaf) in tab.leaves_mut() {
        leaf.life_for_test().land(Some(PtySession::fake_exited(
            Duration::from_secs(60),
            code,
            b"",
            false,
        )));
    }
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper takes its turn");
}

/// The tab ids in the window, in strip order.
fn tab_ids(application: &mut Application) -> Vec<u64> {
    application
        .runtime()
        .window
        .tabs
        .iter()
        .map(|tab| tab.id.0)
        .collect()
}

/// How many rows Recent holds in the running application.
fn recent_rows(application: &Application) -> usize {
    application
        .folio
        .app
        .as_ref()
        .expect("the application")
        .recent
        .len()
}

/// The system asks, and the application's turn settles it, keeping in `home`.
fn the_question_is_settled(application: &mut Application, home: &test_support::EndSessionHome) {
    assert_eq!(test_support::the_system_asks(), Some(1));
    let recovery = home.0.join(crate::preview::RECOVERED_FOLDER);
    let _ = application
        .folio
        .settle_session_end_keeping_in(&application.event_loop, &recovery);
}

const SYSTEM_ENDED: u32 = bt_platform::session_end::SYSTEM_ENDED_EXIT_CODE;

/// RED (plan row 191) — **a shell the system ends keeps its pinned tab in the window and in the
/// document**: the pane stays, kept without a shell and saying why; nothing goes into Recent; the
/// document the store holds is the one before the exit.
///
/// MUTATION (plant `plant-191-a-no-classification.py`): the reaper reads no exit code — the tab is
/// retired into Recent and the document loses it.
#[test]
fn a_shell_the_system_ends_keeps_its_pinned_tab_in_the_document() {
    let home = test_support::EndSessionHome::new("row191-pinned");
    let mut application = a_window_of("row191-pinned", &home, &[true, true]);
    let before = application
        .folio
        .app
        .as_ref()
        .expect("the application")
        .session_store
        .loaded()
        .clone();
    ends(&mut application, 2, SYSTEM_ENDED);
    assert_eq!(tab_ids(&mut application), [1, 2], "the tab stays");
    {
        let runtime = application.runtime();
        let pane = runtime.window.tabs[1]
            .panes_mut()
            .next()
            .expect("the tab's pane")
            .1;
        assert_eq!(
            name_of(pane.session.shell_life()),
            Name::Kept,
            "kept, without a shell"
        );
        let visible: String = pane
            .session
            .terminal_model()
            .terminal()
            .visible_text()
            .join("")
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        assert!(
            visible.contains("[Folio]Endedbythesystematshutdown"),
            "the pane says why: {visible:?}"
        );
        assert!(
            !visible.contains("1073807364"),
            "and only why: the code and the age are the diagnostics line's (ruling R2): {visible:?}"
        );
    }
    assert_eq!(recent_rows(&application), 0, "nothing goes into Recent");
    let app = application.folio.app.as_ref().expect("the application");
    assert_eq!(
        app.session_store.loaded(),
        &before,
        "nothing is recorded: the document is the one before the exit"
    );
}

/// RED (plan row 191) — **an unpinned tab whose shell the system ends stays in the layout for the
/// restore card**: after the question's write, the next start opens the pinned tab and asks about
/// the unpinned one, as after a quit.
///
/// MUTATION (plant `plant-191-b-pinned-only.py`): keep the pane only in a pinned tab — the unpinned
/// one is retired and the card has nothing to ask.
#[test]
fn a_shell_the_system_ends_keeps_an_unpinned_tab_for_the_card() {
    let home = test_support::EndSessionHome::new("row191-unpinned");
    let mut application = a_window_of("row191-unpinned", &home, &[true, false]);
    ends(&mut application, 2, SYSTEM_ENDED);
    the_question_is_settled(&mut application, &home);
    let (plan, _) = test_support::launch_plan_on_disk(&home.session());
    assert_eq!(
        (plan.open.len(), plan.ask.len()),
        (1, 1),
        "the pinned tab opens and the unpinned one is the card's question"
    );
    assert!(plan.open[0].pinned && !plan.ask[0].pinned);
}

/// RED (plan row 191) — **the owner's case: eight tabs whose shells the system ends one turn after
/// another, then the system's question, write all eight with their pins and no Recent row.**
///
/// MUTATION (plant `plant-191-c-active-tab-only.py`): keep the pane only in the active tab — seven
/// tabs go into Recent and the document holds what is left.
#[test]
fn eight_tabs_the_system_ends_then_its_question_write_all_eight_with_their_pins() {
    let home = test_support::EndSessionHome::new("row191-owner");
    let pins = [true, true, true, true, true, false, false, false];
    let mut application = a_window_of("row191-owner", &home, &pins);
    for id in (1..=8).rev() {
        ends(&mut application, id, SYSTEM_ENDED);
    }
    assert_eq!(tab_ids(&mut application), [1, 2, 3, 4, 5, 6, 7, 8]);
    the_question_is_settled(&mut application, &home);
    let windows = test_support::windows_on_disk(&home.session());
    assert_eq!(windows.len(), 1, "one window");
    assert_eq!(
        windows[0]
            .tabs
            .iter()
            .map(|tab| tab.pinned)
            .collect::<Vec<_>>(),
        pins,
        "all eight tabs, each with its pin"
    );
    let (read, _, _) = bt_persist::read_session(&home.session());
    assert!(read.recent.is_empty(), "no Recent row: {:?}", read.recent);
    assert_eq!(recent_rows(&application), 0);
}

/// RED (plan row 191, the unchanged half) — **a shell's own exit still closes its tab**: any other
/// code retires the tab into Recent as before, pinned or not.
///
/// MUTATION (plant `plant-191-d-every-exit-is-the-systems.py`): read every exit as the system's —
/// the tab stays.
#[test]
fn a_shells_own_exit_still_retires_its_tab() {
    let home = test_support::EndSessionHome::new("row191-own-exit");
    let mut application = a_window_of("row191-own-exit", &home, &[true, true]);
    ends(&mut application, 2, 1);
    assert_eq!(tab_ids(&mut application), [1], "the pinned tab is retired");
    assert_eq!(recent_rows(&application), 1, "into Recent");
}

/// RED (plan row 191) — **a pane the system's end kept restarts into a live shell, or closes, as a
/// kept birth death does.**
///
/// MUTATION (plant `plant-191-e-shell-left-in-the-pane.py`): leave the ended shell in the pane
/// (drop the `release_dead_shell` call) — the pane is not Kept, and the restart's landing finds a
/// pane that never let go of its shell.
#[test]
fn a_pane_the_systems_end_kept_restarts_or_closes_like_a_kept_pane() {
    let home = test_support::EndSessionHome::new("row191-restart");
    let mut application = a_window_of("row191-restart", &home, &[true, true]);
    ends(&mut application, 2, SYSTEM_ENDED);
    application
        .runtime()
        .close_tab(1)
        .expect("the person closes the kept tab");
    assert_eq!(tab_ids(&mut application), [1], "the kept tab closes");
    assert_eq!(
        recent_rows(&application),
        1,
        "and goes into Recent, as a close does"
    );
    ends(&mut application, 1, SYSTEM_ENDED);
    let mut runtime = application.runtime();
    let seat = runtime.seats.identity();
    assert_eq!(
        name_of(runtime.sessions[&seat].session.shell_life()),
        Name::Kept
    );
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let (pane, registry) = pane_and_registry(&mut runtime, seat);
    assert!(pane.restart_in_flight(), "the replacement");
    answered_in_place_of(registry, pane);
    runtime.land_births().expect("the landing");
    let life = &runtime.sessions[&seat].session.shell_life();
    assert_eq!(
        name_of(life),
        Name::Live,
        "the kept pane runs a shell again"
    );
    assert!(life.pty().is_some());
}

/// RED (plan rows 195 and 191) — **an agent pane the system's end kept keeps its session's
/// record**: the record is what the next start resumes, and the system ending the agent is not the
/// agent ending by itself (the registry is told `ExitCause::System`, which keeps everything,
/// `runtime::tabs::exit_cause`). The document the question writes then holds it.
///
/// MUTATION: `exit_cause` answering `Own` for the system's code, and the record is gone with the
/// system's end.
#[test]
fn an_agent_pane_the_systems_end_kept_keeps_its_session_record() {
    let home = test_support::EndSessionHome::new("row195-system-end");
    let mut application = a_window_of("row195-system-end", &home, &[true, true]);
    let heard = crate::agent_resume::Heard {
        id: "0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d".to_owned(),
        cwd: "C:/work/resume".to_owned(),
        home: None,
        launch: None,
    };
    let recorded = bt_persist::AgentRecordV1 {
        vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
        resume_id: heard.id.clone(),
        cwd: heard.cwd.clone(),
        home: None,
        launch: None,
    };
    let seat = {
        let runtime = application.runtime();
        let seat = runtime.seats.identity();
        let active = runtime.window.active_tab;
        let pane = runtime.window.tabs[active]
            .sessions
            .get_mut(&seat)
            .expect("the pane");
        pane.session.launch_for_test().program = Some(PathBuf::from("claude.exe"));
        // The agent is the pane's child (C1), and its turn's end names its session.
        let capability = test_support::admit_fixture(&mut runtime.app.session_registry, pane);
        let crate::PaneChild::Committed(incarnation) = pane.child else {
            unreachable!("an admitted fixture shows its child")
        };
        let session = pane.identity;
        let heard_line = crate::attention_wire::Message {
            capability: capability.to_string(),
            family: crate::attention_map::CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: Some(heard.clone()),
            another_client: false,
            ended: None,
            command: None,
            sent: Some(10),
        };
        let arrivals = crate::hear_attention(
            &mut runtime.app.session_registry,
            session,
            incarnation,
            vec![heard_line],
        );
        assert!(arrivals.iter().all(|arrival| arrival.recorded));
        seat
    };
    ends(&mut application, 1, SYSTEM_ENDED);
    let runtime = application.runtime();
    let pane = &runtime.sessions[&seat];
    assert_eq!(
        name_of(pane.session.shell_life()),
        Name::Kept,
        "the pane is kept"
    );
    assert_eq!(
        pane.agent_record(&runtime.app.session_registry),
        Some(recorded.clone()),
        "and its session's record with it"
    );
    assert_eq!(
        runtime.window.tabs[0]
            .term_leaf(&runtime.app.session_registry, seat, false)
            .agent
            .map(|agent| *agent),
        Some(recorded),
        "which the layout writes"
    );
}

/// The Claude Code record the row 195 tests below resume: a made-up session in a folder that is
/// only a name.
fn resumed_claude(hand_back: &str) -> crate::agent_resume::Resume {
    crate::agent_resume::Resume {
        record: bt_persist::AgentRecordV1 {
            vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
            resume_id: "0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d".to_owned(),
            cwd: "C:/work/resume-gone".to_owned(),
            home: None,
            launch: None,
        },
        hand_back: Some(hand_back.to_owned()),
    }
}

/// The profile a pane in birth was asked to be born as.
fn asked_profile(life: &ShellLife) -> String {
    life.birth()
        .expect("a shell is being born")
        .seed
        .profile
        .clone()
}

/// RED (row 195, review F5, re-review RN3) — **Restart shell, Duplicate tab and a split of a
/// resumed shell pane start its shell**: a Git Bash pane whose typed `claude` came back runs the
/// `claude` profile, and each of the three asks for Git Bash, never a fresh agent.
///
/// MUTATION (plant `plant-195-restart-starts-fresh-agent.py`): `ShellSession::own_profile`
/// answering the launch's profile, and each of the three asks for `claude`.
#[test]
fn a_resumed_shell_panes_restart_duplicate_and_split_start_its_shell() {
    let home = test_support::EndSessionHome::new("row195-own-profile");
    let mut application = a_window_of("row195-own-profile", &home, &[true]);
    let mut runtime = application.runtime();
    let seat = runtime.seats.identity();
    {
        // The pane's child is the resume (C1, A3c): the registry keeps the shell it hands back.
        let active = runtime.window.active_tab;
        let pane = runtime.window.tabs[active]
            .sessions
            .get_mut(&seat)
            .expect("the pane");
        pane.session.launch_for_test().profile = "claude".to_owned();
        test_support::admit_fixture_resuming(
            &mut runtime.app.session_registry,
            pane,
            Some(&resumed_claude("gitbash")),
        );
    }
    runtime
        .restart_shell(seat)
        .expect("the restart is asked for");
    let restarted = runtime
        .sessions
        .get_mut(&seat)
        .expect("the pane")
        .take_successor()
        .expect("the replacement");
    assert_eq!(
        asked_profile(restarted.session.shell_life()),
        "gitbash",
        "Restart shell"
    );
    let tab = runtime.window.tabs[runtime.window.active_tab].id;
    assert!(
        runtime
            .tab_state(tab)
            .and_then(|state| state.focused())
            .is_some(),
        "the tab's focused pane is the resumed one"
    );
    runtime
        .duplicate_tab(tab)
        .expect("the duplicate is asked for");
    assert_eq!(runtime.window.tabs.len(), 2, "the duplicate tab");
    let duplicate = &runtime.window.tabs[runtime.window.active_tab];
    assert_eq!(
        asked_profile(duplicate.focused().expect("its pane").shell_life()),
        "gitbash",
        "Duplicate tab"
    );
    // Back to the resumed pane's tab, the first, for the split.
    runtime
        .activate_tab(0, true)
        .expect("the source tab is in front");
    runtime
        .split_seat(seat, bt_layout::Axis::Row, false, crate::SplitSeed::Inherit)
        .expect("the split is asked for");
    let arrived = runtime
        .sessions
        .keys()
        .copied()
        .find(|other| *other != seat)
        .expect("the split's pane");
    assert_eq!(
        asked_profile(runtime.sessions[&arrived].session.shell_life()),
        "gitbash",
        "the split"
    );
}

/// RED (0.4.11 plan row 19) — **an ended agent's shell goes through the door when the pane is
/// handed its shell back**: a resumed agent that ran and exited is reaped, its pane's hand-back
/// shell is asked for, and when that shell takes the pane's place the agent's shell is handed to
/// `bt_pty::retire_session` — the road an ordinary pane close takes — rather than dropped by the
/// insert, which killed its child without a reap and said a skipped door in `diagnostics.log` at
/// every hand-back. A pane in a tab not in view lands through the same helper
/// (`runtime::terminal::take_the_seat`).
///
/// MUTATION (plant `plant-k19-P2.py`): `Runtime::replace_restarted_shell` putting the successor in
/// with a bare insert again, as before the row: no session is retired, and the count assertion
/// goes red.
#[test]
fn a_hand_back_retires_the_ended_agents_shell_through_the_door() {
    let home = test_support::EndSessionHome::new("row19-hand-back-retires");
    let mut application = a_window_of("row19-hand-back-retires", &home, &[true]);
    let mut runtime = application.runtime();
    let seat = runtime.seats.identity();
    {
        // The agent is the pane's child, as every landed shell is (C1): a running child of the
        // application's registry, whose exit the reaper reports.
        let active = runtime.window.active_tab;
        let pane = runtime.window.tabs[active]
            .sessions
            .get_mut(&seat)
            .expect("the pane");
        pane.session.launch_for_test().profile = "claude".to_owned();
        let capability = test_support::admit_fixture_resuming(
            &mut runtime.app.session_registry,
            pane,
            Some(&resumed_claude("gitbash")),
        );
        let crate::PaneChild::Committed(incarnation) = pane.child else {
            unreachable!("an admitted fixture shows its child")
        };
        // Its own hook said it ran.
        let spoke = crate::attention_wire::message_for(
            capability.to_string(),
            crate::attention_map::CLAUDE_CODE,
            "Stop",
            None,
        );
        crate::hear_attention(
            &mut runtime.app.session_registry,
            pane.identity,
            incarnation,
            vec![spoke],
        );
        let leaf = &mut pane.session;
        leaf.life_for_test().land(Some(PtySession::fake_exited(
            Duration::from_secs(60),
            0,
            b"",
            false,
        )));
    }
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper takes its turn");
    let pane = runtime
        .sessions
        .get_mut(&seat)
        .expect("the pane is kept while its shell is asked for");
    let shell = pane
        .take_successor()
        .expect("the hand-back's shell is asked for");
    assert!(
        pane.session.shell_life().pty().is_some(),
        "the agent's shell is still the pane's until its successor lands"
    );
    let before = bt_pty::sessions_retired_on_this_thread();
    runtime
        .replace_restarted_shell(seat, *shell)
        .expect("the hand-back's shell lands");
    assert_eq!(
        bt_pty::sessions_retired_on_this_thread(),
        before + 1,
        "the agent's shell is retired, not dropped"
    );
}

/// RED (C1; the session-identity note's §5 case 24) — **a hand-back is a reservation its pane
/// holds, and a refused one ends the pane as an exited pane ends**: a resumed agent in a two-pane
/// tab exits before any hook spoke from it; the reaper asks for the pane's shell back, and the
/// exited pane keeps its place while that shell is born, on every pass — first waiting on its
/// rows, which carries the hand-back's purpose (`BirthWait::Programs`), then born under a
/// `HandBack` reservation of the pane's session (`Registry::hand_back_reserved`). The birth is
/// refused: the landing aborts the reservation, and the reaper's next pass closes the pane, which
/// no shell will take, and leaves the tab's other pane.
///
/// MUTATION: in `Runtime::reap_exited_tabs`, drop `any_live = true` from the arm of a pane whose
/// successor is being born, and the exited pane is closed while its shell is born: the first
/// pass's assertion goes red.
#[test]
fn a_hand_back_holds_its_pane_while_reserved_and_a_refused_one_ends_it() {
    // Two panes, so an exited one is a pane the reaper could close on its own.
    let tab = test_support::ringing_tab(1, 2);
    let seats = tab.seats.terminals();
    let (seat, other) = (seats[0], seats[1]);
    let mut folio = HeadlessFolio::with_tabs("session-hand-back-reserved", vec![tab], 0);
    let mut runtime = folio.runtime();
    {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        pane.session.launch_for_test().program = Some(PathBuf::from("claude.exe"));
        pane.session.launch_for_test().profile = "claude".to_owned();
        commit_a_child_resuming(registry, pane, Some(&resumed_claude("gitbash")));
        pane.session
            .life_for_test()
            .land(Some(PtySession::fake_exited(
                Duration::from_secs(60),
                1,
                b"No conversation found",
                false,
            )));
    }
    let identity = runtime.sessions[&seat].identity;
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper's pass");
    {
        let when = "the hand-back asked for";
        assert!(
            runtime.sessions.contains_key(&seat),
            "{when}: the exited pane keeps its place while its shell is born"
        );
        assert!(
            runtime.sessions[&seat].restart_in_flight(),
            "{when}: its shell is asked for once"
        );
    }
    let waiting = runtime.sessions[&seat]
        .successor
        .as_deref()
        .and_then(|successor| successor.session.shell_life().birth())
        .map(|birth| match &birth.waiting {
            crate::BirthWait::Programs { purpose, .. }
            | crate::BirthWait::Locale { purpose, .. } => Some(*purpose),
            crate::BirthWait::Shell(_) => None,
        });
    assert_eq!(
        waiting,
        Some(Some(bt_workbench::session::ChildPurpose::HandBack)),
        "the shell waits on its rows as the hand-back"
    );
    // The rows answer, and the shell is born under the hand-back's reservation — refused.
    {
        let (pane, registry) = pane_and_registry(&mut runtime, seat);
        born_in_place_of_as(
            registry,
            pane,
            refused(),
            bt_workbench::session::ChildPurpose::HandBack,
        );
    }
    assert!(
        runtime.app.session_registry.hand_back_reserved(identity),
        "the hand-back is the session's reservation"
    );
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper's pass");
    {
        let when = "a second pass";
        assert!(
            runtime.sessions.contains_key(&seat),
            "{when}: the exited pane keeps its place while its shell is born"
        );
        assert!(
            runtime.sessions[&seat].restart_in_flight(),
            "{when}: its shell is asked for once"
        );
    }
    runtime
        .land_births()
        .expect("the refusal is said, not failed");
    assert!(
        !runtime.app.session_registry.hand_back_reserved(identity),
        "the refusal aborted the reservation"
    );
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper's pass");
    assert!(
        !runtime.sessions.contains_key(&seat),
        "the pane ends as an exited pane ends"
    );
    assert!(
        runtime.sessions.contains_key(&other),
        "and the tab's other pane stays"
    );
}

/// RED (row 195, review F3, re-review RN4) — **the gone-folder road, end to end**: a resume whose
/// birth found its folder gone and started nothing lands as a pane with no shell, saying so in
/// `diagnostics.log`; the reaper's next turn hands the pane its own shell, asked for with the
/// could-not-resume line, and the record is gone.
///
/// MUTATION (plants `plant-195-gone-folder-landing-marks-nothing.py`,
/// `plant-195-gone-folder-reaper-owes-nothing.py`): the landing not marking the account, or the
/// reaper not queueing the hand-back it is owed, and no shell is asked for.
#[test]
fn a_resume_whose_folder_is_gone_lands_and_is_handed_its_shell_with_the_line() {
    let home = test_support::EndSessionHome::new("row195-gone-road");
    let mut application = a_window_of("row195-gone-road", &home, &[true]);
    let mut runtime = application.runtime();
    let seat = runtime.seats.identity();
    let gone = crate::profiles::GoneFolder {
        folder: PathBuf::from("C:/work/resume-gone"),
        place: crate::profiles::spawn_place(
            crate::profiles::index_of_id(crate::profiles::fallback_profile_id()),
            None,
            &bt_pty::SystemShellEnvironment,
        )
        .place,
    };
    let (wake, heard) = waking();
    let shell = pty_door::request(
        move |_| pty_door::Born {
            session: None,
            folder_gone: true,
        },
        wake,
    )
    .expect("the birth worker starts");
    while !shell.answered() {
        crate::lane::receive(&heard, "the birth's wake");
    }
    let seed = LeafSeed {
        profile: "claude".to_owned(),
        agent: crate::agent_resume::SeedAgent::Resume(resumed_claude("gitbash")),
        ..LeafSeed::default()
    };
    let mut notes = Vec::new();
    {
        // The resume's birth is a reserved child of the pane's session, as `create_leaf_session`
        // reserves one (C1): its landing commits it not started.
        let active = runtime.window.active_tab;
        let registry = &mut runtime.app.session_registry;
        let pane = runtime.window.tabs[active]
            .sessions
            .get_mut(&seat)
            .expect("the pane");
        test_support::admit_session(registry, pane);
        pane.child = crate::PaneChild::Reserved(
            registry
                .reserve_child(
                    pane.identity,
                    bt_workbench::session::ChildPurpose::Spawn,
                    crate::tool_credential::mint_child_credentials(None).fresh,
                    crate::agent_resume::child_program(std::path::Path::new("claude.exe")),
                    Some(crate::agent_resume::resume_as_seed(&resumed_claude(
                        "gitbash",
                    ))),
                )
                .expect("the pane's session takes its child"),
        );
        pane.session.await_shell(
            shell,
            BirthDecision {
                spawn_profile: "claude".to_owned(),
                spawn_place: Some(PathBuf::from("C:/work/resume-gone")),
                unless_gone: Some(Box::new(gone)),
                ..decision()
            },
            &seed,
        );
        let refusal = crate::runtime::panes::land_shell_birth(pane, registry, |line| {
            notes.push(line.to_owned());
        })
        .expect("the landing")
        .refusal;
        assert!(refusal.is_none(), "{refusal:?}");
        assert!(
            pane.session.shell_life().pty().is_none(),
            "nothing was started"
        );
        assert!(
            matches!(pane.child, crate::PaneChild::Committed(_)),
            "the child that never started is committed, its hand-back left for the reaper"
        );
    }
    assert!(
        notes.len() == 1 && notes[0].contains("resume-gone") && notes[0].contains("not resumed"),
        "the landing says so: {notes:?}"
    );
    runtime
        .reap_exited_tabs(Instant::now())
        .expect("the reaper takes its turn");
    assert_eq!(tab_ids(&mut application), [1], "the tab is kept meanwhile");
    let mut runtime = application.runtime();
    assert_eq!(
        runtime.sessions[&seat].agent_record(&runtime.app.session_registry),
        None,
        "the record is gone"
    );
    let pane = runtime.sessions.get_mut(&seat).expect("the pane");
    let shell = pane
        .take_successor()
        .expect("the hand-back's shell is asked for");
    let birth = shell
        .session
        .shell_life()
        .birth()
        .expect("a shell is being born");
    assert_eq!(birth.seed.profile, "gitbash", "the pane's own shell");
    let crate::agent_resume::SeedAgent::CouldNotResume(could) = &birth.seed.agent else {
        panic!(
            "the shell is asked for with the line: {:?}",
            birth.seed.agent
        );
    };
    assert!(
        could.text().contains("Claude Code session 0b9c7e1a"),
        "{}",
        could.text()
    );
}

/// RED (review T-05-05B item 1) — **a record the registry changed is saved even when the pane's
/// frames are spent**: the registry folds a line into the pane's run before any window is asked,
/// so the record has moved whether or not the pane's own allowance lets the line's notification
/// through. A Claude Code pane records conversation `A`; with its frames spent, the person's
/// `/exit` (a `Left`) and a `/clear` into `B` (a switch) each still reach the saved session — its
/// write is scheduled, and the document names what the registry now holds.
///
/// MUTATION: take `arrival.recorded` only after the frame limiter in `crate::deliver_attention`
/// — the throttled line schedules no write and the document keeps `A`.
#[test]
fn a_record_changed_while_the_panes_frames_are_spent_is_still_saved() {
    const A: &str = "1a2b3c4d-0000-4000-8000-00000000000a";
    const B: &str = "1a2b3c4d-0000-4000-8000-00000000000b";
    let payload = |session: &str, event: &str, field: &str, value: &str| {
        serde_json::json!({
            "session_id": session,
            "transcript_path": format!(r"C:\work\agent\{session}.jsonl"),
            "cwd": r"C:\work\agent",
            "hook_event_name": event,
            field: value,
        })
    };
    let left = vec![(
        "SessionEnd",
        payload(A, "SessionEnd", "reason", "prompt_input_exit"),
    )];
    let switch = vec![
        ("SessionEnd", payload(A, "SessionEnd", "reason", "clear")),
        (
            "SessionStart",
            payload(B, "SessionStart", "source", "clear"),
        ),
    ];
    for (name, ending, holds_b) in [("left", left, false), ("switch", switch, true)] {
        let mut leaf = leaf_saying("");
        leaf.session.launch_for_test().program = Some(PathBuf::from("claude.exe"));
        let mut folio = HeadlessFolio::with_tabs(
            &format!("record-throttled-{name}"),
            vec![tab_holding(leaf)],
            0,
        );
        let mut runtime = folio.runtime();
        let seat = runtime.seats.identity();
        let capability = {
            let (pane, registry) = pane_and_registry(&mut runtime, seat);
            commit_a_child_resuming(registry, pane, None)
        };
        let installed = crate::attention_map::installed_rows(
            crate::attention_map::ROWS,
            crate::attention_map::CLAUDE_CODE,
            |_| true,
        );
        let mut sent = 1_000;
        let mut say = |runtime: &mut crate::Runtime<'_, crate::headless::Headless>,
                       lines: &[(&str, serde_json::Value)],
                       now: Instant| {
            let messages = lines
                .iter()
                .map(|(event, payload)| {
                    let mut message = crate::attention_wire::message_for(
                        capability.to_string(),
                        crate::attention_map::CLAUDE_CODE,
                        event,
                        Some(payload),
                    );
                    sent += 1_000;
                    message.sent = Some(sent);
                    message
                })
                .collect();
            let arrivals = crate::resolve_attention(&mut runtime.app.session_registry, messages);
            runtime
                .deliver_arrivals(&arrivals, &installed, now)
                .expect("delivered");
        };
        let names = |runtime: &crate::Runtime<'_, crate::headless::Headless>, id: &str| {
            format!("{:?}", runtime.app.session_store.loaded()).contains(id)
        };
        let start = Instant::now();
        say(
            &mut runtime,
            &[(
                "SessionStart",
                payload(A, "SessionStart", "source", "startup"),
            )],
            start,
        );
        assert!(names(&runtime, A), "{name}: the saved session holds A");
        let later = start + Duration::from_secs(5);
        let active = runtime.window.active_tab;
        let at = runtime.window.tabs[active].sessions[&seat]
            .attention_site()
            .expect("the pane shows its child");
        let attention = runtime
            .app
            .session_registry
            .child_attention_at_mut(at)
            .expect("the child's attention");
        while attention.spend_a_frame(later) {}
        let due = runtime.app.session_store.deadline();
        say(&mut runtime, &ending, later);
        assert_ne!(
            runtime.app.session_store.deadline(),
            due,
            "{name}: the throttled line's record change schedules the write"
        );
        assert!(
            !names(&runtime, A),
            "{name}: the saved session no longer holds A"
        );
        assert_eq!(
            names(&runtime, B),
            holds_b,
            "{name}: and holds what the registry holds"
        );
    }
}
