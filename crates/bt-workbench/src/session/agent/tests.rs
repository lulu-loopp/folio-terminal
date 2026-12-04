//! The run state's pure tests: the note's §5 acceptance cases 6–10, 13, 15–20, 23 and 24's
//! registry half, and I4 (`docs/plans/design/session-identity-2026-12-03.md` §5), each saying
//! what is refused as well as what passes.

use super::*;
use crate::session::{
    Boot, ChildLanding, ChildPhase, ChildPurpose, FreshCredentials, Incarnation, Registry,
    SessionId,
};

/// A line the routing hands in, told apart by its number.
type Line = u32;

fn registry() -> Registry<Line> {
    Registry::new(Boot::from_bits(0xa3c))
}

const CLAUDE: &str = "claude";
const CODEX: &str = "codex";

fn claude() -> ChildProgram {
    ChildProgram::Agent {
        vendor: CLAUDE.to_owned(),
    }
}

/// A session whose first child, running `program` as the resume `seed` asks, is committed.
fn child(
    registry: &mut Registry<Line>,
    program: ChildProgram,
    seed: Option<ResumeSeed>,
) -> (SessionId, Incarnation) {
    let session = registry
        .create(u128::try_from(registry.live.len()).expect("few") + 0x5e55)
        .expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0xa000 + session.0,
                tool: None,
            },
            program,
            seed,
        )
        .expect("reserved");
    let committed = registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    (session, committed.incarnation)
}

fn named(id: &str) -> NamedSession {
    NamedSession {
        id: id.to_owned(),
        cwd: format!("/work/{id}"),
        home: None,
        launch: None,
    }
}

fn line(vendor: &str, says: LineSays, sent: u64) -> HookLine {
    let conversation = match &says {
        LineSays::Started(named) | LineSays::Turn(named) => Some(named.id.clone()),
        LineSays::Ended { id, .. } => Some(id.clone()),
        LineSays::EndedUnsaid | LineSays::Other => None,
    };
    HookLine {
        vendor: vendor.to_owned(),
        says,
        command: None,
        sent: Some(SendStamp::from_ticks(sent)),
        conversation,
    }
}

fn start(id: &str, sent: u64) -> HookLine {
    line(CLAUDE, LineSays::Started(named(id)), sent)
}

fn turn(id: &str, sent: u64) -> HookLine {
    line(CLAUDE, LineSays::Turn(named(id)), sent)
}

fn moved(id: &str, sent: u64) -> HookLine {
    line(
        CLAUDE,
        LineSays::Ended {
            how: ConversationEnd::Moved,
            id: id.to_owned(),
        },
        sent,
    )
}

fn left(id: &str, sent: u64) -> HookLine {
    line(
        CLAUDE,
        LineSays::Ended {
            how: ConversationEnd::Left,
            id: id.to_owned(),
        },
        sent,
    )
}

/// The line, said from inside shell command `number`.
fn in_command(number: u64, mut hook: HookLine) -> HookLine {
    hook.command = Some(number);
    hook
}

fn hear(
    registry: &mut Registry<Line>,
    (session, incarnation): (SessionId, Incarnation),
    lines: Vec<HookLine>,
) -> HeardLines<Line> {
    let lines = lines
        .into_iter()
        .enumerate()
        .map(|(index, hook)| (u32::try_from(index).expect("few"), hook))
        .collect();
    registry.hear(session, incarnation, lines)
}

/// Command `number`'s mark (id `10 * number`), executed, and finished when `finished`.
fn command(number: u64, finished: bool) -> ObservedMark {
    ObservedMark {
        mark: 10 * number,
        number: Some(number),
        executed: true,
        finished,
    }
}

fn observe(
    registry: &mut Registry<Line>,
    (session, incarnation): (SessionId, Incarnation),
    marks: &[ObservedMark],
) -> HeardLines<Line> {
    registry.observe_commands(session, incarnation, marks)
}

fn record_id(
    registry: &Registry<Line>,
    (session, incarnation): (SessionId, Incarnation),
) -> Option<String> {
    registry
        .record(session, incarnation)
        .map(|record| record.resume_id)
}

fn run(registry: &Registry<Line>, (session, incarnation): (SessionId, Incarnation)) -> Option<u32> {
    registry.run(session, incarnation).map(AgentEpoch::get)
}

