//! **The grant door's asks and answers: the card's domain** (V6a, C5; 0.5.0 T-05-CARD;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, "the note" below).
//!
//! Folio's own question, which Folio enforces: an agent asks for a resource — a Folio tier, a named
//! browser profile, a connector account's reads or writes, a hosted server — and the person answers
//! **Allow**, **Deny** or **Always allow**. This module holds what such a question is and the life
//! of each one; it draws nothing, reads no file and keeps no clock. `bt-app` raises the card from
//! it, writes the *Always allow* it answers into `grants.json`, and hands the answer back to
//! whoever asked.
//!
//! **What a card carries is frozen when it is asked** ([`GrantRequest`]): who asks — the session,
//! its child and its agent run, the program as its hook recognised it and the configuration root
//! as the resolver spelled it ([`Requester`]); the resource by its typed id and its generation
//! ([`Resource`]); the operation class; and for a write, the one **execution record** the card is
//! rendered from and the call executes ([`ExecutionRecord`]). Nothing on it changes after the ask:
//! a later call is admitted only if it is that same request ([`Consent::spend_consent`]).
//!
//! **The card's rules** — the owner's packet for 0.5.0, Q2, *assumed* until he rules (the note's
//! §5, "assumed (packet Q2), 2026-12-04"): the card takes no focus and has no default answer, so
//! no key answers it before a person has chosen; `Escape` puts it away and the request keeps
//! waiting ([`GrantAsks::fold_grant_card`]), it is never a Deny; several cards wait in the order
//! they arrived, one shown at a time ([`GrantAsks::shown_ask`]); and an asker's withdrawal, its
//! session's end, its child's replacement or its run's end takes the card away unanswered — it
//! then reads *No longer asked* — and leaves no grant ([`GrantAsks::asker_gone`]).
//!
//! **One answer, one operation** (the note's §5, C5 finding 8). An ask moves from pending to
//! answered once: the first answer takes it out of the queue, so a second click — in another
//! window, or the same one — finds nothing to answer. An Allow is a [`Consent`], neither `Clone`
//! nor `Copy`, spent by value at the effect, so two calls cannot spend one answer. An ask whose
//! asker has gone can no longer be answered at all, so an *Always allow* clicked on it records
//! nothing.
//!
//! **What may never be always allowed** ([`AlwaysBar`]): a resource marked social (the social
//! rule: its post, reply and like are asked every time, on every route — Q35, ruled 2026-11-30); an
//! operation the door asks every time (`pane_focus`, `pane_send`); and anything whose program or
//! configuration root is not established — a persistent grant is keyed by both (Q35's key), and a
//! call without them neither creates one nor uses one. Such a card offers Allow and Deny only, an
//! *Always allow* answered to it anyway is refused ([`NotAnswered::NotOffered`]), and a grant row
//! that matches its key never stands for it ([`GrantRequest::may_use_a_grant`]: never-always
//! before always-allow, the note's precedence).
//!
//! **What *Always allow* is** (the note's §5, Q7 assumed): the person's consent recorded under the
//! program and root the record names — not a proof of a program, and not a barrier against
//! another program of the same user that holds the pane's credential.

use std::collections::VecDeque;
use std::fmt;

use crate::session::{AgentEpoch, Incarnation, SessionId};

// ---------------------------------------------------------------------------
// Who asks
// ---------------------------------------------------------------------------

/// **The agent program, as its hook's line recognised it** — the vendor family (`claude-code`,
/// `codex`), never a display name and never what the caller says about itself. The first half of
/// the grant's key (Q35).
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ProgramName(String);

impl ProgramName {
    /// The program a hook's line named, or `None` for an empty name — no program established.
    #[must_use]
    pub fn recognised(family: &str) -> Option<Self> {
        (!family.is_empty()).then(|| Self(family.to_owned()))
    }

    /// As the record spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// **The agent's configuration root, as the root resolver spelled it** (the note's §5, *the
/// canonical root*): the second half of the grant's key. Only the resolver (ticket 22) mints one; a
/// root it could not resolve is `None` on the [`Requester`], and matches no grant and creates none.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ConfigRoot(String);

impl ConfigRoot {
    /// The root the resolver answered, or `None` for an empty spelling — no root established.
    #[must_use]
    pub fn resolved(spelled: &str) -> Option<Self> {
        (!spelled.is_empty()).then(|| Self(spelled.to_owned()))
    }

