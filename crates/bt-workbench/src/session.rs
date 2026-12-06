//! **The session registry: which session a pane is, which child of it is running, and the
//! credentials each child was given** (C1; `docs/plans/design/session-identity-2026-12-03.md`
//! §2.1–§2.5, §3.1 and §3.3, "the note" below).
//!
//! Pure data, like the ledger beside it: no window, clock, file or random source. The adapter in
//! `bt-app` hands in fresh bits and every fact it judges by — a child that landed, a child that
//! exited, a pane that ended — and acts on the answers.
//!
//! | fact | minted by | ended by |
//! |---|---|---|
//! | a [`SessionId`] | [`Registry::create`], [`Registry::restore`] | [`Registry::end`]; never reissued in the boot |
//! | an [`Incarnation`] | [`Registry::reserve_child`] | [`Registry::abort_child`], [`Registry::child_exited`], the next [`Registry::commit_child`] |
//! | an [`AttentionCap`], a [`ToolVerifier`] | [`Registry::reserve_child`], beside the incarnation | with the incarnation |
//! | an [`AgentEpoch`] (a run) | [`Registry::hear`], [`Registry::observe_commands`], [`Registry::osc_row`] | the run's `Left`, its scope's end, the child's end |
//! | an [`AgentRecord`] | the run's fold, or the [`ResumeSeed`] the child was reserved with | the run's end, the child's own end ([`ChildEnd`]) |
//! | a [`ConnectionId`] | [`Registry::connect`] | its run's end, its child's end, [`Registry::disconnect`] |
//!
//! **The state machine** (the note's §2.3). A session is live until [`Registry::end`], then a
//! tombstone for the rest of the boot. A child is `Reserved` → `Current` → `Exited`, or
//! `Reserved` → aborted, or `Current`/`Exited` → superseded by the next commit. One reservation
//! per session at a time. A reservation is a single-use token ([`Reservation`], neither `Clone`
//! nor `Copy`) spent by exactly one [`Registry::commit_child`] or [`Registry::abort_child`]; every
//! other transition names `{session, incarnation}`, and a transition that names a child in the
//! wrong state changes nothing and says so.
//!
//! **Effects are consumed once.** A transition that ends a child — an exit, or a landing that found
//! the child already dead or never started — computes what the end asks of the pane ([`ChildEnd`])
//! from the child's own run state, once, when the transition is admitted, and keeps it as the
//! child's one pending effect; [`Registry::take_effect`] moves it out, and a second take answers
//! `None`.
//!
//! **The run state is each child's** (the note's §2.6, §2.7: A3c; the [`agent`] module): its
//! program, the resume it was started as, the shell commands it marked, the lines held for a
//! command not marked yet, its run with the conversation log, and the record that log composes.
//! It is reserved with the child, travels with it to its commit, and ends with it.
//!
//! **The attention ledger is each committed child's** (A4; the note's §2.8, §2.9, §3.2): a fresh
//! [`ChildAttention`] at the commit, gone with the child when the next one supersedes it. Events
//! reach it through one door, [`Registry::attend`], which refuses a wait owned by a run that is not
//! the child's open run; a run's end removes exactly its waits and deadlines in the step that ends
//! it, and the lines that writes wait in [`Registry::take_attention_lines`] for the adapter's trace.
//! The window's place serial ([`Places`]) stays the window's, handed in.
//!
//! **What stays out.** Every view fact: a registry never learns which window, tab or seat shows a
//! session (§1, §3.3).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::num::NonZeroU32;
use std::time::Instant;

use crate::attention::{ChildAttention, Event, Outcome, Places, Reach, Site, WaitOwner};

pub mod agent;

pub use agent::{
    AMBIGUITY_TICKS, AgentEpoch, AgentLaunch, AgentRecord, ChildEnd, ChildProgram, ConnectionId,
    ConnectionStanding, ConversationEnd, ExitCause, HELD_BOUND, HeardLine, HeardLines, HookLine,
    LOG_BOUND, LinePlace, LineSays, NamedSession, NotResumed, ObservedMark, ResumeSeed, RunScope,
    SendStamp,
};
use agent::{AgentState, RunEvent};

/// **How many attention lines one reservation holds while its child is being landed** — the
/// endpoint inbox's own bound (`bt-app`'s `attention_wire`), so a child that speaks before its
/// landing is handled can lose no more than the endpoint itself would.
pub const PARKED_BOUND: usize = 256;

// ---------------------------------------------------------------------------
// Vocabulary
// ---------------------------------------------------------------------------

/// Thirty-two lowercase hex digits, the spelling of every 128-bit value here.
fn hex_128(text: &str) -> Option<u128> {
    (text.len() == 32
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then(|| u128::from_str_radix(text, 16).ok())
    .flatten()
}

/// **This process's run**: 128 random bits minted when the registry is built (the note's §2.2).
/// A record that outlives the process names it, because every counter here starts again with the
/// next one.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Boot(u128);

impl Boot {
    /// The boot named by `bits`, which the adapter drew from the system's unguessable source.
    #[must_use]
    pub const fn from_bits(bits: u128) -> Self {
        Self(bits)
    }
}

impl fmt::Display for Boot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// **A session**: one pane's life, whichever window shows it and however many children it has
/// had (C1; RS §4.1). 128 bits, minted only by [`Registry::create`] and [`Registry::restore`],
/// and never issued twice in a boot.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionId(u128);

impl SessionId {
    /// A session id as a session file spells it: thirty-two lowercase hex digits, or nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        hex_128(text).map(Self)
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// **A browser pane** (0.5.0 T-05-AGENT-BLANK-ENDPOINT; the session note §3.5, adopted by the
/// browser note's ticket 20): 128 random bits minted when the pane opens — any browser pane, the
/// person's too — by [`Registry::mint_browser_pane`] only, and never issued twice in a boot. Not a
/// [`SessionId`]: a session is a terminal's. Spelled as a session is, thirty-two lowercase hex
/// digits.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BrowserPaneId(u128);

impl BrowserPaneId {
    /// A browser pane id as a call spells it, or nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        hex_128(text).map(Self)
    }
}

impl fmt::Display for BrowserPaneId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// **A preview pane** (0.5.0 T-05-MCP-PANE-TOOLS; the coordinator's ruling of 2026-12-05 on
/// preview-pane ids): 128 random bits minted when the pane is made, by [`PreviewPaneIds::mint`]
/// only, never issued twice in a boot, and carried by the pane through every move. Not a
/// [`SessionId`] and not a [`BrowserPaneId`]: preview panes are not the session registry's.
/// Spelled as the others are, thirty-two lowercase hex digits.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PreviewPaneId(u128);

impl PreviewPaneId {
    /// A preview pane id as a call spells it, or nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        hex_128(text).map(Self)
    }
}