/// The run's conversations as the fold reads them: `(id, started, closed at, foreign)`.
fn spans(
    registry: &Registry<Line>,
    (session, incarnation): (SessionId, Incarnation),
) -> Vec<(String, u64, Option<u64>, bool)> {
    registry
        .agent(session, incarnation)
        .and_then(AgentState::fold)
        .map(|fold| {
            fold.spans
                .iter()
                .map(|span| {
                    (
                        span.id.clone(),
                        span.started.ticks(),
                        span.closed.map(|(_, at)| at.ticks()),
                        span.foreign,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn places(heard: &HeardLines<Line>) -> Vec<LinePlace> {
    heard.delivered.iter().map(|heard| heard.place).collect()
}

/// **Case 6** — hook then OSC, and OSC then hook, in one scope: one run each time; the OSC run is
/// anonymous until the hook's conversation adopts it.
#[test]
fn a_hook_and_an_osc_row_in_one_scope_make_one_run_in_either_order() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(&mut registry, pane, vec![start("A", 10)]);
    assert_eq!(run(&registry, pane), Some(1));
    assert_eq!(
        registry.osc_row(pane.0, pane.1, None),
        LinePlace::Scope(RunScope::Child)
    );
    assert_eq!(
        run(&registry, pane),
        Some(1),
        "the hook's run absorbs the row"
    );

    let other = child(&mut registry, claude(), None);
    registry.osc_row(other.0, other.1, None);
    assert_eq!(
        run(&registry, other),
        Some(1),
        "the row opens an anonymous run"
    );
    assert_eq!(
        record_id(&registry, other),
        None,
        "an anonymous run names nothing"
    );
    let heard = hear(&mut registry, other, vec![turn("A", 10)]);
    assert!(heard.record_changed);
    assert_eq!(run(&registry, other), Some(1), "adopted, not a second run");
    assert_eq!(record_id(&registry, other).as_deref(), Some("A"));
}

/// **Case 7** — two same-program agents in one scope: the second start is foreign, its end does
/// not end the run, and its id never reaches the record.
#[test]
fn a_second_agent_in_the_scope_is_foreign_and_its_end_ends_nothing() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(&mut registry, pane, vec![start("A", 1), turn("A", 5)]);
    hear(&mut registry, pane, vec![start("B", 10), turn("B", 12)]);
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
    hear(&mut registry, pane, vec![left("B", 20)]);
    assert_eq!(run(&registry, pane), Some(1), "a foreign end ends no run");
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
    assert_eq!(
        spans(&registry, pane),
        vec![
            ("A".to_owned(), 1, None, false),
            ("B".to_owned(), 10, Some(20), true)
        ]
    );
}

/// **Case 8** — `/clear`: `Moved` then the new start, and the new start then `Moved`: one run,
/// its conversation the new one.
///
/// MUTATION (plant-05-05b-P4): a `Moved` ends the run as a `Left` does, so the conversation a
/// `/clear` or `/resume` moves to opens a new run — the run number goes red.
#[test]
fn a_clear_in_either_order_keeps_the_run_and_moves_the_record() {
    for order in [
        vec![start("A", 1), moved("A", 10), start("B", 12)],
        vec![start("A", 1), start("B", 12), moved("A", 10)],
    ] {
        let mut registry = registry();
        let pane = child(&mut registry, claude(), None);
        for hook in order {
            hear(&mut registry, pane, vec![hook]);
        }
        assert_eq!(run(&registry, pane), Some(1));
        assert_eq!(record_id(&registry, pane).as_deref(), Some("B"));
    }
}

/// **Case 9** — stale lines: once `A` has ended `Left`, a late line of `A` sent before that end,
/// or ambiguous with it, opens nothing; a start of the same conversation sent after it opens the
/// next run — no conversation is banned.
///
/// MUTATION (plant-05-05b-P3): ban a conversation id once it has ended `Left` — the last
/// assertions go red.
#[test]
fn a_late_line_of_a_left_conversation_opens_nothing_and_no_id_is_banned() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(&mut registry, pane, vec![start("A", 1), left("A", 20)]);
    assert_eq!(run(&registry, pane), None, "Left ends the run");
    assert_eq!(record_id(&registry, pane), None);
    for late in [turn("A", 15), turn("A", 21)] {
        let heard = hear(&mut registry, pane, vec![late]);
        assert_eq!(places(&heard), vec![LinePlace::Pane]);
        assert_eq!(run(&registry, pane), None, "a stale line opens nothing");
    }
    hear(&mut registry, pane, vec![start("A", 30)]);
    assert_eq!(
        run(&registry, pane),
        Some(2),
        "the same conversation, a new run"
    );
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
}

/// **Case 10** — a connection bound to an ended run is refused for good; a connection made with
/// no run open is a program in the pane; one made, or waiting, when a run opens binds to that run.
#[test]
fn a_connection_binds_to_one_run_and_never_rebinds() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let early = registry.connect(pane.0, pane.1).expect("a running child");
    assert_eq!(
        registry.connection(early),
        ConnectionStanding::ProgramInPane
    );
    hear(&mut registry, pane, vec![start("A", 1)]);
    let first = registry.run(pane.0, pane.1).expect("a run");
    assert_eq!(registry.connection(early), ConnectionStanding::Run(first));
    hear(&mut registry, pane, vec![left("A", 10)]);
    assert_eq!(registry.connection(early), ConnectionStanding::Gone);
    let stale = registry.connect(pane.0, pane.1).expect("a running child");
    assert_eq!(
        registry.connection(stale),
        ConnectionStanding::ProgramInPane
    );
    hear(&mut registry, pane, vec![start("B", 20)]);
    let second = registry.run(pane.0, pane.1).expect("a new run");
    assert_ne!(first, second);
    assert_eq!(registry.connection(stale), ConnectionStanding::Run(second));
    assert_eq!(
        registry.connection(early),
        ConnectionStanding::Gone,
        "a bound connection never rebinds"
    );
    assert_eq!(
        registry.child_exited(pane.0, pane.1, ExitCause::Own),
        crate::session::ExitAnswer::Exited
    );
    assert_eq!(registry.connection(stale), ConnectionStanding::Gone);
    assert_eq!(
        registry.connect(pane.0, pane.1),
        None,
        "an ended child connects nothing"
    );
}

/// **Case 13** — an incarnation whose runs have reached the limit opens no run, and so names no
/// record.
#[test]
fn a_child_at_the_run_limit_opens_no_run() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    registry
        .live
        .get_mut(&pane.0)
        .and_then(|live| live.current.as_mut())
        .expect("current")
        .agent
        .last_epoch = u32::MAX;
    hear(&mut registry, pane, vec![start("A", 1)]);
    assert_eq!(run(&registry, pane), None);
    assert_eq!(record_id(&registry, pane), None);
}

/// **Case 15** — run X in command 1, then `claude --resume X` in command 2: a new run opens, and
/// command 1's delayed end of X ends nothing.
#[test]
fn the_same_conversation_in_the_next_command_is_a_new_run() {
    let mut registry = registry();
    let pane = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, pane, &[command(1, false)]);
    hear(&mut registry, pane, vec![in_command(1, start("X", 1))]);
    assert_eq!(run(&registry, pane), Some(1));
    observe(&mut registry, pane, &[command(1, true), command(2, false)]);
    assert_eq!(run(&registry, pane), None, "command 1's end ends its run");
    hear(&mut registry, pane, vec![in_command(2, start("X", 30))]);
    assert_eq!(run(&registry, pane), Some(2));
    let late = hear(&mut registry, pane, vec![in_command(1, left("X", 20))]);
    assert_eq!(places(&late), vec![LinePlace::Pane]);
    assert_eq!(
        run(&registry, pane),
        Some(2),
        "command 1's end ends nothing now"
    );
    assert_eq!(record_id(&registry, pane).as_deref(), Some("X"));
}

/// **Case 16** — A → B → A in one agent process, fully delayed: stamps A 1, `Moved(A)` 10, B 12,
/// `Moved(B)` 20, A 22, delivered as 1, 12, 20, 22, 10.
#[test]
fn a_to_b_to_a_folds_to_two_spans_of_a_whatever_the_delivery() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    for hook in [
        start("A", 1),
        start("B", 12),
        moved("B", 20),
        start("A", 22),
    ] {
        hear(&mut registry, pane, vec![hook]);
    }
    assert_eq!(
        spans(&registry, pane),
        vec![
            ("A".to_owned(), 1, None, false),
            ("B".to_owned(), 12, Some(20), true)
        ],
        "before the last line: B foreign, A at 22 a restatement"
    );
    hear(&mut registry, pane, vec![moved("A", 10)]);
    assert_eq!(
        spans(&registry, pane),
        vec![
            ("A".to_owned(), 1, Some(10), false),
            ("B".to_owned(), 12, Some(20), false),
            ("A".to_owned(), 22, None, false)
        ]
    );
    assert_eq!(run(&registry, pane), Some(1));
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
}

