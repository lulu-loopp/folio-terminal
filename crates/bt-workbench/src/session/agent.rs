//! **Agent runs, and the vendor record they keep** (C1; the session-identity note's §2.6, §2.7:
//! A3c) — one child's run state, held by the registry beside the child's credentials.
//!
//! Pure data, like the rest of the registry. The adapter hands in what a hook line says
//! ([`HookLine`]: its vendor, its conversation event, the shell command it names and the machine
//! tick it was sent at), the command marks a pane's shell has parsed ([`ObservedMark`]) and the
//! OSC rows its terminal parsed, and reads back where each line belongs ([`LinePlace`]), the
//! record a session file keeps ([`AgentRecord`]) and what a child's end asks of its pane
//! ([`ChildEnd`]).
//!
//! **Where a line belongs** (the note's §2.6). In a pane whose program is an agent, a line of that
//! agent's vendor belongs to the child ([`RunScope::Child`]); another vendor's line is pane-level.
//! In a shell pane a line belongs to the command whose `C` mark carries the line's command number
//! ([`RunScope::Command`]), whatever order the hook pipe and the terminal stream arrive in: a
//! number the marks have not reached yet is **held** (at most [`HELD_BOUND`] lines), a number of a
//! command that has ended is pane-level, and a line with no number is pane-level. A line with no
//! send stamp is pane-level for run state: nothing can order it.
//!
//! **The fold** (the note's §2.6): a scope's conversation events are a log kept in send-stamp
//! order, and the run's conversation state is a pure function of that log, recomputed on every
//! arrival. Stamps less than [`AMBIGUITY_TICKS`] apart are ambiguous, and every rule answers that
//! case conservatively. The state machine, as implemented:
//!
//! | state | event at `s` | result |
//! |---|---|---|
//! | no current | start or turn of X, no competing start within the window | X current, a new span |
//! | no current | two conversations started within the window | candidates; none current |
//! | candidates | a line naming one of them, clearly after the window | it current from its own start; the rest foreign |
//! | candidates | another conversation within the window | one more candidate |
//! | candidates | another conversation after the window | foreign |
//! | X current, open | X again | restatement: nothing new |
//! | X current, open | Y within the window of X's start | X and Y candidates |
//! | X current, open | Y | Y foreign |
//! | X closed `Moved` at `t` | Y at `s` clearly after `t` | Y current, a new span |
//! | X closed `Moved` at `t` | Y at `s` ambiguous with `t` | Y foreign |
//! | X current, open | end of X clearly after X's start | closed; `Moved` leaves the run open, `Left` ends it |
//! | any | any other end of Y | the newest open foreign span of Y closes, or nothing |
//! | candidates | an end of a candidate | ignored while they pend |
//! | any | an end that names no conversation | nothing |
//! | ended `Left` | anything | dropped with the run |
//!
//! The run opens (gets its [`AgentEpoch`]) when the fold first yields a current conversation, or
//! when an OSC row is parsed in a live scope (an anonymous run the first conversation adopts). The
//! record is the fold's current conversation, with the folder, configuration folder and launch of
//! the run's first conversation — or of the resume the child was started as.

use std::collections::VecDeque;
use std::fmt;
use std::num::NonZeroU32;

use crate::attention::WaitOwner;

/// **How many lines one child holds for commands its shell has not marked yet** (the note's
/// §2.6); the oldest goes to pane level past it.
pub const HELD_BOUND: usize = 64;

/// **How many conversation events a run keeps in its log**; older ones are folded into a
/// checkpoint, and a line sent before the checkpoint can no longer be placed.
pub const LOG_BOUND: usize = 32;

/// **Two send stamps less than this many ticks apart are ambiguous** (the note's §2.6): Windows
/// documents an ordering uncertainty of one tick between two processes' readings.
pub const AMBIGUITY_TICKS: u64 = 2;

/// **When a line was sent**, on the machine's one tick count (`bt_platform::system_ticks`). It
/// orders lines within one scope and nothing else.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SendStamp(u64);

impl SendStamp {
    /// The stamp a line carries.
    #[must_use]
    pub const fn from_ticks(ticks: u64) -> Self {
        Self(ticks)
    }

    /// The ticks, for a line that says them.
    #[must_use]
    pub const fn ticks(self) -> u64 {
        self.0
    }

    /// **Whether this stamp is unambiguously later than `earlier`**: at least
    /// [`AMBIGUITY_TICKS`] after it.
    #[must_use]
    pub const fn clearly_after(self, earlier: Self) -> bool {
        match earlier.0.checked_add(AMBIGUITY_TICKS) {
            Some(bound) => self.0 >= bound,
            None => false,
        }
    }
}

/// **One agent run of one child**, counted from 1 per child and never reused (the note's §2.6).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AgentEpoch(NonZeroU32);

impl AgentEpoch {
    /// The number, for a line that says it.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    /// Run `number`, for a test that names one without walking a child to it.
    #[cfg(test)]
    pub(crate) fn from_number(number: u32) -> Self {
        Self(NonZeroU32::new(number).expect("a run is numbered from 1"))
    }
}

impl fmt::Display for AgentEpoch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// **What a run lives in** (the note's §2.6): the child itself, for a pane whose program is the
/// agent; or one marked shell command, named by its mark's id (never reused), for an agent typed
/// into a shell.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RunScope {
    Child,
    Command(u64),
}