impl fmt::Display for PreviewPaneId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// **Every preview pane id this boot issued** — the set that makes [`PreviewPaneId`] never issued
/// twice. One per process, the application's, beside (not inside) the session registry.
#[derive(Debug, Default)]
pub struct PreviewPaneIds {
    issued: HashSet<PreviewPaneId>,
}

impl PreviewPaneIds {
    /// **A new preview pane's id**, named by `fresh`; refused when those bits were issued already
    /// in this boot.
    pub fn mint(&mut self, fresh: u128) -> Result<PreviewPaneId, IdIssued> {
        let pane = PreviewPaneId(fresh);
        if self.issued.insert(pane) {
            Ok(pane)
        } else {
            Err(IdIssued)
        }
    }
}

/// **Who opened a browser pane** (the session note §3.5): the child and the run of the call that
/// opened it — taken from the caller the tool credential resolved to, never from an argument — or
/// no run for a program in the pane. Recorded once, when the pane opens; a move never changes it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BrowserOpener {
    pub session: SessionId,
    pub incarnation: Incarnation,
    pub run: Option<AgentEpoch>,
}

/// **One child process of a session** — its generation, counted from 1 per session and never
/// reused (the note's §2.2). Absent until there is one: a pane in birth before its child is asked
/// for, a probe pane and a banner pane have none.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Incarnation(NonZeroU32);

impl Incarnation {
    /// The number, for a line that says it.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    /// Child `number` of a session, for a test of this crate that names one without a registry.
    #[cfg(test)]
    pub(crate) fn from_number(number: u32) -> Self {
        Self(NonZeroU32::new(number).expect("a child is numbered from 1"))
    }
}

impl fmt::Display for Incarnation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// **The name one child's attention hooks answer to** (`FOLIO_ATTENTION`): 128 bits, minted with
/// its incarnation and looked up only by [`Registry::by_attention`]. Attention only — it is no
/// [`ToolCap`] and no lookup of tools accepts it (the note's §3.1).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AttentionCap(u128);

impl AttentionCap {
    /// A capability as the wire spells it, or nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        hex_128(text).map(Self)
    }
}

impl fmt::Display for AttentionCap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// **The credential one child's tool connections present** (`FOLIO_TOOL_CAP`, T2), as the pane's
/// environment and the wire spell it: 128 unguessable bits the adapter draws for a tool-enabled
/// child. The registry never holds it — only its [`ToolVerifier`] — and the adapter keeps it no
/// longer than it takes to lay it into the child's environment or to verify a call that presents
/// it (RS §4.7: the raw copies are transient). Its `Debug` names no bit of it.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct ToolCap(u128);

impl ToolCap {
    /// The credential made of `bits`, which the adapter drew from the system's unguessable source.
    #[must_use]
    pub const fn from_bits(bits: u128) -> Self {
        Self(bits)
    }

    /// A credential as the wire spells it, or nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        hex_128(text).map(Self)
    }
}

impl fmt::Display for ToolCap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

impl fmt::Debug for ToolCap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ToolCap(..)")
    }
}

/// **The only form of a tool credential the registry stores** (T2; MCN §3, "its verifier held
/// centrally"; RS §4.7): the SHA-256 digest of the credential's wire spelling, which the adapter
/// computes (this crate hashes nothing — it names no other crate). A call is verified by digesting
/// what it presents and finding the digest ([`Registry::by_tool`]); nothing here can turn a
/// verifier back into a credential.
///
/// **Compared in constant time** (the T-05-17 review, item 4): two verifiers are equal only by
/// [`Self::matches`], which folds every byte of both digests whatever the first difference, and
/// the type is not `Hash`, so no map can key on the whole digest. The registry finds a verifier
/// by its first eight bytes — an index that is no secret: it is a digest prefix of 128 random
/// bits, and knowing all of it would not let anyone present the credential — and then matches the
/// whole digest.
#[derive(Clone, Copy)]
pub struct ToolVerifier([u8; 32]);

impl ToolVerifier {
    /// The verifier whose digest is `digest`.
    #[must_use]
    pub const fn from_digest(digest: [u8; 32]) -> Self {
        Self(digest)
    }

    /// **Whether `other` is the same digest**, in time that does not depend on where they differ.
    #[must_use]
    pub fn matches(&self, other: &Self) -> bool {
        digest_difference(self.0.iter().zip(other.0.iter())) == 0
    }

    /// The registry's index for it: the digest's first eight bytes.
    const fn index(&self) -> u64 {
        let d = &self.0;
        u64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
    }
}