/// **Case 17** — an end nobody is known to have chosen ends no run; the scope's end does.
#[test]
fn an_unsaid_end_ends_no_run_and_the_commands_end_does() {
    let mut registry = registry();
    let pane = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, pane, &[command(1, false)]);
    hear(&mut registry, pane, vec![in_command(1, start("A", 1))]);
    hear(
        &mut registry,
        pane,
        vec![in_command(1, line(CLAUDE, LineSays::EndedUnsaid, 5))],
    );
    assert_eq!(run(&registry, pane), Some(1));
    let ended = observe(&mut registry, pane, &[command(1, true)]);
    assert!(ended.record_changed);
    assert_eq!(run(&registry, pane), None);
    assert_eq!(record_id(&registry, pane), None);
}

/// **Case 18** — command 1's first start, carrying command 1's number, delivered while command 2
/// runs: pane-level, and no run in command 2.
///
/// MUTATION (plant-05-05b-P1): place a hook line in the command running when it arrives instead of
/// the command its number names — the line opens a run in command 2 and goes red.
#[test]
fn a_start_naming_an_ended_command_opens_nothing_in_the_next() {
    let mut registry = registry();
    let pane = child(&mut registry, ChildProgram::Shell, None);
    observe(
        &mut registry,
        pane,
        &[command(1, false), command(1, true), command(2, false)],
    );
    let heard = hear(&mut registry, pane, vec![in_command(1, start("A", 1))]);
    assert_eq!(places(&heard), vec![LinePlace::Pane]);
    assert_eq!(run(&registry, pane), None);
    let numberless = hear(&mut registry, pane, vec![start("B", 2)]);
    assert_eq!(
        places(&numberless),
        vec![LinePlace::Pane],
        "a line with no number is pane-level"
    );
    assert_eq!(run(&registry, pane), None);
}

/// **Case 18a** — the hook overtakes the terminal: command 2's first hook, carrying 2, arrives
/// before command 2's mark is parsed. It is held and opens nothing in command 1; it opens command
/// 2's run when mark 2 is parsed; with mark 3 parsed and no mark 2, it goes to pane level. The
/// hold keeps the newest [`HELD_BOUND`] lines.
#[test]
fn a_hook_ahead_of_its_mark_is_held_until_the_mark_or_a_later_one() {
    let mut registry = registry();
    let pane = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, pane, &[command(1, false)]);
    let heard = hear(&mut registry, pane, vec![in_command(2, start("B", 5))]);
    assert!(heard.delivered.is_empty(), "held");
    assert_eq!(run(&registry, pane), None, "nothing opens in command 1");
    let released = observe(&mut registry, pane, &[command(1, true), command(2, false)]);
    assert_eq!(
        places(&released),
        vec![LinePlace::Scope(RunScope::Command(20))]
    );
    assert_eq!(run(&registry, pane), Some(1));
    assert_eq!(record_id(&registry, pane).as_deref(), Some("B"));

    let other = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, other, &[command(1, false)]);
    hear(&mut registry, other, vec![in_command(2, start("B", 5))]);
    let skipped = observe(&mut registry, other, &[command(1, true), command(3, false)]);
    assert_eq!(places(&skipped), vec![LinePlace::Pane]);
    assert_eq!(run(&registry, other), None);

    let full = child(&mut registry, ChildProgram::Shell, None);
    let lines = (0..=HELD_BOUND)
        .map(|sent| in_command(5, turn("C", u64::try_from(sent).expect("few"))))
        .collect();
    let heard = hear(&mut registry, full, lines);
    assert_eq!(
        places(&heard),
        vec![LinePlace::Pane],
        "the oldest goes past the bound"
    );
    assert_eq!(heard.delivered[0].line, 0);
    assert_eq!(
        registry.agent(full.0, full.1).map(AgentState::held),
        Some(HELD_BOUND)
    );
}

/// **Case 18b** — a start one tick after a `Moved` is ambiguous, so foreign.
///
/// MUTATION (plant-05-05b-P2): let a start at or after a `Moved`'s tick become current
/// (`clearly_after` answering `>=` the stamp itself) — the record moves to B and goes red.
#[test]
fn a_start_one_tick_after_a_move_is_foreign() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(
        &mut registry,
        pane,
        vec![start("A", 1), moved("A", 10), start("B", 11)],
    );
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
    assert!(spans(&registry, pane).contains(&("B".to_owned(), 11, None, true)));
}

/// **Case 18c** — starts of X and Y stamped the same tick open no run; a later turn naming Y makes
/// Y current and X foreign. In a second run the scope ends first: both go to pane level and no
/// record is written.
///
/// MUTATION (plant-05-05b-P2b): drop the competing-start rule (`candidates`), so the first start
/// becomes current — the first assertion goes red.
#[test]
fn competing_starts_wait_for_a_line_naming_one_of_them() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(&mut registry, pane, vec![start("X", 5), start("Y", 5)]);
    assert_eq!(run(&registry, pane), None);
    assert_eq!(record_id(&registry, pane), None);
    hear(&mut registry, pane, vec![turn("Y", 10)]);
    assert_eq!(run(&registry, pane), Some(1));
    assert_eq!(record_id(&registry, pane).as_deref(), Some("Y"));
    assert!(spans(&registry, pane).contains(&("X".to_owned(), 5, None, true)));

    let shell = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, shell, &[command(1, false)]);
    hear(
        &mut registry,
        shell,
        vec![in_command(1, start("X", 5)), in_command(1, start("Y", 6))],
    );
    observe(&mut registry, shell, &[command(1, true)]);
    assert_eq!(run(&registry, shell), None);
    assert_eq!(record_id(&registry, shell), None);
    assert!(spans(&registry, shell).is_empty());

    // Delivered apart, the first start opens the run; the second takes the record back off it.
    let apart = child(&mut registry, claude(), None);
    hear(&mut registry, apart, vec![start("X", 5)]);
    assert_eq!(record_id(&registry, apart).as_deref(), Some("X"));
    hear(&mut registry, apart, vec![start("Y", 6)]);
    assert_eq!(record_id(&registry, apart), None);
}