    /// As the record spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// **Who asks**: the session (the pane), its child and the agent run the call came from (C1's
/// identity, the session registry's), and the program and configuration root a persistent grant is
/// keyed by, each `None` while it is not established.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Requester {
    session: SessionId,
    incarnation: Incarnation,
    run: AgentEpoch,
    program: Option<ProgramName>,
    root: Option<ConfigRoot>,
}

impl Requester {
    /// A run of a session's child, its program and root not established yet.
    #[must_use]
    pub const fn new(session: SessionId, incarnation: Incarnation, run: AgentEpoch) -> Self {
        Self {
            session,
            incarnation,
            run,
            program: None,
            root: None,
        }
    }

    /// The program its hook recognised.
    #[must_use]
    pub fn with_program(mut self, program: ProgramName) -> Self {
        self.program = Some(program);
        self
    }

    /// The configuration root the resolver answered.
    #[must_use]
    pub fn with_root(mut self, root: ConfigRoot) -> Self {
        self.root = Some(root);
        self
    }

    #[must_use]
    pub const fn session(&self) -> SessionId {
        self.session
    }

    #[must_use]
    pub const fn incarnation(&self) -> Incarnation {
        self.incarnation
    }

    #[must_use]
    pub const fn run(&self) -> AgentEpoch {
        self.run
    }

    #[must_use]
    pub const fn program(&self) -> Option<&ProgramName> {
        self.program.as_ref()
    }

    #[must_use]
    pub const fn root(&self) -> Option<&ConfigRoot> {
        self.root.as_ref()
    }
}

// ---------------------------------------------------------------------------
// What is asked for
// ---------------------------------------------------------------------------

/// **The kinds of resource a card can ask for** (the note's §5, *typed resource ids*).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ResourceKind {
    /// A Folio tier (T3a, T3b), by its name.
    Tier,
    /// A named browser profile, by Folio's UUID.
    Profile,
    /// A mail account, by Folio's UUID.
    Mail,
    /// A calendar, by Folio's UUID.
    Calendar,
    /// A hosted server, by its server id.
    Server,
}

impl ResourceKind {
    /// The id's prefix: `tier:`, `profile:`, `mail:`, `calendar:`, `server:`.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Tier => "tier",
            Self::Profile => "profile",
            Self::Mail => "mail",
            Self::Calendar => "calendar",
            Self::Server => "server",
        }
    }
}

/// **A typed resource id**: its kind and the id Folio minted for it. A label, an address, an ICS
/// address or a password is never one.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ResourceId {
    kind: ResourceKind,
    id: String,
}

impl ResourceId {
    /// `kind:id`, or `None` for an empty id or one holding a control character.
    #[must_use]
    pub fn new(kind: ResourceKind, id: &str) -> Option<Self> {
        (!id.is_empty() && !id.chars().any(char::is_control)).then(|| Self {
            kind,
            id: id.to_owned(),
        })
    }

    #[must_use]
    pub const fn kind(&self) -> ResourceKind {
        self.kind
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl fmt::Display for ResourceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.kind.prefix(), self.id)
    }
}

/// **What stands behind a resource id, counted** (the note's §5): it changes when another mailbox,
/// server or account is signed into, another ICS address is pasted, a hosted server's command is
/// edited. A grant holds for the generation it was given under and no other.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Generation(u64);

impl Generation {
    #[must_use]
    pub const fn new(count: u64) -> Self {
        Self(count)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// **The resource a card asks for**: its id, its generation, whether the person marked it social
/// (a social site's profile, a social-marked hosted server), and the label the card names it by —
/// for the eye only, never part of an identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resource {
    id: ResourceId,
    generation: Generation,
    social: bool,
    label: String,
}

impl Resource {
    #[must_use]
    pub fn new(id: ResourceId, generation: Generation, label: &str) -> Self {
        Self {
            id,
            generation,
            social: false,
            label: label.to_owned(),
        }
    }

    /// Marked social: never always allowed, whatever else says so.
    #[must_use]
    pub const fn marked_social(mut self) -> Self {
        self.social = true;
        self
    }