/// **The OR of every pair's difference**: zero only when every pair is equal. It reads every pair
/// it is given — there is no early exit — and the accumulator passes through
/// [`std::hint::black_box`] at each step, so the optimiser cannot turn it into one.
fn digest_difference<'a>(pairs: impl Iterator<Item = (&'a u8, &'a u8)>) -> u8 {
    pairs.fold(0, |difference, (held, presented)| {
        std::hint::black_box(difference | (held ^ presented))
    })
}

impl PartialEq for ToolVerifier {
    fn eq(&self, other: &Self) -> bool {
        self.matches(other)
    }
}

impl Eq for ToolVerifier {}

impl fmt::Debug for ToolVerifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ToolVerifier(..)")
    }
}

/// **The registry's tool verifiers**: each child's, found by its non-secret index and then matched
/// whole in constant time. A bucket holds every verifier whose index is the same, so two digests
/// that share eight bytes are both kept and told apart by the match.
#[derive(Debug, Default)]
struct ToolVerifiers(HashMap<u64, Vec<HeldVerifier>>);

/// A verifier held, and the child it names.
type HeldVerifier = (ToolVerifier, (SessionId, Incarnation));

impl ToolVerifiers {
    /// The child `presented` names. Every verifier of its bucket is matched, the first match kept.
    fn find(&self, presented: ToolVerifier) -> Option<(SessionId, Incarnation)> {
        let bucket = self.0.get(&presented.index())?;
        let mut found = None;
        for (held, child) in bucket {
            if held.matches(&presented) && found.is_none() {
                found = Some(*child);
            }
        }
        found
    }

    fn insert(&mut self, verifier: ToolVerifier, child: (SessionId, Incarnation)) {
        self.0
            .entry(verifier.index())
            .or_default()
            .push((verifier, child));
    }

    fn remove(&mut self, verifier: ToolVerifier) {
        let index = verifier.index();
        if let Some(bucket) = self.0.get_mut(&index) {
            bucket.retain(|(held, _)| !held.matches(&verifier));
            if bucket.is_empty() {
                self.0.remove(&index);
            }
        }
    }
}

/// **The fresh bits one child's credentials are made of**, drawn by the adapter for each
/// reservation: the attention capability's bits, and the tool credential's verifier for a
/// tool-enabled child (`None` when the child is given no tools — no tool endpoint is open).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FreshCredentials {
    pub attention: u128,
    pub tool: Option<ToolVerifier>,
}

/// **Why a child is being asked for** (the note's §2.3, §2.4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChildPurpose {
    /// A pane's own shell or program: a tab's first, a split's, a restart's, a rebuilt birth's.
    Spawn,
    /// The shell an ended agent hands back in its pane's place.
    HandBack,
    /// The last-resort shell started in place after a silent birth death.
    Fallback,
}

/// **The right to land one child**: what [`Registry::reserve_child`] answers, spent by exactly one
/// [`Registry::commit_child`] or [`Registry::abort_child`]. Neither `Clone` nor `Copy`, so a birth
/// can be landed or abandoned once; a token whose reservation the registry has since given up (its
/// session ended) is answered [`StaleToken`].
#[derive(Debug, Eq, PartialEq)]
#[must_use = "a reservation is spent by one commit or one abort"]
pub struct Reservation {
    session: SessionId,
    incarnation: Incarnation,
    purpose: ChildPurpose,
}

impl Reservation {
    /// The session the child is reserved in.
    #[must_use]
    pub const fn session(&self) -> SessionId {
        self.session
    }

    /// The number the child will have, burnt whether it lands or not.
    #[must_use]
    pub const fn incarnation(&self) -> Incarnation {
        self.incarnation
    }

    /// Why the child was asked for.
    #[must_use]
    pub const fn purpose(&self) -> ChildPurpose {
        self.purpose
    }
}

/// **What a landing found** when the adapter probed the new child once (the note's §2.3:
/// `PtySession::try_wait`, the one exit probe).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChildLanding {
    /// The child is running.
    Running,
    /// A child is running, but it is the stand-in `bt-pty` started when the program asked for
    /// would not start: no agent the child can account for, so its resume and record go (the
    /// note's §2.7, "the stand-in reset").
    StoodIn,
    /// The child had already exited, by its own end or the system's, as the adapter judged its
    /// code.
    Exited { cause: ExitCause },
    /// The birth produced no child (a resume whose folder was gone).
    NotStarted,
}

/// **Why a session could not have a child reserved.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReserveRefusal {
    /// No such session was ever issued in this boot.
    Unknown,
    /// The session has ended.
    Ended,
    /// A reservation already stands for it (today's restart in flight).
    Held,
    /// Its children have reached `u32::MAX`.
    Exhausted,
    /// The fresh bits name a credential a live child already holds.
    CredentialInUse,
}

/// **A token whose reservation is no longer the one standing**: its session ended while it was
/// held, or it names a child that is already landed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaleToken {
    pub session: SessionId,
    pub incarnation: Incarnation,
}

/// **What a commit did** (the note's §2.3).
#[derive(Debug, Eq, PartialEq)]
pub struct ChildCommit<L> {
    /// The child now current.
    pub incarnation: Incarnation,
    /// The child it replaced, whose credentials are now refused.
    pub superseded: Option<Incarnation>,
    /// Whether the child is already ended (its landing found it exited or not started): its
    /// credentials are refused from the commit on, and its effect waits for [`Registry::take_effect`].
    pub ended: bool,
    /// The lines its capability brought while it was reserved, oldest first, for the adapter to
    /// deliver now that the child has a place. Empty for a child committed ended: what it said is
    /// refused as a line arriving after its end is, so none can open a run or change a record its
    /// end already settled.
    pub replay: Vec<L>,
    /// How many lines the bound pushed out while it was reserved, and, for a child committed
    /// ended, every line it had parked.
    pub dropped: usize,
}