/// **Case 19, the registry's half** — an OSC row parsed while a command ran, delivered after that
/// command ended: its scope is retired, so it is pane-level and opens nothing.
#[test]
fn an_osc_row_of_an_ended_command_opens_nothing() {
    let mut registry = registry();
    let pane = child(&mut registry, ChildProgram::Shell, None);
    observe(
        &mut registry,
        pane,
        &[command(1, false), command(1, true), command(2, false)],
    );
    assert_eq!(registry.osc_row(pane.0, pane.1, Some(10)), LinePlace::Pane);
    assert_eq!(run(&registry, pane), None);
    assert_eq!(registry.osc_row(pane.0, pane.1, None), LinePlace::Pane);
    assert_eq!(
        registry.osc_row(pane.0, pane.1, Some(20)),
        LinePlace::Scope(RunScope::Command(20))
    );
    assert_eq!(run(&registry, pane), Some(1));
}

/// **Case 20** — a crossed `/clear`; a foreign start sent before the `Moved` and delivered after
/// it stays foreign; a `Moved` that never comes leaves the record on A; restatements open no span;
/// a turn naming a conversation with no start heard opens its span.
///
/// MUTATION: open a new span for a restatement of the current conversation (a `/resume` of the
/// same conversation) — the span count goes red.
#[test]
fn the_fold_orders_a_crossed_clear_and_keeps_restatements_in_one_span() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    for hook in [start("A", 1), start("B", 12), start("F", 5), moved("A", 10)] {
        hear(&mut registry, pane, vec![hook]);
    }
    assert_eq!(record_id(&registry, pane).as_deref(), Some("B"));
    assert!(spans(&registry, pane).contains(&("F".to_owned(), 5, None, true)));

    let never = child(&mut registry, claude(), None);
    hear(
        &mut registry,
        never,
        vec![start("A", 1), start("A", 3), turn("A", 6), start("B", 12)],
    );
    assert_eq!(record_id(&registry, never).as_deref(), Some("A"));
    assert_eq!(
        spans(&registry, never),
        vec![
            ("A".to_owned(), 1, None, false),
            ("B".to_owned(), 12, None, true)
        ],
        "a compaction, a resume of the same id and a turn are restatements"
    );
    assert_eq!(run(&registry, never), Some(1));

    let turn_only = child(&mut registry, claude(), None);
    hear(&mut registry, turn_only, vec![turn("X", 4)]);
    assert_eq!(
        spans(&registry, turn_only),
        vec![("X".to_owned(), 4, None, false)]
    );
    assert_eq!(record_id(&registry, turn_only).as_deref(), Some("X"));
}

/// **The fourth pass's limitation** — an end ambiguous with its conversation's start ends
/// nothing: it cannot be shown to be that start's.
#[test]
fn an_end_ambiguous_with_its_start_ends_nothing() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(&mut registry, pane, vec![start("A", 10), left("A", 11)]);
    assert_eq!(run(&registry, pane), Some(1));
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
}

/// **An agent pane hears its own vendor only**, and a line no clock stamped orders nothing.
#[test]
fn another_vendor_and_an_unstamped_line_are_pane_level() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let codex = line(CODEX, LineSays::Started(named("C")), 1);
    let mut unstamped = start("A", 0);
    unstamped.sent = None;
    let heard = hear(&mut registry, pane, vec![codex, unstamped]);
    assert_eq!(places(&heard), vec![LinePlace::Pane, LinePlace::Pane]);
    assert_eq!(run(&registry, pane), None);
}

/// **The log keeps its last [`LOG_BOUND`] entries**; a line sent before the checkpoint can no
/// longer be placed, and is counted.
#[test]
fn a_line_older_than_the_checkpoint_is_unplaceable() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let turns = (0..=u64::try_from(LOG_BOUND).expect("few"))
        .map(|at| turn("A", 10 + 10 * at))
        .collect();
    hear(&mut registry, pane, turns);
    let heard = hear(&mut registry, pane, vec![turn("A", 5)]);
    assert_eq!(places(&heard), vec![LinePlace::Pane]);
    assert_eq!(
        registry
            .agent(pane.0, pane.1)
            .map(|agent| agent.unplaceable),
        Some(1)
    );
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
}

/// **I4** — an agent's end ends its run's access, and the shell lives on: the run is gone, the
/// child's capability still answers.
#[test]
fn an_ended_run_resolves_to_no_agent_and_the_incarnation_stands() {
    let mut registry = registry();
    let pane = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, pane, &[command(1, false)]);
    hear(&mut registry, pane, vec![in_command(1, start("A", 1))]);
    let connection = registry.connect(pane.0, pane.1).expect("running");
    assert!(matches!(
        registry.connection(connection),
        ConnectionStanding::Run(_)
    ));
    hear(&mut registry, pane, vec![in_command(1, left("A", 9))]);
    assert_eq!(run(&registry, pane), None);
    assert_eq!(registry.connection(connection), ConnectionStanding::Gone);
    let capability = crate::session::AttentionCap(0xa000 + pane.0.0);
    assert_eq!(
        registry.by_attention(capability).map(|found| found.phase),
        Some(ChildPhase::Current)
    );
}

fn resume(id: &str, hand_back: Option<&str>) -> ResumeSeed {
    ResumeSeed {
        record: AgentRecord {
            vendor: CLAUDE.to_owned(),
            resume_id: id.to_owned(),
            cwd: "/filed".to_owned(),
            home: None,
            launch: Some(AgentLaunch {
                args: vec!["--model".to_owned(), "opus".to_owned()],
                dropped: Vec::new(),
                unread: false,
            }),
        },
        hand_back: hand_back.map(str::to_owned),
    }
}

/// **A resume's record is the run's first facts**: the record stands from the reservation, a
/// hook of its vendor moves only its id (a `/clear`), and its folder and launch stay the ones the
/// session was filed under.
#[test]
fn a_resumes_record_keeps_its_folder_and_launch_across_its_runs_conversations() {
    let mut registry = registry();
    let pane = child(
        &mut registry,
        ChildProgram::Shell,
        Some(resume("R", Some("pwsh"))),
    );
    assert_eq!(
        registry.program(pane.0, pane.1),
        Some(&claude()),
        "a resume is its vendor's agent whatever its program is called"
    );
    assert_eq!(record_id(&registry, pane).as_deref(), Some("R"));
    assert_eq!(registry.hand_back_profile(pane.0, pane.1), Some("pwsh"));
    hear(
        &mut registry,
        pane,
        vec![start("R", 1), moved("R", 10), start("S", 12)],
    );
    let record = registry.record(pane.0, pane.1).expect("a record");
    assert_eq!(record.resume_id, "S");
    assert_eq!(record.cwd, "/filed");
    assert_eq!(record.launch, resume("R", None).record.launch);
}