    #[must_use]
    pub const fn id(&self) -> &ResourceId {
        &self.id
    }

    #[must_use]
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    #[must_use]
    pub const fn is_social(&self) -> bool {
        self.social
    }

    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

/// **The operation class**: the last part of the grant's key.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum OperationClass {
    Read,
    Operate,
    Write,
}

/// **A write, as it will run** (the note's §5, *a fixed execution record per write*; C5 finding 3):
/// made once, before the card is shown, by the tool that will execute it. The card is rendered from
/// it and the call executes it; at the effect the call's record is compared with this one whole
/// ([`Consent::spend_consent`]). Immutable once built: every field is set by the builder and none
/// has a setter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionRecord {
    /// The operation id the call carries (C6), which a transport's retry repeats.
    operation: String,
    /// The tool that executes it.
    tool: String,
    /// What it writes to: the recipients, the calendar and event, the pane.
    target: String,
    /// Every argument that bears on the effect, by name, in the tool's order.
    effect: Vec<(String, String)>,
    /// The revisions the write depends on — an event's version, a page's address — by name.
    revisions: Vec<(String, String)>,
}

impl ExecutionRecord {
    #[must_use]
    pub fn new(operation: &str, tool: &str, target: &str) -> Self {
        Self {
            operation: operation.to_owned(),
            tool: tool.to_owned(),
            target: target.to_owned(),
            effect: Vec::new(),
            revisions: Vec::new(),
        }
    }

    /// One more argument that bears on the effect.
    #[must_use]
    pub fn with_effect(mut self, name: &str, value: &str) -> Self {
        self.effect.push((name.to_owned(), value.to_owned()));
        self
    }

    /// One more revision the write depends on.
    #[must_use]
    pub fn with_revision(mut self, name: &str, value: &str) -> Self {
        self.revisions.push((name.to_owned(), value.to_owned()));
        self
    }

    #[must_use]
    pub fn operation(&self) -> &str {
        &self.operation
    }

    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }

    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    #[must_use]
    pub fn effect(&self) -> &[(String, String)] {
        &self.effect
    }

    #[must_use]
    pub fn revisions(&self) -> &[(String, String)] {
        &self.revisions
    }
}

/// **The operation a card asks about**: a read, an operation, or a write with the record it runs.
/// A write without its record cannot be asked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Operation {
    Read,
    Operate,
    Write(ExecutionRecord),
}

impl Operation {
    #[must_use]
    pub const fn class(&self) -> OperationClass {
        match self {
            Self::Read => OperationClass::Read,
            Self::Operate => OperationClass::Operate,
            Self::Write(_) => OperationClass::Write,
        }
    }

    /// The record a write runs, `None` for a read or an operation.
    #[must_use]
    pub const fn record(&self) -> Option<&ExecutionRecord> {
        match self {
            Self::Write(record) => Some(record),
            Self::Read | Self::Operate => None,
        }
    }
}

/// **Why a card offers no *Always allow***, in the precedence the note gives them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlwaysBar {
    /// The resource is marked social: asked every time, on every route.
    Social,
    /// The door asks this operation every time (`pane_focus`, `pane_send`).
    EveryTime,
    /// The program the call came from is not established.
    ProgramUnknown,
    /// The configuration root is not established.
    RootUnresolved,
}

/// **One answer a card offers.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrantChoice {
    Allow,
    Deny,
    AlwaysAllow,
}

/// **The key an *Always allow* is recorded under** (Q35, ruled 2026-11-30): the agent program, its
/// configuration root, the resource id and the operation class. The generation is kept beside it
/// ([`AlwaysRecord`]) and must match too.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct GrantKey {
    pub program: ProgramName,
    pub root: ConfigRoot,
    pub resource: ResourceId,
    pub class: OperationClass,
}

/// **What an *Always allow* asks the record to hold**: the key and the generation it was given
/// under.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AlwaysRecord {
    pub key: GrantKey,
    pub generation: Generation,
}

/// **One question a card asks**, frozen when it is asked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GrantRequest {
    requester: Requester,
    resource: Resource,
    operation: Operation,
    /// The agent's own words for why it asks, shown as the agent's.
    reason: Option<String>,
    /// The door asks this every time (`pane_focus`, `pane_send`).
    every_time: bool,
}