/// **What a child's program is, for the question "whose hook is this"** — sampled when the child
/// is reserved, from the launch (the note's §2.1).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChildProgram {
    /// The vendor's agent itself, named by its family: its lines are the child's.
    Agent { vendor: String },
    /// A shell, or any other program: its agents' lines belong to its marked commands.
    Shell,
}

/// **How an agent was started**, as its hook read the agent's command line: the words carried to
/// a resume, the flags dropped, and whether the line could be read at all.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AgentLaunch {
    pub args: Vec<String>,
    pub dropped: Vec<String>,
    pub unread: bool,
}

/// **The vendor record a pane keeps** (the note's §2.7): which conversation its agent is in, the
/// folder the vendor filed it under, the configuration folder, and how the agent was started.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentRecord {
    pub vendor: String,
    pub resume_id: String,
    pub cwd: String,
    pub home: Option<String>,
    pub launch: Option<AgentLaunch>,
}

/// **A child started as an agent's resume**: the record it resumes, and the shell profile the
/// pane was before its agent was resumed in it (`None`: the pane's own profile is the agent's).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResumeSeed {
    pub record: AgentRecord,
    pub hand_back: Option<String>,
}

/// **The conversation a hook line names**, as the hook read its payload and environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedSession {
    pub id: String,
    pub cwd: String,
    pub home: Option<String>,
    pub launch: Option<AgentLaunch>,
}

/// **How a person ended a conversation** (the 0.4.11 plan's row 19).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConversationEnd {
    /// `/clear`, `/resume`: the agent runs on in another conversation.
    Moved,
    /// `/exit`: the agent is leaving.
    Left,
}

/// **What a hook line says about its agent's conversation.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LineSays {
    /// A conversation began (or began again: a compaction, a resume).
    Started(NamedSession),
    /// A turn ended in a conversation it names.
    Turn(NamedSession),
    /// The person ended a conversation it names.
    Ended { how: ConversationEnd, id: String },
    /// A conversation ended, and nothing says whose end it was: it ends no run.
    EndedUnsaid,
    /// Nothing about a conversation: a permission request, a prompt.
    Other,
}

/// **One hook line, as the registry needs it**: the vendor family that sent it, what it says,
/// the shell command it names (`FOLIO_COMMAND`), when it was sent, and the conversation its
/// payload names whatever it says (`None`: none) — which is what decides whose its wait is
/// ([`HeardLine::owner`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HookLine {
    pub vendor: String,
    pub says: LineSays,
    pub command: Option<u64>,
    pub sent: Option<SendStamp>,
    pub conversation: Option<String>,
}

/// **One command mark a pane's shell wrote**, as the terminal parsed it: its id (monotonic, never
/// reused), the number Folio's shell integration gave it, and whether it has run and finished.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservedMark {
    pub mark: u64,
    pub number: Option<u64>,
    pub executed: bool,
    pub finished: bool,
}

/// **Where a line was placed**: in a live run scope, or at pane level — where it is pane
/// attention and nothing of any run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinePlace {
    Scope(RunScope),
    Pane,
}

/// **What a hearing did**: the lines to deliver now, oldest first — those heard and placed, those
/// released from being held, and those the hold's bound pushed out — and whether the child's
/// record changed (the layout is then owed a write).
#[derive(Debug, Eq, PartialEq)]
pub struct HeardLines<L> {
    pub delivered: Vec<HeardLine<L>>,
    pub record_changed: bool,
}

/// **One line a hearing hands back**: the line, where it was placed, and whose a wait it raises or
/// a clear it makes is (A4; the note's §2.9).
///
/// `Run(epoch)` for a line placed in a run — one that names no conversation, or names one of the
/// run's own (not a foreign or a still-competing one) — judged after the hearing's fold, so a line
/// of a run that ended in the same hearing is that run's, and a line after it the next run's.
/// `Pane` for every other line: one at pane level, one whose scope has no run open, one naming a
/// conversation that is not the run's, one stamped before the end of an earlier hearing's run,
/// one stamped clearly before the run began (the earliest start of its own conversations) — so a
/// request ahead of a start is the pane's whether the two were heard together or apart.
#[derive(Debug, Eq, PartialEq)]
pub struct HeardLine<L> {
    pub line: L,
    pub place: LinePlace,
    pub owner: WaitOwner,
}

/// **A resume that never ran**: the vendor and the conversation that did not come back.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotResumed {
    pub vendor: String,
    pub id: String,
}

/// **What the end of a pane's own child asks of the pane** — computed once by the registry and
/// kept as the child's pending effect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChildEnd {
    /// Nothing changed on the record: the pane goes the way an exited pane goes.
    Unchanged,
    /// The record was cleared; the pane goes the way an exited pane goes.
    Cleared,
    /// A shell is owed in the pane's place, in `cwd`: the profile the pane was before its agent
    /// was resumed (`None`: the default), and what did not come back when the resume never ran.
    HandBack {
        profile: Option<String>,
        cwd: String,
        failed: Option<NotResumed>,
    },
}

/// **Whose end a child's exit was** — the adapter's judgement of the exit code, never the
/// registry's.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitCause {
    /// The child ended by itself: its record ends.
    Own,
    /// The system ended the user's session: everything is kept for the next start.
    System,
}

/// **A tool connection** (`folio mcp`'s session with Folio, MC1): named by the registry when it
/// is made, and never named twice.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ConnectionId(u64);

/// **What a tool connection may act as** (the note's §2.6, "Connections and principals"): bound
/// to the run that was open when it was made or that opened after it, a program in the pane while
/// no run has opened, or gone — its run ended, its child ended. A bound connection never rebinds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionStanding {
    Run(AgentEpoch),
    ProgramInPane,
    Gone,
}