/// **What a resumed child's own end asks**: one that spoke hands its shell back in the resumed
/// folder; one that never spoke hands it back saying which session did not come back; the
/// system's end keeps everything.
#[test]
fn a_resumed_childs_end_hands_back_its_shell() {
    let mut registry = registry();
    let spoke = child(&mut registry, claude(), Some(resume("R", Some("pwsh"))));
    hear(&mut registry, spoke, vec![line(CLAUDE, LineSays::Other, 1)]);
    registry.child_exited(spoke.0, spoke.1, ExitCause::Own);
    assert_eq!(
        registry.take_effect(spoke.0, spoke.1),
        Some(ChildEnd::HandBack {
            profile: Some("pwsh".to_owned()),
            cwd: "/filed".to_owned(),
            failed: None,
        })
    );
    assert_eq!(record_id(&registry, spoke), None, "its record ended");

    let silent = child(&mut registry, claude(), Some(resume("R", None)));
    hear(
        &mut registry,
        silent,
        vec![line(CLAUDE, LineSays::EndedUnsaid, 1)],
    );
    registry.child_exited(silent.0, silent.1, ExitCause::Own);
    assert_eq!(
        registry.take_effect(silent.0, silent.1),
        Some(ChildEnd::HandBack {
            profile: None,
            cwd: "/filed".to_owned(),
            failed: Some(NotResumed {
                vendor: CLAUDE.to_owned(),
                id: "R".to_owned(),
            }),
        })
    );

    let kept = child(&mut registry, claude(), Some(resume("R", None)));
    registry.child_exited(kept.0, kept.1, ExitCause::System);
    assert_eq!(
        registry.take_effect(kept.0, kept.1),
        Some(ChildEnd::Unchanged)
    );
    assert_eq!(
        record_id(&registry, kept).as_deref(),
        Some("R"),
        "kept for the next start"
    );

    let typed = child(&mut registry, claude(), None);
    hear(&mut registry, typed, vec![start("A", 1)]);
    registry.child_exited(typed.0, typed.1, ExitCause::Own);
    assert_eq!(
        registry.take_effect(typed.0, typed.1),
        Some(ChildEnd::Cleared)
    );
}

/// **Case 23** — a resume whose folder was gone: no child, `NotStarted` committed, and the record
/// carried into the effect — the hand-back with *could not resume*, taken once.
#[test]
fn a_resume_not_started_leaves_its_hand_back_once() {
    let mut registry = registry();
    let session = registry.create(0x23).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0x2301,
                tool: None,
            },
            claude(),
            Some(resume("R", Some("bash"))),
        )
        .expect("reserved");
    let commit = registry
        .commit_child(token, ChildLanding::NotStarted)
        .expect("committed");
    assert!(!registry.resume_runs(session, commit.incarnation));
    assert_eq!(
        registry.take_effect(session, commit.incarnation),
        Some(ChildEnd::HandBack {
            profile: Some("bash".to_owned()),
            cwd: "/filed".to_owned(),
            failed: Some(NotResumed {
                vendor: CLAUDE.to_owned(),
                id: "R".to_owned(),
            }),
        })
    );
    assert_eq!(registry.take_effect(session, commit.incarnation), None);
}

/// **Case 24, the registry's half** — the hand-back is its reservation: held while the shell is
/// being born, and gone with its abort.
#[test]
fn a_hand_back_is_its_reservation() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), Some(resume("R", Some("pwsh"))));
    registry.child_exited(pane.0, pane.1, ExitCause::Own);
    assert!(!registry.hand_back_reserved(pane.0));
    let token = registry
        .reserve_child(
            pane.0,
            ChildPurpose::HandBack,
            FreshCredentials {
                attention: 0x2402,
                tool: None,
            },
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    assert!(registry.hand_back_reserved(pane.0));
    registry.abort_child(token).expect("aborted");
    assert!(!registry.hand_back_reserved(pane.0));
}

/// **A stand-in is no resume**: a child that landed as the stand-in for a resume that would not
/// start keeps no record and is read as a shell.
#[test]
fn a_stand_in_carries_no_resume() {
    let mut registry = registry();
    let session = registry.create(0x51).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0x5101,
                tool: None,
            },
            claude(),
            Some(resume("R", None)),
        )
        .expect("reserved");
    let commit = registry
        .commit_child(token, ChildLanding::StoodIn)
        .expect("committed");
    assert!(!registry.is_resumed(session, commit.incarnation));
    assert_eq!(registry.record(session, commit.incarnation), None);
    assert_eq!(
        registry.program(session, commit.incarnation),
        Some(&ChildProgram::Shell)
    );
}

/// **A dead child's lines write nothing**: a line heard for a child committed ended is pane-level
/// and no record follows from it.
///
/// MUTATION (plant-05-05b-P5): let `hear` reach a child that is not running — the record goes
/// red.
#[test]
fn a_line_of_a_dead_child_writes_no_record() {
    let mut registry = registry();
    let session = registry.create(0xdead).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0xde01,
                tool: None,
            },
            claude(),
            None,
        )
        .expect("reserved");
    let commit = registry
        .commit_child(
            token,
            ChildLanding::Exited {
                cause: ExitCause::Own,
            },
        )
        .expect("committed");
    let heard = registry.hear(session, commit.incarnation, vec![(0, start("A", 1))]);
    assert_eq!(places(&heard), vec![LinePlace::Pane]);
    assert!(!heard.record_changed);
    assert_eq!(registry.record(session, commit.incarnation), None);
}