impl GrantRequest {
    #[must_use]
    pub const fn new(requester: Requester, resource: Resource, operation: Operation) -> Self {
        Self {
            requester,
            resource,
            operation,
            reason: None,
            every_time: false,
        }
    }

    /// The agent's reason, which the card shows as the agent's words.
    #[must_use]
    pub fn with_reason(mut self, reason: &str) -> Self {
        self.reason = Some(reason.to_owned());
        self
    }

    /// An operation the door asks every time: never always allowed.
    #[must_use]
    pub const fn asked_every_time(mut self) -> Self {
        self.every_time = true;
        self
    }

    /// **The resource marked social after the request was composed** — the grant door's word
    /// when the person marked a profile as a social site's (T-05-GRANT-DOOR): never always
    /// allowed, whatever a row or a switch says.
    #[must_use]
    pub const fn with_social_resource(mut self) -> Self {
        self.resource.social = true;
        self
    }

    /// Whether the door asks this every time ([`Self::asked_every_time`]).
    #[must_use]
    pub const fn asks_every_time(&self) -> bool {
        self.every_time
    }

    #[must_use]
    pub const fn requester(&self) -> &Requester {
        &self.requester
    }

    #[must_use]
    pub const fn resource(&self) -> &Resource {
        &self.resource
    }

    #[must_use]
    pub const fn operation(&self) -> &Operation {
        &self.operation
    }

    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// **Why this card offers no *Always allow***, or `None` when it does: a social resource first,
    /// then an operation asked every time, then an unestablished program, then an unestablished root.
    #[must_use]
    pub const fn always_bar(&self) -> Option<AlwaysBar> {
        if self.resource.social {
            Some(AlwaysBar::Social)
        } else if self.every_time {
            Some(AlwaysBar::EveryTime)
        } else if self.requester.program.is_none() {
            Some(AlwaysBar::ProgramUnknown)
        } else if self.requester.root.is_none() {
            Some(AlwaysBar::RootUnresolved)
        } else {
            None
        }
    }

    /// **The answers this card offers**, in the order they are listed: Allow and Deny always, and
    /// *Always allow* only when nothing bars it ([`Self::always_bar`]).
    #[must_use]
    pub fn grant_choices(&self) -> Vec<GrantChoice> {
        let mut choices = vec![GrantChoice::Allow, GrantChoice::Deny];
        if self.always_bar().is_none() {
            choices.push(GrantChoice::AlwaysAllow);
        }
        choices
    }

    /// **The key an *Always allow* would be recorded under**, `None` when one is barred.
    #[must_use]
    pub fn grant_key_of(&self) -> Option<GrantKey> {
        if self.always_bar().is_some() {
            return None;
        }
        Some(GrantKey {
            program: self.requester.program.clone()?,
            root: self.requester.root.clone()?,
            resource: self.resource.id.clone(),
            class: self.operation.class(),
        })
    }

    /// **Whether a recorded grant may stand for this request**: one keyed as it would be
    /// ([`Self::grant_key_of`]), given under the resource's current generation. Never for a request
    /// an *Always allow* is barred from — a social resource's, one asked every time, one without its
    /// program or root — whatever a row says: never-always comes before always-allow (the note's
    /// precedence). `granted` is the generation the row was recorded under.
    #[must_use]
    pub fn may_use_a_grant(&self, key: &GrantKey, granted: Generation) -> bool {
        self.grant_key_of().is_some_and(|own| own == *key) && granted == self.resource.generation
    }
}

// ---------------------------------------------------------------------------
// The asks
// ---------------------------------------------------------------------------

/// **One card's identity**: one object, across every window that shows it. Never reused.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AskId(u64);

impl fmt::Display for AskId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ask {}", self.0)
    }
}

/// **What a shown card says**: the question, or that it is no longer asked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AskShows {
    Asking,
    NoLongerAsked,
}

/// One ask's state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AskState {
    /// Waiting for an answer; `folded` once `Escape` put it away.
    Pending { folded: bool },
    /// Its asker withdrew or went: unanswerable, shown as *No longer asked* until it is retired.
    NoLongerAsked,
}

struct Ask {
    id: AskId,
    request: GrantRequest,
    state: AskState,
}