/// **What an abort did**.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChildAbort {
    /// The number, burnt for good.
    pub incarnation: Incarnation,
    /// The lines its capability brought while it was reserved, dropped with it.
    pub dropped: usize,
}

/// **What a reported exit did**.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitAnswer {
    /// The current child exited now: its credentials are refused and its effect is pending.
    Exited,
    /// The current child had already ended (at its landing, or at an earlier report): nothing
    /// changed.
    AlreadyExited,
    /// The exit names a child that is not current — a superseded predecessor's late exit, or a
    /// session that ended: nothing changed.
    Stale,
}

/// **Where a credential's child stands**, as a lookup answers it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChildPhase {
    /// Reserved and not landed: what it says waits for its landing ([`Registry::park`]).
    Reserved,
    /// The current child, running.
    Current,
}

/// **A credential resolved to its child**.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resolved {
    pub session: SessionId,
    pub incarnation: Incarnation,
    pub phase: ChildPhase,
}

/// **What [`Registry::park`] did with a line.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParkAnswer {
    /// Held for the commit.
    Held,
    /// Held, and the oldest held line went to keep the bound.
    HeldDroppingOldest,
    /// The child is not reserved: nothing is held.
    NotReserved,
}

/// **Fresh bits that name an id already issued in this boot** (2⁻¹²⁸ for a real draw): refused,
/// with no retry (the note's §2.5).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IdIssued;

/// **How a persisted session came back** (the note's §2.5).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Readmission {
    /// Never issued in this boot: the persisted id is the session's again.
    Kept(SessionId),
    /// Live or ended in this boot already: the session is created under fresh bits instead, and
    /// the next save writes `to`.
    Reminted { from: SessionId, to: SessionId },
}

// ---------------------------------------------------------------------------
// The registry
// ---------------------------------------------------------------------------

/// **Every session of this process, and the credentials of their children** — one per process,
/// because panes move between windows (the note's §2.1).
///
/// `L` is an attention line: parked for a reserved child, held for a command its shell has not
/// marked yet, and handed back to be delivered.
#[derive(Debug)]
pub struct Registry<L> {
    boot: Boot,
    /// Every id issued in this boot, live and ended: an ended session is a tombstone, and none of
    /// these is ever issued again.
    issued: HashSet<SessionId>,
    /// Every browser pane id issued in this boot (the session note §3.5): none is issued again.
    browser_panes: HashSet<BrowserPaneId>,
    live: HashMap<SessionId, LiveSession<L>>,
    attention: HashMap<AttentionCap, (SessionId, Incarnation)>,
    tools: ToolVerifiers,
    /// Every tool connection that is not gone; a gone one is forgotten, and an id it had names
    /// nothing again.
    connections: HashMap<ConnectionId, Connection>,
    last_connection: u64,
    /// **The trace lines a run's end wrote** when it removed its waits, in the step that ended it,
    /// kept for the adapter to emit ([`Self::take_attention_lines`]).
    attention_lines: Vec<String>,
}

#[derive(Debug)]
struct LiveSession<L> {
    /// The last number issued to a child of this session; 0 before the first.
    last: u32,
    current: Option<Child<L>>,
    reservation: Option<Reserved<L>>,
}

#[derive(Clone, Copy, Debug)]
struct Connection {
    session: SessionId,
    incarnation: Incarnation,
    bound: Option<AgentEpoch>,
}

#[derive(Debug)]
struct Credentials {
    attention: AttentionCap,
    tool: Option<ToolVerifier>,
}

#[derive(Debug)]
struct Child<L> {
    incarnation: Incarnation,
    credentials: Credentials,
    state: ChildState,
    agent: AgentState<L>,
    attention: ChildAttention,
}

#[derive(Debug)]
enum ChildState {
    Current,
    Exited { effect: Option<ChildEnd> },
}

#[derive(Debug)]
struct Reserved<L> {
    incarnation: Incarnation,
    credentials: Credentials,
    purpose: ChildPurpose,
    parked: VecDeque<L>,
    dropped: usize,
    agent: AgentState<L>,
}

impl<L> Registry<L> {
    /// An empty registry for the process whose run is `boot`.
    #[must_use]
    pub fn new(boot: Boot) -> Self {
        Self {
            boot,
            issued: HashSet::new(),
            browser_panes: HashSet::new(),
            live: HashMap::new(),
            attention: HashMap::new(),
            tools: ToolVerifiers::default(),
            connections: HashMap::new(),
            last_connection: 0,
            attention_lines: Vec::new(),
        }
    }

    /// This process's run.
    #[must_use]
    pub const fn boot(&self) -> Boot {
        self.boot
    }

    /// **A new session**, named by `fresh`; refused when those bits were issued already.
    pub fn create(&mut self, fresh: u128) -> Result<SessionId, IdIssued> {
        let session = SessionId(fresh);
        if !self.issued.insert(session) {
            return Err(IdIssued);
        }
        self.live.insert(session, LiveSession::new());
        Ok(session)
    }

    /// **A session read back from a session file**: under its own id when this boot never issued
    /// it, otherwise — a live collision, or a session that ended earlier in this boot — under
    /// `fresh`. Refused only when `fresh` was issued too.
    pub fn restore(&mut self, persisted: SessionId, fresh: u128) -> Result<Readmission, IdIssued> {
        if !self.issued.contains(&persisted) {
            self.issued.insert(persisted);
            self.live.insert(persisted, LiveSession::new());
            return Ok(Readmission::Kept(persisted));
        }
        let to = self.create(fresh)?;
        Ok(Readmission::Reminted {
            from: persisted,
            to,
        })
    }