/// **Review T-05-05B item 2** — the same lines reach the same state however the endpoint
/// batched them: `Start(A, 1)`, `Left(A, 10)`, `Start(A, 20)` heard in one wake, in three, and
/// released together from the held queue all leave run 2 recording `A`. A start ambiguous with
/// the `Left` is dropped with the ended run in a batch as it is in a later wake.
///
/// MUTATION: drop the log after a `Left` in `AgentState::settle_once` (no carried events) — the
/// batched and the released orders open no second run and go red.
#[test]
fn a_left_and_a_later_start_in_one_hearing_reach_what_separate_hearings_reach() {
    let lines = || vec![start("A", 1), left("A", 10), start("A", 20)];
    let mut registry = registry();

    let batched = child(&mut registry, claude(), None);
    hear(&mut registry, batched, lines());
    let split = child(&mut registry, claude(), None);
    for line in lines() {
        hear(&mut registry, split, vec![line]);
    }
    for pane in [batched, split] {
        assert_eq!(run(&registry, pane), Some(2), "the second run is open");
        assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
    }

    let shell = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, shell, &[command(1, false)]);
    let held = hear(
        &mut registry,
        shell,
        lines()
            .into_iter()
            .map(|line| in_command(2, line))
            .collect(),
    );
    assert!(held.delivered.is_empty(), "held for command 2");
    observe(&mut registry, shell, &[command(1, true), command(2, false)]);
    assert_eq!(run(&registry, shell), Some(2), "released together");
    assert_eq!(record_id(&registry, shell).as_deref(), Some("A"));

    let ambiguous = child(&mut registry, claude(), None);
    hear(
        &mut registry,
        ambiguous,
        vec![start("A", 1), left("A", 10), start("B", 11)],
    );
    assert_eq!(
        run(&registry, ambiguous),
        None,
        "a start one tick after the end"
    );
    assert_eq!(record_id(&registry, ambiguous), None);
}

/// **Review T-05-05B, second pass** — a `Left` folded into the log's checkpoint does not take
/// the events after it along: `Start(A)`, `Left(A)`, a clearly later `Start(B)`, then more
/// than [`LOG_BOUND`] ends naming conversations nobody started, leave run 2 recording `B` —
/// heard in one wake, and released together from the held queue.
///
/// MUTATION: compact past the checkpoint's `Left` in `RunSlot::compact_to_bound` — `B` is
/// folded into the ended run's checkpoint, no second run opens, and both roads go red.
#[test]
fn a_start_after_a_left_survives_a_batch_longer_than_the_log() {
    let lines = || {
        let mut lines = vec![start("A", 1), left("A", 10), start("B", 20)];
        lines.extend((0..LOG_BOUND as u64).map(|i| moved(&format!("X{i}"), 30 + i)));
        lines
    };
    let mut registry = registry();

    let batched = child(&mut registry, claude(), None);
    hear(&mut registry, batched, lines());
    assert_eq!(run(&registry, batched), Some(2), "one wake opens run 2");
    assert_eq!(record_id(&registry, batched).as_deref(), Some("B"));

    let shell = child(&mut registry, ChildProgram::Shell, None);
    observe(&mut registry, shell, &[command(1, false)]);
    let held = hear(
        &mut registry,
        shell,
        lines()
            .into_iter()
            .map(|line| in_command(2, line))
            .collect(),
    );
    assert!(held.delivered.is_empty(), "held for command 2");
    observe(&mut registry, shell, &[command(1, true), command(2, false)]);
    assert_eq!(run(&registry, shell), Some(2), "the release opens run 2");
    assert_eq!(record_id(&registry, shell).as_deref(), Some("B"));
}

/// **Review T-05-05B item 4** — the two-tick rule holds for an end of a foreign conversation
/// as for the current one: an end at its start's tick or one tick later closes nothing, two
/// ticks later closes it; a current conversation's end follows the same three cases.
///
/// MUTATION: drop `clearly_after` from `Fold::ends`'s foreign branch — the equal and one-tick
/// foreign ends close `B` and go red.
#[test]
fn an_end_closes_a_foreign_or_current_conversation_only_two_ticks_after_its_start() {
    for (offset, closes) in [(0, false), (1, false), (2, true)] {
        let mut registry = registry();
        let pane = child(&mut registry, claude(), None);
        hear(
            &mut registry,
            pane,
            vec![start("A", 1), start("B", 10), left("B", 10 + offset)],
        );
        let foreign = spans(&registry, pane)
            .into_iter()
            .find(|(id, ..)| id == "B")
            .expect("B is a foreign span");
        assert!(foreign.3, "B is foreign");
        assert_eq!(
            foreign.2,
            closes.then_some(10 + offset),
            "a foreign end {offset} tick(s) after its start"
        );
        assert_eq!(run(&registry, pane), Some(1), "A's run stands");

        let current = child(&mut registry, claude(), None);
        hear(
            &mut registry,
            current,
            vec![start("A", 10), left("A", 10 + offset)],
        );
        assert_eq!(
            run(&registry, current),
            (!closes).then_some(1),
            "a current end {offset} tick(s) after its start"
        );
    }
}

/// **Review T-05-05B item 5** — a system end ends the live run and keeps its record: after a
/// recognised run with a bound connection exits by the system's hand, the record stays for the
/// next start, no run is open, the connection is gone, and the effect is taken once.
///
/// MUTATION: return before ending the slot for `ExitCause::System` in `AgentState::ended_by` —
/// the run stays open and goes red.
#[test]
fn a_system_end_keeps_the_record_and_ends_the_run() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    hear(&mut registry, pane, vec![start("A", 1)]);
    let connection = registry.connect(pane.0, pane.1).expect("running");
    assert!(matches!(
        registry.connection(connection),
        ConnectionStanding::Run(_)
    ));
    assert_eq!(
        registry.child_exited(pane.0, pane.1, ExitCause::System),
        crate::session::ExitAnswer::Exited
    );
    assert_eq!(run(&registry, pane), None, "no open run");
    assert_eq!(registry.connection(connection), ConnectionStanding::Gone);
    assert_eq!(
        record_id(&registry, pane).as_deref(),
        Some("A"),
        "kept for the next start"
    );
    assert_eq!(
        registry.take_effect(pane.0, pane.1),
        Some(ChildEnd::Unchanged)
    );
    assert_eq!(registry.take_effect(pane.0, pane.1), None, "taken once");
    assert_eq!(record_id(&registry, pane).as_deref(), Some("A"));
}

// ── A4: whose a wait is, and a run's end (the note's §2.9; §5 cases 21 and 22) ──────────────

use crate::attention::{
    ClearClass, ClearReason, ClearSelector, Event as Attend, Outcome, Places, Reach, Site, State,
    WaitKind, WaitOwner, WaitSlot,
};

fn owners(heard: &HeardLines<Line>) -> Vec<WaitOwner> {
    heard.delivered.iter().map(|heard| heard.owner).collect()
}

/// A permission request from the run's agent, naming no conversation, as Claude Code's
/// `PermissionRequest` reaches the registry.
fn asks(sent: u64) -> HookLine {
    line(CLAUDE, LineSays::Other, sent)
}

fn epoch(number: u32) -> WaitOwner {
    WaitOwner::Run(AgentEpoch::from_number(number))
}