/// **An asker that has gone** — each takes away the cards it asked, unanswered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gone {
    /// The session ended: every card of the pane.
    Session(SessionId),
    /// The session's child was replaced or exited: every card of that child.
    Child(SessionId, Incarnation),
    /// An agent run ended while its shell lives on: every card of that run.
    Run(SessionId, Incarnation, AgentEpoch),
}

impl Gone {
    fn took(self, requester: &Requester) -> bool {
        match self {
            Self::Session(session) => session == requester.session,
            Self::Child(session, incarnation) => {
                session == requester.session && incarnation == requester.incarnation
            }
            Self::Run(session, incarnation, run) => {
                session == requester.session
                    && incarnation == requester.incarnation
                    && run == requester.run
            }
        }
    }
}

/// **How an answer was taken.**
#[derive(Debug)]
pub enum Answered {
    /// Allow: this operation, once.
    Allowed(Consent),
    /// Deny.
    Denied,
    /// *Always allow*: this operation, and the record to keep.
    AlwaysAllowed(Consent, AlwaysRecord),
}

/// **Why an answer was not taken.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotAnswered {
    /// No such ask is waiting: it was answered already, retired, or never asked.
    NotAsked,
    /// Its asker withdrew or went.
    NoLongerAsked,
    /// The card does not offer that answer (an *Always allow* it is barred from).
    NotOffered,
}

/// **The cards waiting for an answer, in the order they arrived** — one queue for the process,
/// keyed by C1's session through each request's [`Requester`].
#[derive(Default)]
pub struct GrantAsks {
    issued: u64,
    asks: VecDeque<Ask>,
}