    /// **A new browser pane's id**, named by `fresh`; refused when those bits were issued already
    /// in this boot.
    pub fn mint_browser_pane(&mut self, fresh: u128) -> Result<BrowserPaneId, IdIssued> {
        let pane = BrowserPaneId(fresh);
        if self.browser_panes.insert(pane) {
            Ok(pane)
        } else {
            Err(IdIssued)
        }
    }

    /// **Whether a browser pane's opener still stands** (the session note §3.5): its session is
    /// live, the child it named is the session's current one and running, and — for an agent's
    /// run — that run is the child's open run still. Once it does not, no caller is the pane's
    /// opener again: the pane outlives its opener's run, and its access ends with it.
    #[must_use]
    pub fn opener_stands(&self, opener: &BrowserOpener) -> bool {
        let running = self.live.get(&opener.session).is_some_and(|live| {
            live.current.as_ref().is_some_and(|child| {
                child.incarnation == opener.incarnation
                    && matches!(child.state, ChildState::Current)
            })
        });
        running
            && opener
                .run
                .is_none_or(|run| self.run(opener.session, opener.incarnation) == Some(run))
    }

    /// Whether `session` is live (issued and not ended).
    #[must_use]
    pub fn is_live(&self, session: SessionId) -> bool {
        self.live.contains_key(&session)
    }

    /// **Reserve the next child of `session`** and mint its credentials from `fresh`, with the run
    /// state its launch says: what its program is, and the resume it is started as.
    ///
    /// The number is burnt from here on, whether the child lands or not. Lines its attention
    /// capability brings before the landing are parked ([`Self::park`]).
    pub fn reserve_child(
        &mut self,
        session: SessionId,
        purpose: ChildPurpose,
        fresh: FreshCredentials,
        program: ChildProgram,
        seed: Option<ResumeSeed>,
    ) -> Result<Reservation, ReserveRefusal> {
        let Some(live) = self.live.get_mut(&session) else {
            return Err(if self.issued.contains(&session) {
                ReserveRefusal::Ended
            } else {
                ReserveRefusal::Unknown
            });
        };
        if live.reservation.is_some() {
            return Err(ReserveRefusal::Held);
        }
        let attention = AttentionCap(fresh.attention);
        let tool = fresh.tool;
        if self.attention.contains_key(&attention)
            || tool.is_some_and(|tool| self.tools.find(tool).is_some())
        {
            return Err(ReserveRefusal::CredentialInUse);
        }
        let Some(number) = live.last.checked_add(1).and_then(NonZeroU32::new) else {
            return Err(ReserveRefusal::Exhausted);
        };
        live.last = number.get();
        let incarnation = Incarnation(number);
        self.attention.insert(attention, (session, incarnation));
        if let Some(tool) = tool {
            self.tools.insert(tool, (session, incarnation));
        }
        live.reservation = Some(Reserved {
            incarnation,
            credentials: Credentials { attention, tool },
            purpose,
            parked: VecDeque::new(),
            dropped: 0,
            agent: AgentState::new(program, seed),
        });
        Ok(Reservation {
            session,
            incarnation,
            purpose,
        })
    }

    /// **The attention capability a reservation's child is to be told** — read once, where its
    /// command is composed. `None` for a token the registry has given up.
    #[must_use]
    pub fn attention_of(&self, token: &Reservation) -> Option<AttentionCap> {
        self.reserved(token.session, token.incarnation)
            .map(|reserved| reserved.credentials.attention)
    }

    /// **Land the reserved child**: it becomes current, the child it replaces is superseded and
    /// its credentials refused, and the lines parked for it are handed back to be delivered.
    ///
    /// A landing that found the child exited or not started commits it ended in the same step:
    /// what its end asks of the pane is computed once, here, from its run state, and kept as its
    /// pending effect; its parked lines are dropped and counted, never replayed (the note's §2.3:
    /// "no parked line can open a run"). A stand-in's commit empties the run state first.
    pub fn commit_child(
        &mut self,
        token: Reservation,
        landing: ChildLanding,
    ) -> Result<ChildCommit<L>, StaleToken> {
        let Some(live) = self.live.get_mut(&token.session) else {
            return Err(token.stale());
        };
        let Some(reserved) = live
            .reservation
            .take_if(|reserved| reserved.incarnation == token.incarnation)
        else {
            return Err(token.stale());
        };
        let superseded = live.current.take().map(|old| {
            unmap(&mut self.attention, &mut self.tools, &old.credentials);
            old.incarnation
        });
        if let Some(old) = superseded {
            forget_connections(&mut self.connections, token.session, old);
        }
        let Reserved {
            incarnation,
            credentials,
            parked,
            dropped,
            mut agent,
            ..
        } = reserved;
        let state = match landing {
            ChildLanding::Running => ChildState::Current,
            ChildLanding::StoodIn => {
                agent.replaced_by_a_stand_in();
                ChildState::Current
            }
            ChildLanding::Exited { cause } => ChildState::Exited {
                effect: Some(agent.ended_by(cause)),
            },
            ChildLanding::NotStarted => {
                agent.not_started();
                ChildState::Exited {
                    effect: Some(agent.ended_by(ExitCause::Own)),
                }
            }
        };
        let ended = matches!(state, ChildState::Exited { .. });
        if ended {
            unmap(&mut self.attention, &mut self.tools, &credentials);
        }
        // Nothing has heard this child yet, so nothing it did is owed a connection.
        drop(agent.take_events());
        // **A fresh ledger for the new child** (the note's §2.8): the superseded child's went with
        // it, its place in a window's queue with it.
        live.current = Some(Child {
            incarnation,
            credentials,
            state,
            agent,
            attention: ChildAttention::default(),
        });
        let (replay, dropped) = if ended {
            (Vec::new(), dropped + parked.len())
        } else {
            (parked.into(), dropped)
        };
        Ok(ChildCommit {
            incarnation,
            superseded,
            ended,
            replay,
            dropped,
        })
    }