impl ConnectionId {
    pub(super) const fn new(number: u64) -> Self {
        Self(number)
    }
}

// ---------------------------------------------------------------------------
// One child's run state
// ---------------------------------------------------------------------------

/// What a run did that the registry's connection map follows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RunEvent {
    Opened(AgentEpoch),
    Ended(AgentEpoch),
}

#[derive(Debug)]
pub(super) struct AgentState<L> {
    program: ChildProgram,
    resumed: Option<Resumed>,
    /// The resume's record until a run of its vendor in the child takes it.
    seed: Option<AgentRecord>,
    commands: ShellCommands,
    held: VecDeque<(L, HookLine)>,
    slot: Option<RunSlot>,
    /// The last epoch issued to a run of this child; 0 before the first.
    pub(super) last_epoch: u32,
    /// Arrival order, which breaks ties between equal stamps.
    arrivals: u64,
    /// Lines sent before the log's checkpoint, which no longer can be placed.
    pub(super) unplaceable: usize,
    events: Vec<RunEvent>,
    /// **The record a system end kept** (review T-05-05B item 5): the run it was the record of
    /// has ended, and the record stays for the layout to write and the next start to resume.
    retained: Option<AgentRecord>,
    /// **The runs that ended during the hearing in hand**, in the order they ended, each with its
    /// last fold: whose a line of that hearing is ([`HeardLine::owner`]) is asked of them first.
    ended: Vec<EndedRun>,
}

/// A run that ended during a hearing: its scope, its number, the stamp of the `Left` that ended it
/// (`None`: its scope ended, and every line of that scope in the hearing was before it), and its
/// conversations as last folded.
#[derive(Debug)]
struct EndedRun {
    scope: RunScope,
    epoch: AgentEpoch,
    opened: Option<RunOpening>,
    end: Option<SendStamp>,
    fold: Fold,
}

/// **When a run began**, for whose a line placed in its scope is (A4; the note's §7 item 49): a
/// line sent clearly before the run began is no line of the run, in whatever hearing it arrives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RunOpening {
    /// An OSC row opened it: it began before any line it holds can be shown to have been sent.
    Row,
    /// Its fold opened it: it began at the earliest start of a conversation of its own.
    At(SendStamp),
}

impl RunOpening {
    /// Whether a line sent at `sent` is clearly before the run began.
    fn began_clearly_after(self, sent: SendStamp) -> bool {
        match self {
            Self::Row => false,
            Self::At(start) => start.clearly_after(sent),
        }
    }
}

/// A line placed in a scope during a hearing, waiting for the fold to say whose it is.
struct Placed {
    index: usize,
    scope: RunScope,
    sent: SendStamp,
    vendor: String,
    conversation: Option<String>,
}

#[derive(Debug)]
struct Resumed {
    /// A hook spoke from this child: the resume ran.
    heard: bool,
    /// The birth found the recorded folder gone and started nothing.
    not_started: bool,
    hand_back: Option<String>,
    /// The folder the hand-back's shell is born in: the resumed session's.
    folder: String,
}

#[derive(Debug, Default)]
struct ShellCommands {
    /// The newest mark the shell has written.
    newest_mark: Option<u64>,
    /// The newest command that ran.
    latest: Option<LatestCommand>,
    /// The number of the newest numbered command.
    numbered: Option<u64>,
}

#[derive(Debug)]
struct LatestCommand {
    mark: u64,
    number: Option<u64>,
    finished: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Placement {
    Scope(RunScope),
    Hold,
    Pane,
}

#[derive(Debug)]
struct RunSlot {
    scope: RunScope,
    epoch: Option<AgentEpoch>,
    log: Vec<Entry>,
    checkpoint: Fold,
    checkpoint_at: Option<SendStamp>,
    /// The end of the last run in this scope (`Left`): a line sent before it, or ambiguous with
    /// it, opens nothing.
    ended_at: Option<SendStamp>,
    /// When the open run began; `None` while no run is open.
    opened: Option<RunOpening>,
    fold: Fold,
    /// The resume's record, taken by this run as its fixed facts.
    seeded: Option<AgentRecord>,
}

#[derive(Clone, Debug)]
struct Entry {
    sent: SendStamp,
    seq: u64,
    event: Event,
}

#[derive(Clone, Debug)]
enum Event {
    Names {
        vendor: String,
        named: NamedSession,
    },
    Ends {
        vendor: String,
        how: ConversationEnd,
        id: String,
    },
}

/// One occurrence of a conversation in a run.
#[derive(Clone, Debug)]
pub(super) struct ConversationSpan {
    pub(super) vendor: String,
    pub(super) id: String,
    pub(super) started: SendStamp,
    pub(super) closed: Option<(ConversationEnd, SendStamp)>,
    pub(super) foreign: bool,
    named: NamedSession,
}

#[derive(Clone, Debug)]
struct Candidate {
    vendor: String,
    at: SendStamp,
    named: NamedSession,
}

/// The conversation state of a run: a pure function of its checkpoint and log.
#[derive(Clone, Debug, Default)]
pub(super) struct Fold {
    pub(super) spans: Vec<ConversationSpan>,
    pub(super) current: Option<usize>,
    /// The current span before the newest one opened, put back when that one turns out to have a
    /// competing start.
    before_current: Option<usize>,
    /// The newest current span opened by its own start, not by a candidate's resolution.
    opened_by_start: bool,
    /// The `Moved` that closed the current span.
    boundary: Option<SendStamp>,
    candidates: Vec<Candidate>,
    pub(super) left: Option<SendStamp>,
    first: Option<NamedSession>,
    first_from: Option<usize>,
}

impl<L> AgentState<L> {
    /// The state a child is reserved with: its program, and the resume it is started as.
    pub(super) fn new(program: ChildProgram, seed: Option<ResumeSeed>) -> Self {
        // A resume is its vendor's agent by its record, whatever its program is called (on a Mac
        // the program is the shell that `exec`s it).
        let program = seed.as_ref().map_or(program, |seed| ChildProgram::Agent {
            vendor: seed.record.vendor.clone(),
        });
        let resumed = seed.as_ref().map(|seed| Resumed {
            heard: false,
            not_started: false,
            hand_back: seed.hand_back.clone(),
            folder: seed.record.cwd.clone(),
        });
        Self {
            program,
            resumed,
            seed: seed.map(|seed| seed.record),
            commands: ShellCommands::default(),
            held: VecDeque::new(),
            slot: None,
            last_epoch: 0,
            arrivals: 0,
            unplaceable: 0,
            events: Vec::new(),
            retained: None,
            ended: Vec::new(),
        }
    }