impl GrantAsks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// **Ask**: the request joins the queue behind every card already waiting.
    pub fn ask_grant(&mut self, request: GrantRequest) -> AskId {
        self.issued += 1;
        let id = AskId(self.issued);
        self.asks.push_back(Ask {
            id,
            request,
            state: AskState::Pending { folded: false },
        });
        id
    }

    /// **The card a window shows**: the first in arrival order that is not put away — a question,
    /// or one no longer asked that has not been retired. `None` when nothing is to be shown.
    #[must_use]
    pub fn shown_ask(&self) -> Option<(AskId, &GrantRequest, AskShows)> {
        self.asks.iter().find_map(|ask| match ask.state {
            AskState::Pending { folded: false } => Some((ask.id, &ask.request, AskShows::Asking)),
            AskState::Pending { folded: true } => None,
            AskState::NoLongerAsked => Some((ask.id, &ask.request, AskShows::NoLongerAsked)),
        })
    }

    /// **The card one pane shows**: [`Self::shown_ask`] among the asks `session` made — the
    /// strip a pane wears is its own agent's question, in the order that pane's agent asked.
    #[must_use]
    pub fn shown_ask_of(&self, session: SessionId) -> Option<(AskId, &GrantRequest, AskShows)> {
        self.asks
            .iter()
            .filter(|ask| ask.request.requester.session == session)
            .find_map(|ask| match ask.state {
                AskState::Pending { folded: false } => {
                    Some((ask.id, &ask.request, AskShows::Asking))
                }
                AskState::Pending { folded: true } => None,
                AskState::NoLongerAsked => Some((ask.id, &ask.request, AskShows::NoLongerAsked)),
            })
    }

    /// **How many more of `session`'s asks wait behind `shown`**, put away or not — the strip's
    /// *n more*.
    #[must_use]
    pub fn waiting_behind(&self, session: SessionId, shown: AskId) -> usize {
        self.asks
            .iter()
            .filter(|ask| {
                ask.id != shown
                    && ask.request.requester.session == session
                    && matches!(ask.state, AskState::Pending { .. })
            })
            .count()
    }

    /// **Every card no longer asked whose pane is gone, retired**: `seen` answers whether a
    /// session's pane can still show it. Answers the asks retired.
    pub fn retire_unseen(&mut self, seen: impl Fn(SessionId) -> bool) -> Vec<AskId> {
        let mut retired = Vec::new();
        self.asks.retain(|ask| {
            let gone = ask.state == AskState::NoLongerAsked && !seen(ask.request.requester.session);
            if gone {
                retired.push(ask.id);
            }
            !gone
        });
        retired
    }

    /// The request an ask holds, while it is in the queue.
    #[must_use]
    pub fn request_of(&self, id: AskId) -> Option<&GrantRequest> {
        self.asks
            .iter()
            .find(|ask| ask.id == id)
            .map(|ask| &ask.request)
    }

    /// **How many asks wait for an answer**, put away or not.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.asks
            .iter()
            .filter(|ask| matches!(ask.state, AskState::Pending { .. }))
            .count()
    }

    /// **`Escape`, or the card's `×`: put it away.** A waiting card is folded and keeps waiting —
    /// it is not a Deny, and the asker hears nothing; a card no longer asked is retired. Answers
    /// whether anything changed.
    pub fn fold_grant_card(&mut self, id: AskId) -> bool {
        let Some(at) = self.asks.iter().position(|ask| ask.id == id) else {
            return false;
        };
        match self.asks[at].state {
            AskState::Pending { folded: false } => {
                self.asks[at].state = AskState::Pending { folded: true };
                true
            }
            AskState::Pending { folded: true } => false,
            AskState::NoLongerAsked => {
                self.asks.remove(at);
                true
            }
        }
    }

    /// **The folded cards shown again**, in their arrival order. Answers whether any was folded.
    pub fn raise_folded(&mut self) -> bool {
        let mut raised = false;
        for ask in &mut self.asks {
            if ask.state == (AskState::Pending { folded: true }) {
                ask.state = AskState::Pending { folded: false };
                raised = true;
            }
        }
        raised
    }

    /// **The questions `session` asked that were put away**: the oldest of them, and how many
    /// there are. `None` when none of its questions is put away.
    #[must_use]
    pub fn folded_of(&self, session: SessionId) -> Option<(AskId, &GrantRequest, usize)> {
        let mut folded = self.asks.iter().filter(|ask| {
            ask.request.requester.session == session
                && ask.state == (AskState::Pending { folded: true })
        });
        let oldest = folded.next()?;
        Some((oldest.id, &oldest.request, 1 + folded.count()))
    }

    /// **The oldest question `session` put away, shown again** — the person's way back to it. Its
    /// place in the queue is the one it arrived in; nothing is said to its asker. Answers the
    /// ask raised, `None` when none was put away.
    pub fn raise_oldest_folded_of(&mut self, session: SessionId) -> Option<AskId> {
        let ask = self.asks.iter_mut().find(|ask| {
            ask.request.requester.session == session
                && ask.state == (AskState::Pending { folded: true })
        })?;
        ask.state = AskState::Pending { folded: false };
        Some(ask.id)
    }

    /// **Every ask ended, the process going** — the queue emptied. Answers the asks that were
    /// still waiting for an answer, in arrival order: each asker is owed *no longer asked*.
    pub fn end_every_ask(&mut self) -> Vec<AskId> {
        self.asks
            .drain(..)
            .filter(|ask| matches!(ask.state, AskState::Pending { .. }))
            .map(|ask| ask.id)
            .collect()
    }

    /// **The person's answer**, taken once. A folded card is answered as a shown one is.
    ///
    /// # Errors
    ///
    /// [`NotAnswered`]: no such ask waits, its asker went, or the card does not offer `choice`. A
    /// refused answer changes nothing.
    pub fn answer_grant(
        &mut self,
        id: AskId,
        choice: GrantChoice,
    ) -> Result<Answered, NotAnswered> {
        let at = self
            .asks
            .iter()
            .position(|ask| ask.id == id)
            .ok_or(NotAnswered::NotAsked)?;
        let ask = &self.asks[at];
        if ask.state == AskState::NoLongerAsked {
            return Err(NotAnswered::NoLongerAsked);
        }
        if !ask.request.grant_choices().contains(&choice) {
            return Err(NotAnswered::NotOffered);
        }
        let ask = self.asks.remove(at).ok_or(NotAnswered::NotAsked)?;
        let always = ask.request.grant_key_of();
        let consent = Consent {
            ask: ask.id,
            request: ask.request,
        };
        Ok(match choice {
            GrantChoice::Allow => Answered::Allowed(consent),
            GrantChoice::Deny => Answered::Denied,
            GrantChoice::AlwaysAllow => {
                // Offered only when the key exists (`grant_choices`).
                let key = always.ok_or(NotAnswered::NotOffered)?;
                let generation = consent.request.resource.generation;
                Answered::AlwaysAllowed(consent, AlwaysRecord { key, generation })
            }
        })
    }

    /// **The asker withdrew this ask**: it can no longer be answered and reads *No longer asked*.
    /// Answers whether it was waiting.
    pub fn withdraw_ask(&mut self, id: AskId) -> bool {
        match self.asks.iter_mut().find(|ask| ask.id == id) {
            Some(ask) if matches!(ask.state, AskState::Pending { .. }) => {
                ask.state = AskState::NoLongerAsked;
                true
            }
            _ => false,
        }
    }

    /// **An asker has gone**: every waiting card it asked can no longer be answered and reads *No
    /// longer asked*; a card it had folded is taken away at once, since nobody is looking at it.
    /// Answers every ask that was waiting, in arrival order, so each asker's road hears that its
    /// question went unanswered.
    pub fn asker_gone(&mut self, gone: Gone) -> Vec<AskId> {
        self.end_asks_unless(|requester| !gone.took(requester))
    }

    /// **[`Self::asker_gone`] for every asker `live` no longer answers for** — the form an adapter
    /// that holds the session registry asks it in: whether a requester's session, child and run
    /// are still the running ones.
    pub fn end_asks_unless(&mut self, live: impl Fn(&Requester) -> bool) -> Vec<AskId> {
        let mut ended = Vec::new();
        for ask in &mut self.asks {
            if let AskState::Pending { folded } = ask.state
                && !live(&ask.request.requester)
            {
                ended.push((ask.id, folded));
                ask.state = AskState::NoLongerAsked;
            }
        }
        self.asks
            .retain(|ask| !ended.iter().any(|(id, folded)| *folded && *id == ask.id));
        ended.into_iter().map(|(id, _)| id).collect()
    }

    /// **A card no longer asked has been seen and goes.** Answers whether it was there.
    pub fn retire_ask(&mut self, id: AskId) -> bool {
        let before = self.asks.len();
        self.asks
            .retain(|ask| !(ask.id == id && ask.state == AskState::NoLongerAsked));
        self.asks.len() != before
    }
}