    /// **Give the reserved child up**: its spawn was refused, its landing failed, or its pane
    /// went first. Its credentials are unmapped and its parked lines dropped; the number stays
    /// burnt, and the session may reserve again.
    pub fn abort_child(&mut self, token: Reservation) -> Result<ChildAbort, StaleToken> {
        let Some(reserved) = self.live.get_mut(&token.session).and_then(|live| {
            live.reservation
                .take_if(|reserved| reserved.incarnation == token.incarnation)
        }) else {
            return Err(token.stale());
        };
        unmap(&mut self.attention, &mut self.tools, &reserved.credentials);
        Ok(ChildAbort {
            incarnation: reserved.incarnation,
            dropped: reserved.dropped + reserved.parked.len(),
        })
    }

    /// **The reaper saw `{session, incarnation}` exit**, by `cause` as the reaper judged its code.
    /// Only the current, running child is changed: it becomes exited, its credentials and its
    /// connections are refused, and what its end asks of the pane is computed once and kept as
    /// its pending effect. Its open run ends with it, taking its waits and deadlines (the note's
    /// §2.8); the pane's waits stay with the exited child's ledger.
    pub fn child_exited(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
        cause: ExitCause,
    ) -> ExitAnswer {
        let Some(child) = self
            .live
            .get_mut(&session)
            .and_then(|live| live.current.as_mut())
            .filter(|child| child.incarnation == incarnation)
        else {
            return ExitAnswer::Stale;
        };
        match child.state {
            ChildState::Exited { .. } => ExitAnswer::AlreadyExited,
            ChildState::Current => {
                unmap(&mut self.attention, &mut self.tools, &child.credentials);
                child.state = ChildState::Exited {
                    effect: Some(child.agent.ended_by(cause)),
                };
                let events = child.agent.take_events();
                forget_connections(&mut self.connections, session, incarnation);
                self.follow_runs(session, incarnation, &events);
                // **The incarnation's end removes all** (the note's §2.9): what its runs owned went
                // with their ends just now, and the pane's waits go with the process that asked.
                if let Some(child) = self.committed_mut(session, incarnation) {
                    let at = Site {
                        session,
                        incarnation,
                    };
                    let lines = child.attention.forget_child(at).lines;
                    self.attention_lines.extend(lines);
                }
                ExitAnswer::Exited
            }
        }
    }

    /// **The pending effect of an ended child, once**: a second take answers `None`, and so does
    /// a child that is running, superseded or unknown.
    pub fn take_effect(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
    ) -> Option<ChildEnd> {
        match &mut self
            .live
            .get_mut(&session)?
            .current
            .as_mut()
            .filter(|child| child.incarnation == incarnation)?
            .state
        {
            ChildState::Exited { effect } => effect.take(),
            ChildState::Current => None,
        }
    }

    /// **The session ended** (its pane's last road): a standing reservation is aborted, the
    /// current child's credentials are refused, and the id stays issued as a tombstone. Answers
    /// whether it was live.
    pub fn end(&mut self, session: SessionId) -> bool {
        let Some(live) = self.live.remove(&session) else {
            return false;
        };
        if let Some(reserved) = live.reservation {
            unmap(&mut self.attention, &mut self.tools, &reserved.credentials);
        }
        if let Some(child) = live.current {
            unmap(&mut self.attention, &mut self.tools, &child.credentials);
        }
        self.connections
            .retain(|_, connection| connection.session != session);
        true
    }

    /// **Which child an attention capability names**: a reserved or a running one. A capability
    /// of an exited, superseded or aborted child, or of an ended session, names nothing.
    #[must_use]
    pub fn by_attention(&self, capability: AttentionCap) -> Option<Resolved> {
        self.attention
            .get(&capability)
            .and_then(|&(session, incarnation)| self.resolved(session, incarnation))
    }

    /// **Which child a tool credential names**, by its verifier and [`Self::by_attention`]'s rule.
    #[must_use]
    pub fn by_tool(&self, credential: ToolVerifier) -> Option<Resolved> {
        self.tools
            .find(credential)
            .and_then(|(session, incarnation)| self.resolved(session, incarnation))
    }

    /// **Hold a line for a reserved child** until its commit replays it or its abort drops it,
    /// the oldest going first past [`PARKED_BOUND`].
    pub fn park(&mut self, session: SessionId, incarnation: Incarnation, line: L) -> ParkAnswer {
        let Some(reserved) = self
            .live
            .get_mut(&session)
            .and_then(|live| live.reservation.as_mut())
            .filter(|reserved| reserved.incarnation == incarnation)
        else {
            return ParkAnswer::NotReserved;
        };
        let full = reserved.parked.len() >= PARKED_BOUND;
        if full {
            reserved.parked.pop_front();
            reserved.dropped += 1;
        }
        reserved.parked.push_back(line);
        if full {
            ParkAnswer::HeldDroppingOldest
        } else {
            ParkAnswer::Held
        }
    }

    /// **Whether a hand-back's shell is being born in `session`'s place** — a `HandBack`
    /// reservation stands (the note's §2.7: the reservation *is* the hand-back): its pane holds
    /// its tab meanwhile.
    #[must_use]
    pub fn hand_back_reserved(&self, session: SessionId) -> bool {
        self.live
            .get(&session)
            .and_then(|live| live.reservation.as_ref())
            .is_some_and(|reserved| reserved.purpose == ChildPurpose::HandBack)
    }