    pub(super) fn take_events(&mut self) -> Vec<RunEvent> {
        std::mem::take(&mut self.events)
    }

    pub(super) const fn program(&self) -> &ChildProgram {
        &self.program
    }

    /// The record the layout writes: the open run's, the one a system end kept, or the resume's
    /// before a run took it.
    pub(super) fn record(&self) -> Option<AgentRecord> {
        self.slot
            .as_ref()
            .and_then(RunSlot::record)
            .or_else(|| self.retained.clone())
            .or_else(|| self.seed.clone())
    }

    pub(super) fn hand_back_profile(&self) -> Option<&str> {
        self.resumed.as_ref()?.hand_back.as_deref()
    }

    pub(super) const fn is_resumed(&self) -> bool {
        self.resumed.is_some()
    }

    pub(super) fn resume_runs(&self) -> bool {
        self.resumed
            .as_ref()
            .is_some_and(|resumed| !resumed.not_started)
    }

    pub(super) fn run(&self) -> Option<AgentEpoch> {
        self.slot.as_ref().and_then(|slot| slot.epoch)
    }

    #[cfg(test)]
    pub(super) fn fold(&self) -> Option<&Fold> {
        self.slot.as_ref().map(|slot| &slot.fold)
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.held.len()
    }

    /// **A stand-in ran in the resume's place**: no agent this child can account for.
    pub(super) fn replaced_by_a_stand_in(&mut self) {
        self.program = ChildProgram::Shell;
        self.resumed = None;
        self.seed = None;
    }

    /// **The birth found the recorded folder gone and started nothing.**
    pub(super) fn not_started(&mut self) {
        if let Some(resumed) = self.resumed.as_mut() {
            resumed.not_started = true;
        }
    }

    /// **Hear lines of this child**, oldest first.
    pub(super) fn hear(&mut self, lines: Vec<(L, HookLine)>) -> HeardLines<L> {
        let before = self.record();
        self.ended.clear();
        let mut delivered = Vec::new();
        let mut placed = Vec::new();
        let mut touched = false;
        for (line, hook) in lines {
            // **Any hook from the pane says its resumed agent ran** — all but an end nobody is
            // known to have chosen, which a resume the vendor refused sends too.
            if !matches!(hook.says, LineSays::EndedUnsaid)
                && let Some(resumed) = self.resumed.as_mut()
            {
                resumed.heard = true;
            }
            match self.place(&hook) {
                Placement::Hold => self.hold(line, hook, &mut delivered),
                Placement::Scope(scope) => {
                    touched = true;
                    let place = self.log_in(scope, &hook);
                    self.deliver_placed(line, place, &hook, &mut delivered, &mut placed);
                }
                Placement::Pane => delivered.push(pane_line(line)),
            }
        }
        if touched {
            self.settle();
        }
        self.own_lines(&mut delivered, placed);
        HeardLines {
            delivered,
            record_changed: self.record() != before,
        }
    }

    /// **The marks the shell has written**: a scope whose command ended ends its run, and held
    /// lines whose command is now known are placed.
    pub(super) fn observe_commands(&mut self, marks: &[ObservedMark]) -> HeardLines<L> {
        let before = self.record();
        self.ended.clear();
        self.commands.observe(marks);
        if let Some(RunSlot {
            scope: RunScope::Command(mark),
            ..
        }) = self.slot
            && !self.commands.is_live(mark)
        {
            self.end_slot();
        }
        let mut delivered = Vec::new();
        let mut placed = Vec::new();
        let mut touched = false;
        for (line, hook) in std::mem::take(&mut self.held) {
            match self.place(&hook) {
                Placement::Hold => self.held.push_back((line, hook)),
                Placement::Scope(scope) => {
                    touched = true;
                    let place = self.log_in(scope, &hook);
                    self.deliver_placed(line, place, &hook, &mut delivered, &mut placed);
                }
                Placement::Pane => delivered.push(pane_line(line)),
            }
        }
        if touched {
            self.settle();
        }
        self.own_lines(&mut delivered, placed);
        HeardLines {
            delivered,
            record_changed: self.record() != before,
        }
    }