fn site((session, incarnation): (SessionId, Incarnation)) -> Site {
    Site {
        session,
        incarnation,
    }
}

fn wait(owner: WaitOwner) -> Attend {
    Attend::StrongWait {
        owner,
        slot: WaitSlot::Level(WaitKind::Permission),
    }
}

/// A `SessionEnd`'s clear, as the shipped row maps one: every wait of `owner`'s.
fn session_end(owner: WaitOwner) -> Attend {
    Attend::StrongClear {
        owner,
        selector: ClearSelector::All,
        class: ClearClass::Boundary,
        reason: ClearReason::SessionEnd,
        begins_turn: false,
    }
}

fn attend_to(
    registry: &mut Registry<Line>,
    child: (SessionId, Incarnation),
    event: Attend,
    now: std::time::Instant,
) -> Outcome {
    registry
        .attend(
            site(child),
            Reach::Nothing,
            event,
            &mut Places::default(),
            now,
        )
        .expect("a committed child")
}

fn standing(registry: &Registry<Line>, child: (SessionId, Incarnation)) -> State {
    registry
        .child_attention_at(site(child))
        .expect("a committed child")
        .held_ledger()
        .state()
}

/// RED (A4; the note's §2.9) — **whose each line is, after the hearing's fold**: the run's agent's
/// lines are the run's — a request naming no conversation, a turn naming the run's own — and a
/// foreign agent's start and end are the pane's; in one hearing that ends a run and opens the
/// next, a line before the `Left` is the first run's and one after it the second's.
///
/// MUTATION: answer `Run` for a line naming a foreign conversation (`run_owner` ignoring the
/// span's `foreign`) and the foreign end owns the run's waits.
#[test]
fn a_lines_owner_is_the_run_it_was_placed_in_or_the_pane() {
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let heard = hear(
        &mut registry,
        pane,
        vec![start("A", 10), asks(20), start("F", 30), left("F", 40)],
    );
    assert_eq!(
        owners(&heard),
        [epoch(1), epoch(1), WaitOwner::Pane, WaitOwner::Pane],
        "the run's start and request are run 1's; a foreign start and its end are the pane's"
    );
    let heard = hear(
        &mut registry,
        pane,
        vec![asks(50), left("A", 60), start("B", 70), asks(80)],
    );
    assert_eq!(
        owners(&heard),
        [epoch(1), epoch(1), epoch(2), epoch(2)],
        "a request before the Left is the ended run's, one after the next start the next run's"
    );
    let early = hear(&mut registry, pane, vec![asks(59)]);
    assert_eq!(
        owners(&early),
        [WaitOwner::Pane],
        "stamped before the earlier hearing's end: no run's"
    );
}

/// RED (A4; the note's §7 item 49; review T-05-05C item 2) — **a request sent before a run began
/// is the pane's, however it was heard**: ahead of the first start, and between one run's `Left`
/// and the next run's start, whether the request and the start arrive in one hearing, in two, or
/// held for their command's mark and replayed together. The run's own lines after its start stay
/// the run's.
///
/// MUTATION: drop the run-start test from `own_lines` (`sent_before_it_began`) and the batched and replayed
/// requests become run 1's (the report's plant 7).
#[test]
fn a_request_before_a_run_began_is_the_panes_however_it_was_heard() {
    // Before the first start: one hearing.
    {
        let mut registry = registry();
        let pane = child(&mut registry, claude(), None);
        let heard = hear(
            &mut registry,
            pane,
            vec![asks(10), start("A", 20), asks(30)],
        );
        assert_eq!(
            owners(&heard),
            [WaitOwner::Pane, epoch(1), epoch(1)],
            "batched: the request ahead of the start is the pane's, the one after it the run's"
        );
    }
    // Before the first start: two hearings.
    {
        let mut registry = registry();
        let pane = child(&mut registry, claude(), None);
        let first = hear(&mut registry, pane, vec![asks(10)]);
        let second = hear(&mut registry, pane, vec![start("A", 20), asks(30)]);
        assert_eq!(
            (owners(&first), owners(&second)),
            (vec![WaitOwner::Pane], vec![epoch(1), epoch(1)]),
            "split: the same owners"
        );
    }
    // Before the first start: held for the command's mark, then replayed with the start.
    {
        let mut registry = registry();
        let shell = child(&mut registry, ChildProgram::Shell, None);
        let held = hear(&mut registry, shell, vec![in_command(2, asks(10))]);
        let also_held = hear(&mut registry, shell, vec![in_command(2, start("A", 20))]);
        assert!(
            held.delivered.is_empty() && also_held.delivered.is_empty(),
            "the fixture's own precondition: both wait for command 2's mark"
        );
        let replayed = observe(&mut registry, shell, &[command(2, false)]);
        assert_eq!(
            owners(&replayed),
            [WaitOwner::Pane, epoch(1)],
            "held and replayed: the same owners"
        );
    }
    // Between runs: one hearing.
    {
        let mut registry = registry();
        let pane = child(&mut registry, claude(), None);
        let heard = hear(
            &mut registry,
            pane,
            vec![
                start("A", 10),
                left("A", 20),
                asks(30),
                start("B", 40),
                asks(50),
            ],
        );
        assert_eq!(
            owners(&heard),
            [epoch(1), epoch(1), WaitOwner::Pane, epoch(2), epoch(2)],
            "batched: a request between the Left and the next start is no run's"
        );
    }
    // Between runs: three hearings.
    {
        let mut registry = registry();
        let pane = child(&mut registry, claude(), None);
        let _ = hear(&mut registry, pane, vec![start("A", 10), left("A", 20)]);
        let between = hear(&mut registry, pane, vec![asks(30)]);
        let next = hear(&mut registry, pane, vec![start("B", 40), asks(50)]);
        assert_eq!(
            (owners(&between), owners(&next)),
            (vec![WaitOwner::Pane], vec![epoch(2), epoch(2)]),
            "split: the same owners"
        );
    }
}

/// A line in a scope whose run has not opened is the pane's, and so is a line at pane level.
#[test]
fn a_line_no_run_holds_is_the_panes() {
    let mut registry = registry();
    let shell = child(&mut registry, ChildProgram::Shell, None);
    let heard = hear(&mut registry, shell, vec![asks(10)]);
    assert_eq!(owners(&heard), [WaitOwner::Pane], "no number: pane level");
    let _ = observe(&mut registry, shell, &[command(1, false)]);
    let heard = hear(&mut registry, shell, vec![in_command(1, asks(20))]);
    assert_eq!(
        (places(&heard), owners(&heard)),
        (
            vec![LinePlace::Scope(RunScope::Command(10))],
            vec![WaitOwner::Pane]
        ),
        "in command 1's scope, with no run open there"
    );
}