    /// **The record the layout writes for child `incarnation` of `session`** — reserved or
    /// committed, running or ended by the system: its open run's, or the resume's it was started
    /// as. The one place an agent record is composed (the note's §2.7).
    #[must_use]
    pub fn record(&self, session: SessionId, incarnation: Incarnation) -> Option<AgentRecord> {
        self.agent(session, incarnation)?.record()
    }

    /// **The shell profile the pane was before its agent was resumed in it**, for the layout to
    /// write in place of the profile it was launched as. `None` when the child is no resume, or
    /// its pane's own profile is the agent's.
    #[must_use]
    pub fn hand_back_profile(&self, session: SessionId, incarnation: Incarnation) -> Option<&str> {
        self.agent(session, incarnation)?.hand_back_profile()
    }

    /// Whether the child was reserved as an agent's resume (and no stand-in took its place).
    #[must_use]
    pub fn is_resumed(&self, session: SessionId, incarnation: Incarnation) -> bool {
        self.agent(session, incarnation)
            .is_some_and(AgentState::is_resumed)
    }

    /// Whether the child is a resume its birth started — not one whose folder was gone.
    #[must_use]
    pub fn resume_runs(&self, session: SessionId, incarnation: Incarnation) -> bool {
        self.agent(session, incarnation)
            .is_some_and(AgentState::resume_runs)
    }

    /// **What the child's program is**, for the question "whose hook is this".
    #[must_use]
    pub fn program(&self, session: SessionId, incarnation: Incarnation) -> Option<&ChildProgram> {
        self.agent(session, incarnation).map(AgentState::program)
    }

    /// **The child's open run**, if one is open.
    #[must_use]
    pub fn run(&self, session: SessionId, incarnation: Incarnation) -> Option<AgentEpoch> {
        self.agent(session, incarnation)?.run()
    }

    /// **Hear lines a running child's capability brought**, oldest first (the note's §2.6): each is
    /// placed in a run scope, held for a command its shell has not marked yet, or put at pane
    /// level, and its conversation event folded into its scope's run. Lines for a child that is
    /// not running are all pane-level and change nothing.
    pub fn hear(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
        lines: Vec<(L, HookLine)>,
    ) -> HeardLines<L> {
        let Some(agent) = self.running_agent(session, incarnation) else {
            return HeardLines {
                delivered: lines
                    .into_iter()
                    .map(|(line, _)| HeardLine {
                        line,
                        place: LinePlace::Pane,
                        owner: WaitOwner::Pane,
                    })
                    .collect(),
                record_changed: false,
            };
        };
        let heard = agent.hear(lines);
        let events = agent.take_events();
        self.follow_runs(session, incarnation, &events);
        heard
    }

    /// **The command marks a running child's shell has written** (the note's §2.6, adapter 8):
    /// a command that ended ends its run, and the lines held for a command now marked are placed
    /// and handed back to be delivered.
    pub fn observe_commands(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
        marks: &[ObservedMark],
    ) -> HeardLines<L> {
        let Some(agent) = self.running_agent(session, incarnation) else {
            return HeardLines {
                delivered: Vec::new(),
                record_changed: false,
            };
        };
        let observed = agent.observe_commands(marks);
        let events = agent.take_events();
        self.follow_runs(session, incarnation, &events);
        observed
    }

    /// **An OSC attention row a running child's terminal parsed while command `mark` was running**
    /// (`None`: none was; the note's §2.6, adapter 2): placed in its live scope, where it opens an
    /// anonymous run when none is open, or at pane level.
    pub fn osc_row(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
        mark: Option<u64>,
    ) -> LinePlace {
        let Some(agent) = self.running_agent(session, incarnation) else {
            return LinePlace::Pane;
        };
        let place = agent.osc_row(mark);
        let events = agent.take_events();
        self.follow_runs(session, incarnation, &events);
        place
    }

    /// **A tool connection made by a running child's credential** (the note's §2.6, for MC1):
    /// bound to the child's open run, or a program in the pane until a run opens. `None` for a
    /// child that is not running.
    pub fn connect(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
    ) -> Option<ConnectionId> {
        let bound = self.running_agent(session, incarnation)?.run();
        self.last_connection += 1;
        let id = ConnectionId::new(self.last_connection);
        self.connections.insert(
            id,
            Connection {
                session,
                incarnation,
                bound,
            },
        );
        Some(id)
    }

    /// **A tool connection ended** — its `folio mcp` closed, or the wire lost it: it is gone from
    /// here on, whatever its child and run do. Nothing else is bound to it.
    pub fn disconnect(&mut self, id: ConnectionId) {
        self.connections.remove(&id);
    }

    /// **What a tool connection may act as now**: its run, a program in the pane, or gone.
    #[must_use]
    pub fn connection(&self, id: ConnectionId) -> ConnectionStanding {
        match self.connections.get(&id) {
            None => ConnectionStanding::Gone,
            Some(Connection {
                bound: Some(epoch), ..
            }) => ConnectionStanding::Run(*epoch),
            Some(Connection { bound: None, .. }) => ConnectionStanding::ProgramInPane,
        }
    }

    /// **The child a tool connection was made by**, while the connection is not gone: the tool
    /// face checks that every call on it presents that child's credential (the note's §2.6).
    #[must_use]
    pub fn connection_child(&self, id: ConnectionId) -> Option<(SessionId, Incarnation)> {
        self.connections
            .get(&id)
            .map(|connection| (connection.session, connection.incarnation))
    }