    /// **An OSC attention row parsed while `mark` was running** (`None`: no marked command was):
    /// in a live scope with no run, an anonymous run opens, which the first conversation adopts.
    /// A scope where a run has ended opens none from a row: a row's stamp is the drain's, after
    /// the row was written, so it cannot be shown to follow the end.
    pub(super) fn osc_row(&mut self, mark: Option<u64>) -> LinePlace {
        let scope = match &self.program {
            ChildProgram::Agent { .. } => RunScope::Child,
            ChildProgram::Shell => match mark.filter(|mark| self.commands.is_live(*mark)) {
                Some(mark) => RunScope::Command(mark),
                None => return LinePlace::Pane,
            },
        };
        self.slot_for(scope);
        let Self {
            slot,
            last_epoch,
            events,
            ..
        } = self;
        if let Some(slot) = slot.as_mut()
            && slot.epoch.is_none()
            && slot.ended_at.is_none()
            && let Some(epoch) = mint_epoch(last_epoch)
        {
            slot.epoch = Some(epoch);
            slot.opened = Some(RunOpening::Row);
            events.push(RunEvent::Opened(epoch));
        }
        LinePlace::Scope(scope)
    }

    /// **The child ended**: what its end asks of the pane. Either way its run ends — an exited
    /// child has no open run, and the connections bound to it go with it. The system's end keeps
    /// the record and the resume, for the next start ([`Self::retained`]); the child's own end
    /// consumes them.
    pub(super) fn ended_by(&mut self, cause: ExitCause) -> ChildEnd {
        self.held.clear();
        let record = self.record();
        self.end_slot();
        // No line of this child is heard after its end, so nothing asks whose one is.
        self.ended.clear();
        if cause == ExitCause::System {
            self.retained = record;
            return ChildEnd::Unchanged;
        }
        self.seed = None;
        match self.resumed.take() {
            Some(Resumed {
                heard: false,
                hand_back,
                ..
            }) => match record {
                Some(record) => ChildEnd::HandBack {
                    profile: hand_back,
                    cwd: record.cwd,
                    failed: Some(NotResumed {
                        vendor: record.vendor,
                        id: record.resume_id,
                    }),
                },
                None => ChildEnd::Cleared,
            },
            Some(Resumed {
                heard: true,
                hand_back: Some(profile),
                folder,
                ..
            }) => ChildEnd::HandBack {
                profile: Some(profile),
                cwd: folder,
                failed: None,
            },
            _ if record.is_some() => ChildEnd::Cleared,
            _ => ChildEnd::Unchanged,
        }
    }

    fn place(&self, hook: &HookLine) -> Placement {
        if hook.sent.is_none() {
            return Placement::Pane;
        }
        match &self.program {
            ChildProgram::Agent { vendor } if *vendor == hook.vendor => {
                Placement::Scope(RunScope::Child)
            }
            ChildProgram::Agent { .. } => Placement::Pane,
            ChildProgram::Shell => hook
                .command
                .map_or(Placement::Pane, |number| self.commands.place(number)),
        }
    }

    fn hold(&mut self, line: L, hook: HookLine, delivered: &mut Vec<HeardLine<L>>) {
        if self.held.len() >= HELD_BOUND
            && let Some((oldest, _)) = self.held.pop_front()
        {
            delivered.push(pane_line(oldest));
        }
        self.held.push_back((line, hook));
    }

    /// A line `log_in` placed: at pane level it is the pane's; in a scope its owner waits for the
    /// hearing's fold ([`Self::own_lines`]).
    fn deliver_placed(
        &self,
        line: L,
        place: LinePlace,
        hook: &HookLine,
        delivered: &mut Vec<HeardLine<L>>,
        placed: &mut Vec<Placed>,
    ) {
        if let (LinePlace::Scope(scope), Some(sent)) = (place, hook.sent) {
            placed.push(Placed {
                index: delivered.len(),
                scope,
                sent,
                vendor: hook.vendor.clone(),
                conversation: hook.conversation.clone(),
            });
        }
        delivered.push(HeardLine {
            line,
            place,
            owner: WaitOwner::Pane,
        });
    }

    /// **Whose each line placed in a scope is**, now that the hearing has folded
    /// ([`HeardLine::owner`]): the runs that ended in it are asked first, in the order they
    /// ended, then the scope's open run.
    fn own_lines(&mut self, delivered: &mut [HeardLine<L>], placed: Vec<Placed>) {
        let ended = std::mem::take(&mut self.ended);
        for line in placed {
            let named = line
                .conversation
                .as_deref()
                .map(|id| (line.vendor.as_str(), id));
            // Sent clearly before a run began: no line of that run (the note's §7 item 49), in
            // whatever hearing the run's start and the line arrived — together, apart, or the
            // line held and replayed.
            let owner = ended
                .iter()
                .find(|run| {
                    run.scope == line.scope
                        && !sent_before_it_began(run.opened, line.sent)
                        && run.end.is_none_or(|end| !line.sent.clearly_after(end))
                })
                .map(|run| run_owner(run.epoch, &run.fold, named))
                .or_else(|| {
                    let slot = self.slot.as_ref().filter(|slot| slot.scope == line.scope)?;
                    if slot
                        .ended_at
                        .is_some_and(|end| !line.sent.clearly_after(end))
                    {
                        // Stamped before an earlier hearing's run ended: no run's.
                        return None;
                    }
                    if sent_before_it_began(slot.opened, line.sent) {
                        return None;
                    }
                    Some(run_owner(slot.epoch?, &slot.fold, named))
                })
                .unwrap_or(WaitOwner::Pane);
            delivered[line.index].owner = owner;
        }
    }

