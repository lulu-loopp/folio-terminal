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
//! | an [`AttentionCap`], a [`ToolCap`] | [`Registry::reserve_child`], beside the incarnation | with the incarnation |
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
//! the child already dead or never started — runs the caller's outcome once, when the transition
//! is admitted, and keeps what it answered as the child's one pending effect;
//! [`Registry::take_effect`] moves it out, and a second take answers `None`.
//!
//! **What stays out.** The agent run state and `agent_epoch` (the note's §2.6, §2.7: A3c), the
//! attention ledger (A4), and every view fact: a registry never learns which window, tab or seat
//! shows a session (§1, §3.3).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::num::NonZeroU32;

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

/// **The credential one child's tool connections present** (`FOLIO_TOOL_CAP`, T2): minted with
/// its incarnation when the adapter supplies the bits, held as a verifier, and looked up only by
/// [`Registry::by_tool`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ToolCap(u128);

impl ToolCap {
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

/// **The fresh bits one child's credentials are made of**, drawn by the adapter for each
/// reservation. `tool` is `None` until the tool credential has a reader (T2).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FreshCredentials {
    pub attention: u128,
    pub tool: Option<u128>,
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
    /// The child had already exited, with this code if it left one.
    Exited { code: Option<u32> },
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
/// `L` is a line the attention routing parks for a reserved child; `E` is the effect a child's
/// end leaves for the adapter to take once (`bt-app`'s agent resume outcome until A3c moves the
/// run state in here).
#[derive(Debug)]
pub struct Registry<L, E> {
    boot: Boot,
    /// Every id issued in this boot, live and ended: an ended session is a tombstone, and none of
    /// these is ever issued again.
    issued: HashSet<SessionId>,
    live: HashMap<SessionId, LiveSession<L, E>>,
    attention: HashMap<AttentionCap, (SessionId, Incarnation)>,
    tools: HashMap<ToolCap, (SessionId, Incarnation)>,
}

#[derive(Debug)]
struct LiveSession<L, E> {
    /// The last number issued to a child of this session; 0 before the first.
    last: u32,
    current: Option<Child<E>>,
    reservation: Option<Reserved<L>>,
}

#[derive(Debug)]
struct Credentials {
    attention: AttentionCap,
    tool: Option<ToolCap>,
}

#[derive(Debug)]
struct Child<E> {
    incarnation: Incarnation,
    credentials: Credentials,
    state: ChildState<E>,
}

#[derive(Debug)]
enum ChildState<E> {
    Current,
    Exited { effect: Option<E> },
}

#[derive(Debug)]
struct Reserved<L> {
    incarnation: Incarnation,
    credentials: Credentials,
    parked: VecDeque<L>,
    dropped: usize,
}

impl<L, E> Registry<L, E> {
    /// An empty registry for the process whose run is `boot`.
    #[must_use]
    pub fn new(boot: Boot) -> Self {
        Self {
            boot,
            issued: HashSet::new(),
            live: HashMap::new(),
            attention: HashMap::new(),
            tools: HashMap::new(),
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

    /// Whether `session` is live (issued and not ended).
    #[must_use]
    pub fn is_live(&self, session: SessionId) -> bool {
        self.live.contains_key(&session)
    }

    /// **Reserve the next child of `session`** and mint its credentials from `fresh`.
    ///
    /// The number is burnt from here on, whether the child lands or not. Lines its attention
    /// capability brings before the landing are parked ([`Self::park`]).
    pub fn reserve_child(
        &mut self,
        session: SessionId,
        purpose: ChildPurpose,
        fresh: FreshCredentials,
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
        let tool = fresh.tool.map(ToolCap);
        if self.attention.contains_key(&attention)
            || tool.is_some_and(|tool| self.tools.contains_key(&tool))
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
            parked: VecDeque::new(),
            dropped: 0,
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
    /// `outcome` runs once, here, and what it answers is the child's pending effect; its parked
    /// lines are dropped and counted, never replayed (the note's §2.3: "no parked line can open a
    /// run"). A running child's commit never runs `outcome`.
    pub fn commit_child(
        &mut self,
        token: Reservation,
        landing: ChildLanding,
        outcome: impl FnOnce() -> E,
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
        let ended = !matches!(landing, ChildLanding::Running);
        let state = if ended {
            unmap(&mut self.attention, &mut self.tools, &reserved.credentials);
            ChildState::Exited {
                effect: Some(outcome()),
            }
        } else {
            ChildState::Current
        };
        live.current = Some(Child {
            incarnation: reserved.incarnation,
            credentials: reserved.credentials,
            state,
        });
        let (replay, dropped) = if ended {
            (Vec::new(), reserved.dropped + reserved.parked.len())
        } else {
            (reserved.parked.into(), reserved.dropped)
        };
        Ok(ChildCommit {
            incarnation: reserved.incarnation,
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

    /// **The reaper saw `{session, incarnation}` exit.** Only the current, running child is
    /// changed: it becomes exited, its credentials are refused, and `outcome` runs once to leave
    /// its pending effect. The exit's code is the reaper's to judge, not the registry's.
    pub fn child_exited(
        &mut self,
        session: SessionId,
        incarnation: Incarnation,
        outcome: impl FnOnce() -> E,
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
                    effect: Some(outcome()),
                };
                ExitAnswer::Exited
            }
        }
    }

    /// **The pending effect of an ended child, once**: a second take answers `None`, and so does
    /// a child that is running, superseded or unknown.
    pub fn take_effect(&mut self, session: SessionId, incarnation: Incarnation) -> Option<E> {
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

    /// **Which child a tool credential names**, by [`Self::by_attention`]'s rule.
    #[must_use]
    pub fn by_tool(&self, credential: ToolCap) -> Option<Resolved> {
        self.tools
            .get(&credential)
            .and_then(|&(session, incarnation)| self.resolved(session, incarnation))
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

impl<L, E> LiveSession<L, E> {
    const fn new() -> Self {
        Self {
            last: 0,
            current: None,
            reservation: None,
        }
    }
}

fn unmap(
    attention: &mut HashMap<AttentionCap, (SessionId, Incarnation)>,
    tools: &mut HashMap<ToolCap, (SessionId, Incarnation)>,
    credentials: &Credentials,
) {
    attention.remove(&credentials.attention);
    if let Some(tool) = credentials.tool {
        tools.remove(&tool);
    }
}

#[cfg(test)]
mod tests;