    /// **The attention of the committed child `at` names** — running or exited, the child its
    /// pane shows; `None` for a child that is reserved, superseded or unknown.
    #[must_use]
    pub fn child_attention_at(&self, at: Site) -> Option<&ChildAttention> {
        self.live
            .get(&at.session)?
            .current
            .as_ref()
            .filter(|child| child.incarnation == at.incarnation)
            .map(|child| &child.attention)
    }

    /// [`Self::attention`], for what a window changes in it other than an event: an announcement,
    /// a turn's end, a frame charged, a place surrendered.
    pub fn child_attention_at_mut(&mut self, at: Site) -> Option<&mut ChildAttention> {
        self.committed_mut(at.session, at.incarnation)
            .map(|child| &mut child.attention)
    }

    /// **One attention event for the committed child `at` names — the one door** (the note's
    /// §2.9): applied to its ledger, its clock mirroring it. A wait owned by a run that is not the
    /// child's open run — one that ended, in this hearing or before — is refused: it changes
    /// nothing and says nothing, because the run it would belong to has already removed its
    /// waits. `None` for a child that is not committed.
    pub fn attend(
        &mut self,
        at: Site,
        reach: Reach,
        event: Event,
        places: &mut Places,
        now: Instant,
    ) -> Option<Outcome> {
        let open = self.run(at.session, at.incarnation);
        let child = self.committed_mut(at.session, at.incarnation)?;
        if let Event::StrongWait {
            owner: WaitOwner::Run(epoch),
            ..
        } = &event
            && open != Some(*epoch)
        {
            return Some(Outcome::default());
        }
        Some(child.attention.take_event(at, reach, event, places, now))
    }

    /// **The trace lines the ends of runs wrote since the last take**, oldest first: each run's
    /// waits leaving its child's ledger.
    pub fn take_attention_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.attention_lines)
    }

    /// A run that opened binds the child's unbound connections; one that ended takes its bound
    /// connections with it, for good, and its waits and deadlines from the child's ledger (the
    /// note's §2.9), the lines that writes kept for [`Self::take_attention_lines`].
    fn follow_runs(&mut self, session: SessionId, incarnation: Incarnation, events: &[RunEvent]) {
        for event in events {
            if let RunEvent::Ended(epoch) = *event
                && let Some(child) = self.committed_mut(session, incarnation)
            {
                let at = Site {
                    session,
                    incarnation,
                };
                let lines = child.attention.forget_run(at, epoch).lines;
                self.attention_lines.extend(lines);
            }
            match *event {
                RunEvent::Opened(epoch) => {
                    for connection in self.connections.values_mut() {
                        if connection.session == session
                            && connection.incarnation == incarnation
                            && connection.bound.is_none()
                        {
                            connection.bound = Some(epoch);
                        }
                    }
                }
                RunEvent::Ended(epoch) => self.connections.retain(|_, connection| {
                    !(connection.session == session
                        && connection.incarnation == incarnation
                        && connection.bound == Some(epoch))
                }),
            }
        }
    }

    fn agent(&self, session: SessionId, incarnation: Incarnation) -> Option<&AgentState<L>> {
        let live = self.live.get(&session)?;
        live.current
            .as_ref()
            .filter(|child| child.incarnation == incarnation)
            .map(|child| &child.agent)
            .or_else(|| {
                live.reservation
                    .as_ref()
                    .filter(|reserved| reserved.incarnation == incarnation)
                    .map(|reserved| &reserved.agent)
            })
    }

    fn committed_mut(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
    ) -> Option<&mut Child<L>> {
        self.live
            .get_mut(&session)?
            .current
            .as_mut()
            .filter(|child| child.incarnation == incarnation)
    }

    fn running_agent(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
    ) -> Option<&mut AgentState<L>> {
        self.live
            .get_mut(&session)?
            .current
            .as_mut()
            .filter(|child| {
                child.incarnation == incarnation && matches!(child.state, ChildState::Current)
            })
            .map(|child| &mut child.agent)
    }

    fn reserved(&self, session: SessionId, incarnation: Incarnation) -> Option<&Reserved<L>> {
        self.live
            .get(&session)?
            .reservation
            .as_ref()
            .filter(|reserved| reserved.incarnation == incarnation)
    }

    fn resolved(&self, session: SessionId, incarnation: Incarnation) -> Option<Resolved> {
        let live = self.live.get(&session)?;
        let phase = if live
            .reservation
            .as_ref()
            .is_some_and(|reserved| reserved.incarnation == incarnation)
        {
            ChildPhase::Reserved
        } else if live.current.as_ref().is_some_and(|child| {
            child.incarnation == incarnation && matches!(child.state, ChildState::Current)
        }) {
            ChildPhase::Current
        } else {
            return None;
        };
        Some(Resolved {
            session,
            incarnation,
            phase,
        })
    }
}

impl Reservation {
    const fn stale(&self) -> StaleToken {
        StaleToken {
            session: self.session,
            incarnation: self.incarnation,
        }
    }
}

impl<L> LiveSession<L> {
    const fn new() -> Self {
        Self {
            last: 0,
            current: None,
            reservation: None,
        }
    }
}

fn forget_connections(
    connections: &mut HashMap<ConnectionId, Connection>,
    session: SessionId,
    incarnation: Incarnation,
) {
    connections.retain(|_, connection| {
        connection.session != session || connection.incarnation != incarnation
    });
}

fn unmap(
    attention: &mut HashMap<AttentionCap, (SessionId, Incarnation)>,
    tools: &mut ToolVerifiers,
    credentials: &Credentials,
) {
    attention.remove(&credentials.attention);
    if let Some(tool) = credentials.tool {
        tools.remove(tool);
    }
}

#[cfg(test)]
mod tests;