    /// The slot of `scope`, made when there is none; a slot of another scope ended first.
    fn slot_for(&mut self, scope: RunScope) -> &mut RunSlot {
        if self.slot.as_ref().is_some_and(|slot| slot.scope != scope) {
            self.end_slot();
        }
        self.slot.get_or_insert_with(|| RunSlot::new(scope))
    }

    fn end_slot(&mut self) {
        if let Some(slot) = self.slot.take()
            && let Some(epoch) = slot.epoch
        {
            self.events.push(RunEvent::Ended(epoch));
            self.ended.push(EndedRun {
                scope: slot.scope,
                epoch,
                opened: slot.opened,
                end: None,
                fold: slot.fold,
            });
        }
    }

    /// Log a placed line's conversation event in its scope; answers where the line stands.
    fn log_in(&mut self, scope: RunScope, hook: &HookLine) -> LinePlace {
        let event = match &hook.says {
            LineSays::Started(named) | LineSays::Turn(named) => Event::Names {
                vendor: hook.vendor.clone(),
                named: named.clone(),
            },
            LineSays::Ended { how, id } => Event::Ends {
                vendor: hook.vendor.clone(),
                how: *how,
                id: id.clone(),
            },
            LineSays::EndedUnsaid | LineSays::Other => {
                self.slot_for(scope);
                return LinePlace::Scope(scope);
            }
        };
        let Some(sent) = hook.sent else {
            return LinePlace::Pane;
        };
        self.arrivals += 1;
        let seq = self.arrivals;
        let slot = self.slot_for(scope);
        if slot.ended_at.is_some_and(|end| !sent.clearly_after(end)) {
            return LinePlace::Pane;
        }
        if slot.checkpoint_at.is_some_and(|at| !sent.clearly_after(at)) {
            self.unplaceable += 1;
            return LinePlace::Pane;
        }
        let at = slot
            .log
            .partition_point(|entry| (entry.sent, entry.seq) <= (sent, seq));
        slot.log.insert(at, Entry { sent, seq, event });
        slot.compact_to_bound();
        LinePlace::Scope(scope)
    }

    /// Fold the slot's log again, and open or end its run as the fold now says.
    ///
    /// A `Left` ends the run, and the scope's log after it is not dropped with it: the events
    /// sent clearly after the end are the next run's, folded again in a fresh slot, so a hearing
    /// that brought a start, its `Left` and a later start reaches the state three hearings would
    /// (the note's §2.6; review T-05-05B item 2). An event ambiguous with the end is dropped, as
    /// a line heard after the end is.
    fn settle(&mut self) {
        let Self {
            slot,
            seed,
            last_epoch,
            events,
            ended,
            ..
        } = self;
        let Some(slot) = slot.as_mut() else {
            return;
        };
        loop {
            if !Self::settle_once(slot, seed, last_epoch, events, ended) {
                return;
            }
        }
    }

    /// One fold of `slot`; answers whether a `Left` ended its run and left events after it for
    /// the next run, which `slot` now holds unfolded.
    fn settle_once(
        slot: &mut RunSlot,
        seed: &mut Option<AgentRecord>,
        last_epoch: &mut u32,
        events: &mut Vec<RunEvent>,
        ended: &mut Vec<EndedRun>,
    ) -> bool {
        slot.refold();
        if let Some(end) = slot.fold.left {
            // A run whose start and `Left` were folded in one hearing was a run all the same: it
            // is numbered, and ends at once, taking the connections it bound with it.
            if slot.epoch.is_none()
                && slot.fold.current.is_some()
                && let Some(epoch) = mint_epoch(last_epoch)
            {
                events.push(RunEvent::Opened(epoch));
                slot.epoch = Some(epoch);
            }
            slot.note_the_opening();
            if let Some(epoch) = slot.epoch.take() {
                events.push(RunEvent::Ended(epoch));
                ended.push(EndedRun {
                    scope: slot.scope,
                    epoch,
                    opened: slot.opened,
                    end: Some(end),
                    fold: slot.fold.clone(),
                });
            }
            if slot.scope == RunScope::Child {
                *seed = None;
            }
            let after: Vec<Entry> = slot
                .log
                .iter()
                .filter(|entry| entry.sent.clearly_after(end))
                .cloned()
                .collect();
            let carried = !after.is_empty();
            *slot = RunSlot {
                ended_at: Some(end),
                log: after,
                ..RunSlot::new(slot.scope)
            };
            slot.compact_to_bound();
            return carried;
        }
        let Some(current) = slot.fold.current_span() else {
            return false;
        };
        if slot.epoch.is_none() {
            let Some(epoch) = mint_epoch(last_epoch) else {
                return false;
            };
            slot.epoch = Some(epoch);
            events.push(RunEvent::Opened(epoch));
        }
        // **The resume's record is the run's first facts** when the run is the child's and of the
        // resume's vendor.
        if slot.scope == RunScope::Child
            && slot.seeded.is_none()
            && seed
                .as_ref()
                .is_some_and(|seed| seed.vendor == current.vendor)
        {
            slot.seeded = seed.take();
        }
        slot.note_the_opening();
        false
    }
}

/// A line at pane level: the pane's.
const fn pane_line<L>(line: L) -> HeardLine<L> {
    HeardLine {
        line,
        place: LinePlace::Pane,
        owner: WaitOwner::Pane,
    }
}

/// Whether a line sent at `sent` is clearly before the run that `opened` describes began; a slot
/// with no run open bounds nothing.
fn sent_before_it_began(opened: Option<RunOpening>, sent: SendStamp) -> bool {
    opened.is_some_and(|at| at.began_clearly_after(sent))
}

/// Whose a line placed in run `epoch` is: the run's, unless it names a conversation that is not
/// one of the run's own (a foreign one, or one still competing to be current).
fn run_owner(epoch: AgentEpoch, fold: &Fold, named: Option<(&str, &str)>) -> WaitOwner {
    let own = named.is_none_or(|(vendor, id)| {
        fold.spans
            .iter()
            .any(|span| !span.foreign && span.vendor == vendor && span.id == id)
    });
    if own {
        WaitOwner::Run(epoch)
    } else {
        WaitOwner::Pane
    }
}

fn mint_epoch(last: &mut u32) -> Option<AgentEpoch> {
    let number = last.checked_add(1).and_then(NonZeroU32::new)?;
    *last = number.get();
    Some(AgentEpoch(number))
}

impl ShellCommands {
    fn observe(&mut self, marks: &[ObservedMark]) {
        for mark in marks {
            if self.newest_mark.is_some_and(|newest| mark.mark < newest) {
                continue;
            }
            self.newest_mark = Some(mark.mark);
            if !mark.executed {
                continue;
            }
            match self.latest.as_mut() {
                Some(latest) if latest.mark == mark.mark => latest.finished = mark.finished,
                _ => {
                    if let Some(number) = mark.number {
                        self.numbered = Some(number);
                    }
                    self.latest = Some(LatestCommand {
                        mark: mark.mark,
                        number: mark.number,
                        finished: mark.finished,
                    });
                }
            }
        }
    }