/// RED (A4; §5 case 21, the registry's half) — **a foreign agent's end cannot clear the run's
/// wait**: its `SessionEnd` is a clear of every wait of *its* owner's, the pane's, so the run's
/// wait stands, and the pane's goes.
///
/// MUTATION: drop the owner test from `strong_clear`'s `removes` and the run's wait goes with the
/// foreign end (the report's plant 1).
#[test]
fn a_foreign_end_clears_only_the_panes_waits() {
    let now = std::time::Instant::now();
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let _ = hear(&mut registry, pane, vec![start("A", 10)]);
    let _ = attend_to(&mut registry, pane, wait(epoch(1)), now);
    let _ = attend_to(
        &mut registry,
        pane,
        Attend::StrongWait {
            owner: WaitOwner::Pane,
            slot: WaitSlot::Level(WaitKind::Elicitation),
        },
        now,
    );
    let cleared = attend_to(&mut registry, pane, session_end(WaitOwner::Pane), now);
    assert_eq!(
        cleared.lines,
        [format!(
            "clear {} episode=1 src=pipe gen=2 reason=session-end",
            site(pane)
        )],
        "the pane's wait, and only it"
    );
    assert!(
        matches!(standing(&registry, pane), State::Requested(1)),
        "the run's wait stands"
    );
    assert!(
        registry
            .child_attention_at(site(pane))
            .expect("committed")
            .next_expiry()
            .is_some(),
        "and its deadline"
    );
}

/// RED (A4; §5 case 22) — **a run's end removes exactly its waits**: its own waits and deadlines
/// go in the step that ends it, with the lines that say so kept for the adapter; the pane's wait,
/// its deadline and the weak lane stay. A wait the ended run's line then brings is refused.
///
/// MUTATION: sweep every owner's waits in `run_ended` (the report's plant 2) and the pane's wait
/// goes with the run's; drop the refusal in `Registry::attend` and the late wait stands with no
/// run to end it.
#[test]
fn a_runs_end_removes_exactly_its_waits() {
    let now = std::time::Instant::now();
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let _ = hear(&mut registry, pane, vec![start("A", 10)]);
    let _ = attend_to(&mut registry, pane, wait(epoch(1)), now);
    let later = now + std::time::Duration::from_secs(5);
    let _ = attend_to(
        &mut registry,
        pane,
        Attend::StrongWait {
            owner: WaitOwner::Pane,
            slot: WaitSlot::Level(WaitKind::Permission),
        },
        later,
    );
    let _ = attend_to(&mut registry, pane, Attend::WeakYes(1), now);
    assert!(registry.take_attention_lines().is_empty(), "nothing ended");

    let heard = hear(&mut registry, pane, vec![left("A", 20)]);
    assert_eq!(owners(&heard), [epoch(1)]);
    assert_eq!(run(&registry, pane), None, "the run ended");
    assert_eq!(
        registry.take_attention_lines(),
        [format!(
            "clear {} episode=1 src=pipe gen=1 reason=run-end",
            site(pane)
        )],
        "its wait left, in the step that ended it"
    );
    let attention = registry.child_attention_at(site(pane)).expect("committed");
    assert_eq!(
        attention.next_expiry(),
        Some(later + crate::attention::expiry::WAIT_TTL),
        "the pane's deadline stands, the run's is gone"
    );
    assert_eq!(
        attention.held_ledger().grounds(),
        crate::attention::Grounds::AwaitingInput,
        "the pane's wait keeps the episode waiting for input"
    );
    assert_eq!(
        attend_to(&mut registry, pane, wait(epoch(1)), now),
        Outcome::default(),
        "a wait of the ended run is refused"
    );
    assert_eq!(
        registry
            .child_attention_at(site(pane))
            .expect("committed")
            .next_expiry(),
        Some(later + crate::attention::expiry::WAIT_TTL),
        "and arms nothing"
    );
}

/// RED (A4; the note's §2.9, "the incarnation's end removes all") — **the child's end ends its
/// run, and every strong wait with it**: the run's go with the run's end (`run-end`), the pane's
/// with the process that asked (`child-end`), and their deadlines with them; the weak lane is the
/// pane's and stays. The next child's ledger starts empty.
///
/// MUTATION: drop the `child_ended` step from `Registry::child_exited` and the pane's wait outlives
/// the process that asked.
#[test]
fn a_childs_exit_ends_its_runs_waits_and_the_panes() {
    let now = std::time::Instant::now();
    let mut registry = registry();
    let pane = child(&mut registry, claude(), None);
    let _ = hear(&mut registry, pane, vec![start("A", 10)]);
    let _ = attend_to(&mut registry, pane, wait(epoch(1)), now);
    let _ = attend_to(
        &mut registry,
        pane,
        Attend::StrongWait {
            owner: WaitOwner::Pane,
            slot: WaitSlot::Level(WaitKind::Quota),
        },
        now,
    );
    let _ = attend_to(&mut registry, pane, Attend::WeakYes(1), now);
    assert_eq!(
        registry.child_exited(pane.0, pane.1, ExitCause::Own),
        crate::session::ExitAnswer::Exited
    );
    assert_eq!(
        registry.take_attention_lines(),
        [
            format!(
                "clear {} episode=1 src=pipe gen=1 reason=run-end",
                site(pane)
            ),
            format!(
                "clear {} episode=1 src=pipe gen=2 reason=child-end",
                site(pane)
            ),
            format!(
                "downgrade {} episode=1 grounds=requested src=pipe reason=child-end",
                site(pane)
            ),
        ]
    );
    assert!(
        matches!(standing(&registry, pane), State::Requested(1)),
        "the weak lane stands"
    );
    assert_eq!(
        registry
            .child_attention_at(site(pane))
            .expect("committed")
            .next_expiry(),
        None,
        "and no deadline is left"
    );

    let token = registry
        .reserve_child(
            pane.0,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0xb000,
                tool: None,
            },
            claude(),
            None,
        )
        .expect("the next child");
    let next = registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed")
        .incarnation;
    assert!(
        registry.child_attention_at(site(pane)).is_none(),
        "the superseded child's ledger went with it"
    );
    assert_eq!(
        standing(&registry, (pane.0, next)),
        State::Idle,
        "and the next child's starts empty"
    );
}