// ---------------------------------------------------------------------------
// The consent
// ---------------------------------------------------------------------------

/// **An Allow, for the one operation its card asked about.** Neither `Clone` nor `Copy`: it is
/// spent once, by value, where the action runs.
#[derive(Debug)]
pub struct Consent {
    ask: AskId,
    request: GrantRequest,
}

/// **Why a consent was not spent on a call.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpendRefusal {
    /// Another session, child, run, program or root than the one that asked.
    OtherCaller,
    /// Another resource.
    OtherResource,
    /// The resource's generation changed since the card was shown.
    OtherGeneration,
    /// Another operation class.
    OtherOperation,
    /// The write's record differs from the one the card showed.
    PayloadChanged,
}

impl Consent {
    /// The ask it answers.
    #[must_use]
    pub const fn ask(&self) -> AskId {
        self.ask
    }

    /// The request as it was asked.
    #[must_use]
    pub const fn request(&self) -> &GrantRequest {
        &self.request
    }

    /// **Spend it on the call as it stands at its effect** (`at`, rebuilt by the door from the call
    /// itself): admitted only if it is the request the card asked — the same caller, the same
    /// resource at the same generation, the same operation and, for a write, the same execution
    /// record. Spent either way.
    ///
    /// # Errors
    ///
    /// [`SpendRefusal`]: the first difference found, in that order.
    pub fn spend_consent(self, at: &GrantRequest) -> Result<(), SpendRefusal> {
        let asked = &self.request;
        if asked.requester != at.requester {
            return Err(SpendRefusal::OtherCaller);
        }
        if asked.resource.id != at.resource.id {
            return Err(SpendRefusal::OtherResource);
        }
        if asked.resource.generation != at.resource.generation {
            return Err(SpendRefusal::OtherGeneration);
        }
        if asked.operation.class() != at.operation.class() {
            return Err(SpendRefusal::OtherOperation);
        }
        if asked.operation != at.operation {
            return Err(SpendRefusal::PayloadChanged);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