    /// Whether the command `mark` may still be running: it is the newest mark, it ran, and it has
    /// not finished.
    fn is_live(&self, mark: u64) -> bool {
        self.newest_mark == Some(mark)
            && self
                .latest
                .as_ref()
                .is_some_and(|latest| latest.mark == mark && !latest.finished)
    }

    fn place(&self, number: u64) -> Placement {
        match self.numbered {
            Some(latest) if number < latest => Placement::Pane,
            Some(latest) if number == latest => self
                .latest
                .as_ref()
                .filter(|command| command.number == Some(number) && self.is_live(command.mark))
                .map_or(Placement::Pane, |command| {
                    Placement::Scope(RunScope::Command(command.mark))
                }),
            _ => Placement::Hold,
        }
    }
}

impl RunSlot {
    fn new(scope: RunScope) -> Self {
        Self {
            scope,
            epoch: None,
            log: Vec::new(),
            checkpoint: Fold::default(),
            checkpoint_at: None,
            ended_at: None,
            opened: None,
            fold: Fold::default(),
            seeded: None,
        }
    }

    /// **Keep the log to [`LOG_BOUND`] events**, folding the oldest into the checkpoint — but
    /// never past the run's end. Once the checkpoint holds a `Left`, the events after it belong
    /// to the scope's next run, which only [`AgentState::settle`] can open; folded into this
    /// run's checkpoint they would be read as lines after its end and lost (review T-05-05B,
    /// second pass). So the log may exceed the bound until the hearing that brought the `Left`
    /// settles, and the slot that carries the events after it is kept to the bound in turn.
    fn compact_to_bound(&mut self) {
        while self.log.len() > LOG_BOUND && self.checkpoint.left.is_none() {
            let oldest = self.log.remove(0);
            self.checkpoint.fold_entry(&oldest);
            self.checkpoint.prune();
            self.checkpoint_at = Some(oldest.sent);
        }
    }

    /// **When the open run began**, as its fold now says: the earliest start of a conversation of
    /// its own (not a foreign one). A line that arrives late may move it earlier, never later;
    /// a run an OSC row opened began before any line.
    fn note_the_opening(&mut self) {
        if self.epoch.is_none() || self.opened == Some(RunOpening::Row) {
            return;
        }
        let Some(start) = self
            .fold
            .spans
            .iter()
            .filter(|span| !span.foreign)
            .map(|span| span.started)
            .min()
        else {
            return;
        };
        self.opened = Some(match self.opened {
            Some(RunOpening::At(earlier)) => RunOpening::At(earlier.min(start)),
            _ => RunOpening::At(start),
        });
    }

    fn refold(&mut self) {
        let mut fold = self.checkpoint.clone();
        for entry in &self.log {
            fold.fold_entry(entry);
        }
        self.fold = fold;
    }

    /// The open run's record: its current conversation, with the run's fixed facts.
    fn record(&self) -> Option<AgentRecord> {
        self.epoch?;
        let span = self.fold.current_span()?;
        let (cwd, home, launch) = match (&self.seeded, &self.fold.first) {
            (Some(seed), _) => (seed.cwd.clone(), seed.home.clone(), seed.launch.clone()),
            (None, Some(first)) => (first.cwd.clone(), first.home.clone(), first.launch.clone()),
            (None, None) => return None,
        };
        Some(AgentRecord {
            vendor: span.vendor.clone(),
            resume_id: span.id.clone(),
            cwd,
            home,
            launch,
        })
    }
}

impl Fold {
    /// The current conversation's span, open or closed by a `Moved`.
    pub(super) fn current_span(&self) -> Option<&ConversationSpan> {
        self.current.map(|index| &self.spans[index])
    }

    fn current_open(&self) -> Option<usize> {
        self.current
            .filter(|index| self.spans[*index].closed.is_none())
    }

    /// Whether a start at `at` is past the `Moved` that closed the current span, if one did.
    fn eligible(&self, at: SendStamp) -> bool {
        self.boundary
            .is_none_or(|boundary| at.clearly_after(boundary))
    }

    fn fold_entry(&mut self, entry: &Entry) {
        if self.left.is_some() {
            return;
        }
        match &entry.event {
            Event::Names { vendor, named } => self.names(vendor, named, entry.sent),
            Event::Ends { vendor, how, id } => self.ends(vendor, *how, id, entry.sent),
        }
    }

    fn names(&mut self, vendor: &str, named: &NamedSession, at: SendStamp) {
        let same =
            |other_vendor: &str, other_id: &str| other_vendor == vendor && other_id == named.id;
        if !self.candidates.is_empty() {
            let last = self
                .candidates
                .iter()
                .map(|candidate| candidate.at)
                .max()
                .unwrap_or(at);
            if let Some(chosen) = self
                .candidates
                .iter()
                .position(|candidate| same(&candidate.vendor, &candidate.named.id))
            {
                if at.clearly_after(last) {
                    self.resolve(chosen);
                }
                return;
            }
            if !at.clearly_after(last) && self.eligible(at) {
                self.candidates.push(Candidate {
                    vendor: vendor.to_owned(),
                    at,
                    named: named.clone(),
                });
            } else {
                self.foreign(vendor, named, at);
            }
            return;
        }
        if let Some(index) = self.current_open() {
            let span = &self.spans[index];
            if same(&span.vendor, &span.id) {
                return;
            }
            // **A competing start**: the current conversation became current by its own start,
            // and this one was sent within the window of it — neither can be shown first.
            if self.opened_by_start
                && index + 1 == self.spans.len()
                && !at.clearly_after(span.started)
                && self.eligible(at)
            {
                let fresh = self.spans.pop().expect("the current span is the last");
                if self.first_from == Some(index) {
                    self.first = None;
                    self.first_from = None;
                }
                self.current = self.before_current;
                self.opened_by_start = false;
                self.candidates = vec![
                    Candidate {
                        vendor: fresh.vendor,
                        at: fresh.started,
                        named: fresh.named,
                    },
                    Candidate {
                        vendor: vendor.to_owned(),
                        at,
                        named: named.clone(),
                    },
                ];
                return;
            }
            self.foreign(vendor, named, at);
            return;
        }
        if !self.eligible(at) {
            self.foreign(vendor, named, at);
            return;
        }
        self.open_current(vendor, named, at);
        self.opened_by_start = true;
    }

    fn open_current(&mut self, vendor: &str, named: &NamedSession, at: SendStamp) {
        let index = self.spans.len();
        self.spans.push(ConversationSpan {
            vendor: vendor.to_owned(),
            id: named.id.clone(),
            started: at,
            closed: None,
            foreign: false,
            named: named.clone(),
        });
        self.before_current = self.current;
        self.current = Some(index);
        if self.first.is_none() {
            self.first = Some(named.clone());
            self.first_from = Some(index);
        }
    }

    fn resolve(&mut self, chosen: usize) {
        let chosen = self.candidates.remove(chosen);
        for other in std::mem::take(&mut self.candidates) {
            self.foreign(&other.vendor, &other.named, other.at);
        }
        self.open_current(&chosen.vendor, &chosen.named, chosen.at);
        self.opened_by_start = false;
    }

    fn foreign(&mut self, vendor: &str, named: &NamedSession, at: SendStamp) {
        if self.spans.iter().any(|span| {
            span.foreign && span.closed.is_none() && span.vendor == vendor && span.id == named.id
        }) {
            return;
        }
        self.spans.push(ConversationSpan {
            vendor: vendor.to_owned(),
            id: named.id.clone(),
            started: at,
            closed: None,
            foreign: true,
            named: named.clone(),
        });
    }

    fn ends(&mut self, vendor: &str, how: ConversationEnd, id: &str, at: SendStamp) {
        if self
            .candidates
            .iter()
            .any(|candidate| candidate.vendor == vendor && candidate.named.id == id)
        {
            return;
        }
        if let Some(index) = self.current_open() {
            let span = &mut self.spans[index];
            if span.vendor == vendor && span.id == id && at.clearly_after(span.started) {
                span.closed = Some((how, at));
                match how {
                    ConversationEnd::Moved => self.boundary = Some(at),
                    ConversationEnd::Left => self.left = Some(at),
                }
                return;
            }
        }
        if let Some(span) = self
            .spans
            .iter_mut()
            .filter(|span| {
                span.foreign
                    && span.closed.is_none()
                    && span.vendor == vendor
                    && span.id == id
                    && at.clearly_after(span.started)
            })
            .max_by_key(|span| span.started)
        {
            span.closed = Some((how, at));
        }
    }

    /// Forget the closed spans nothing can name again, keeping the current one and the one
    /// before it.
    fn prune(&mut self) {
        let keep: Vec<bool> = (0..self.spans.len())
            .map(|index| {
                self.spans[index].closed.is_none()
                    || Some(index) == self.current
                    || Some(index) == self.before_current
            })
            .collect();
        let mut renumbered = Vec::with_capacity(keep.len());
        let mut next = 0;
        for kept in &keep {
            renumbered.push(kept.then_some(next));
            if *kept {
                next += 1;
            }
        }
        let renumber = |index: Option<usize>| index.and_then(|index| renumbered[index]);
        self.current = renumber(self.current);
        self.before_current = renumber(self.before_current);
        self.first_from = renumber(self.first_from);
        let mut kept = keep.iter();
        self.spans
            .retain(|_| *kept.next().expect("one flag per span"));
    }
}

#[cfg(test)]
mod tests;
