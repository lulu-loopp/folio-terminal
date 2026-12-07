//! **The grant door: between a call's admission and its effect** (C5, T3a, T3b; 0.5.0
//! T-05-GRANT-DOOR; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, "the note"
//! below).
//!
//! Every call that needs the person's grant — reading another tab, a named browser profile, a
//! connector account's reads or writes, a hosted server's tool, Folio's *operate* tier — passes
//! here after the face has checked who calls ([`super::ToolFace::admit`]) and before its effect
//! runs. The door reads no window, no clock and no file: what stands now is asked of the
//! application through [`DoorFacts`] (the resource's generation, the profile's two marks of
//! ticket 10, the rows of `grants.json`, the master switch), and the card is raised by the face's
//! host through the grant card's seam (`bt-app`'s `GrantDesk::ask_grant`).
//!
//! **The decision, one order, at the effect-admission point** ([`GrantDoor::door_decides`]; the
//! note's *precedence: deny > never-always > always-allow > ask*):
//!
//! 1. **deny** — any refusal wins: the resource gone or of another generation than the call was
//!    composed under; the configuration root resolved again to another folder (or to none) since
//!    the call arrived; a hosted server's write while 0.5.0 offers hosted servers' reads only
//!    ([`HostedWrites`], the owner's packet Q8 as the coordinator set it for 0.5.0); the person's
//!    Deny, a card no longer asked, a consent spent on another call
//!    ([`GrantDoor::answer_at_door`]); a revoked grant ([`GrantDoor::revoke_access`]);
//! 2. **never-always** — a fresh card every time, whatever a row, the master switch or a held
//!    Allow says: a resource marked social (a social site's profile — ticket 10's *Social sites*
//!    mark — or a social-marked hosted server, every tool of which is a social write), and an
//!    operation the door asks every time (`pane_focus`, `pane_send`, an act on a profile marked
//!    *Ask before acting*, a hosted server's write when the owner lets hosted writes through);
//! 3. **always-allow** — a row of `grants.json` keyed as the request would be and of the current
//!    generation; the master switch *Signed-in profiles are always allowed* for a named profile;
//!    or an Allow the person gave that still holds ([`allow_lifetime`], Q9);
//! 4. **ask** — the card, whose answer is applied once ([`GrantDoor::answer_at_door`]).
//!
//! **How long an Allow holds** (the note's table; the owner's packet Q9, *assumed*): *read other*
//! for the agent run in its session; a connector account's reads and a hosted server's reads for
//! the agent run, that account or server; a named profile's reads and acts for the pane the
//! answer opened or acted on, while it lives; every write, every *operate* of the tier and every
//! operation asked every time for that call alone. An Allow is never written anywhere: it lives in
//! this process, keyed by the run, and goes with it — only *Always allow* is a row.
//!
//! **The record shown is the record executed** (T3a; C5 finding 3): a call admitted here carries
//! the request it was admitted under, the write's [`ExecutionRecord`] frozen in it; where the
//! effect runs — after any preparation — the call as it stands is compared with it whole
//! ([`GrantDoor::execute_admitted`]), and a difference refuses it. A call the door asks every
//! time runs only on a card answered for it, whatever admitted it.
//!
//! **Revoke ends access in flight, and says so honestly** (T3b; C5 finding 5; the owner's packet
//! Q10, *assumed*): [`GrantDoor::revoke_access`] drops every Allow held under the key, refuses
//! every call admitted under it and not yet run, hands back every call running under it — the
//! face ends each `outcome_unknown:revoked` (*cancelled; the other side may already have acted*)
//! and never retries one — and names the named-profile panes and the hosted instances the grant
//! admitted, for the host to close and stop. The row itself is `grants.json`'s owner's to take
//! out (`bt-app`'s `GrantStore::revoke_grant`), which calls this door through its hook.

use std::collections::BTreeMap;

use crate::grant::{
    AlwaysRecord, AskId, ConfigRoot, Consent, Generation, GrantKey, GrantRequest, OperationClass,
    Requester, ResourceId, ResourceKind, SpendRefusal,
};
use crate::session::BrowserPaneId;

use super::OperationId;

/// **The generation of a Folio tier**: nothing stands behind a tier that could change, so every
/// tier is at this one.
pub const TIER_GENERATION: Generation = Generation::new(0);

/// **The tier *read other*'s name** (T3a): reading a pane of another tab.
pub const READ_OTHER_TIER: &str = "read_other";

// ---------------------------------------------------------------------------
// What the door asks of the application
// ---------------------------------------------------------------------------

/// **A named browser profile's two marks** (ticket 10's *Ask before acting* and *Social sites*,
/// read through its seam): an act on a profile marked *Ask before acting* is asked every time
/// (its reads are not: the browser note §6, "read freely"); a profile marked social is never
/// always allowed, and its writes are asked every time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ProfileMarks {
    pub ask_before_acting: bool,
    pub social: bool,
}

/// **What 0.5.0 does with a hosted server's tool that is not a read** — its writes and its acts
/// (the owner's packet Q8). The coordinator set 0.5.0's default to [`Self::ReadsOnly`]: hosted
/// servers offer their read tools only — Folio can freeze only what it sends to such a server,
/// not what the server then does, and the hosted click-and-type road is gone in 0.5.0 — so no
/// hosted write or act is admitted, and an act is not even published
/// ([`super::ToolFace::publish_hosted`]). [`Self::AskedEveryTime`] is the packet's
/// recommendation, if the owner accepts the weaker promise: each such call on a card of its own,
/// every time, never always allowed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HostedWrites {
    #[default]
    ReadsOnly,
    AskedEveryTime,
}

/// **What stands now, as the application answers it** — each asked at the moment the door
/// decides, never kept.
pub trait DoorFacts {
    /// **The generation `resource` stands at now**, or `None` when it is gone (the profile, the
    /// account or the server deleted). Not asked for a tier ([`TIER_GENERATION`]).
    fn generation_now(&self, resource: &ResourceId) -> Option<Generation>;

    /// **The marks of named profile `profile`** (ticket 10's seam): both off for a profile that is
    /// not there.
    fn marks_of_profile(&self, profile: &ResourceId) -> ProfileMarks;

    /// **Whether a row of `grants.json` stands for `request`** — keyed as it would be recorded and
    /// of its resource's current generation, never while the file is refused (`bt-app`'s
    /// `GrantStore::grant_matches`).
    fn always_allowed(&self, request: &GrantRequest) -> bool;

    /// **The master switch** *Signed-in profiles are always allowed*: off by default.
    fn signed_in_profiles_always_allowed(&self) -> bool;
}

// ---------------------------------------------------------------------------
// What the door is asked, and what it answers
// ---------------------------------------------------------------------------

/// **One call at the door**: the grant request its class composed (the caller as the session
/// registry and the hook establish it, the resource at the generation the call was composed
/// under, the operation with a write's record), the named-profile pane it acts on, if any, and the
/// configuration root resolved again for this decision (`None`: it no longer resolves).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DoorAsk {
    pub request: GrantRequest,
    pub pane: Option<BrowserPaneId>,
    pub root_now: Option<ConfigRoot>,
}

/// **Why the door refused a call**, each one word in the call's reply and its log line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DoorRefusal {
    /// The resource is gone.
    ResourceGone,
    /// The resource stands at another generation than the call, the card or the grant.
    StaleGeneration,
    /// The configuration root no longer resolves to the folder the call came under.
    RootMoved,
    /// A hosted server's tool that is not a read — a write, or an act (*operate*: the hosted
    /// click-and-type road) — while hosted servers offer their reads only ([`HostedWrites`]).
    HostedReadsOnly,
    /// The person answered Deny.
    Denied,
    /// The card went unanswered: its asker withdrew or went.
    NoLongerAsked,
    /// The consent was given to another caller.
    OtherCaller,
    /// The call at its effect is not the one the card showed or the door admitted: another
    /// resource, another operation, another record.
    PayloadChanged,
    /// The grant the call was admitted under was revoked before its effect.
    Revoked,
    /// A call the door asks every time came to its effect without a card answered for it.
    AskedEveryTime,
    /// No call was admitted under that operation, or it ran already.
    NotAdmitted,
    /// The answer is to another card than the one this call asked: a consent is spent only on
    /// the call whose card it answers.
    OtherAsk,
}

impl DoorRefusal {
    /// The word a reply and a log line say.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::ResourceGone => "resource_gone",
            Self::StaleGeneration => "stale_generation",
            Self::RootMoved => "root_moved",
            Self::HostedReadsOnly => "hosted_reads_only",
            Self::Denied => "denied",
            Self::NoLongerAsked => "no_longer_asked",
            Self::OtherCaller => "other_caller",
            Self::PayloadChanged => "payload_changed",
            Self::Revoked => "revoked",
            Self::AskedEveryTime => "asked_every_time",
            Self::NotAdmitted => "not_admitted",
            Self::OtherAsk => "other_ask",
        }
    }
}

/// **What admitted a call** — each one word on its log line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmittedBy {
    /// A row of `grants.json`.
    AlwaysAllow,
    /// The master switch, for a named profile.
    MasterSwitch,
    /// An Allow that holds for the agent run.
    ForThisRun,
    /// An Allow that holds for a named profile's pane while it lives.
    ForThisPane,
    /// A card answered for this call.
    Card,
}

impl AdmittedBy {
    /// The word a log line says.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::AlwaysAllow => "always",
            Self::MasterSwitch => "switch",
            Self::ForThisRun => "run",
            Self::ForThisPane => "pane",
            Self::Card => "card",
        }
    }
}

/// **The door's decision on a call.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DoorDecision {
    /// Refused: nothing runs.
    Refused(DoorRefusal),
    /// Admitted, by what; its effect runs through [`GrantDoor::execute_admitted`].
    Admitted(AdmittedBy),
    /// **The card**: this request, as the door shaped it — its social mark and its every-time
    /// mark set, so it offers exactly the answers the rules allow.
    Ask(Box<GrantRequest>),
}

/// **The person's answer to a card, as the grant card's seam hands it back** (`bt-app`'s
/// `GrantDesk::ask_grant`): once per ask. Every answer names the card it answers, and is applied
/// only to the call that card was raised for ([`GrantDoor::answer_is_for`]): a Deny handed to
/// another call refuses nothing there, as an Allow admits nothing.
#[derive(Debug)]
pub enum GrantAnswer {
    /// Allow: this operation, and as long as the resource's Allow holds (Q9).
    Allowed(Consent),
    /// Deny, on card `AskId`.
    Denied(AskId),
    /// *Always allow*: this operation, and the row the press proposes — kept in `grants.json`
    /// only once the call stands again at the door (its caller, its root, its consent), never
    /// at the press ([`super::ToolHost::keep_always`]).
    AlwaysAllowed(Consent, AlwaysRecord),
    /// Card `AskId` went unanswered: its asker withdrew or went.
    NoLongerAsked(AskId),
}

impl GrantAnswer {
    /// The card this answer answers.
    #[must_use]
    pub const fn answers(&self) -> AskId {
        match self {
            Self::Allowed(consent) | Self::AlwaysAllowed(consent, _) => consent.ask(),
            Self::Denied(asked) | Self::NoLongerAsked(asked) => *asked,
        }
    }
}

/// **What a revoke ended**, for the face and its host to finish: the calls whose card under the
/// key was still asked (their asks void, an answer already on its way included — refused
/// `revoked`, never run), the calls admitted under the grant and not yet run (refused), the calls
/// running under it (`outcome_unknown:revoked`), the named-profile panes the grant opened for
/// that agent (closed wherever they moved), and the hosted servers it admitted, by the agent run
/// that called them (each such instance stopped; a shared instance keeps running for its other
/// callers).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DoorRevoked {
    pub asked: Vec<OperationId>,
    pub queued: Vec<OperationId>,
    pub running: Vec<OperationId>,
    pub panes: Vec<BrowserPaneId>,
    pub instances: Vec<(Requester, ResourceId)>,
}

// ---------------------------------------------------------------------------
// How long an Allow holds
// ---------------------------------------------------------------------------

/// What an Allow holds for, past its own call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HeldFor {
    /// The agent run that asked (its session, child and run).
    Run,
    /// A named profile's pane, while it lives.
    Pane(BrowserPaneId),
}

/// **How long an Allow on `request` holds, and for which classes** (the note's table, Q9
/// assumed); `None`: this call alone. `pane` is the named-profile pane the call acts on or
/// opened; `marks` the profile's.
fn allow_lifetime(
    request: &GrantRequest,
    pane: Option<BrowserPaneId>,
    marks: ProfileMarks,
) -> Option<(HeldFor, Vec<OperationClass>)> {
    let class = request.operation().class();
    if class == OperationClass::Write {
        return None;
    }
    if request.resource().id().kind() == ResourceKind::Profile {
        // The pane's reads, clicks and typing (Q9) — its acts only when the profile is marked
        // neither *Ask before acting* nor *Social sites*, whose acts are asked every time. An
        // open on a marked profile is asked every time itself, and its Allow still lets the pane
        // be read (BMI §6: such a profile "is read freely through `browser_read` and
        // `browser_screenshot`").
        let classes = if marks.ask_before_acting || marks.social || request.asks_every_time() {
            vec![OperationClass::Read]
        } else {
            vec![OperationClass::Read, OperationClass::Operate]
        };
        return pane.map(|pane| (HeldFor::Pane(pane), classes));
    }
    if request.asks_every_time() {
        return None;
    }
    match (request.resource().id().kind(), class) {
        (
            ResourceKind::Tier | ResourceKind::Mail | ResourceKind::Calendar | ResourceKind::Server,
            OperationClass::Read,
        ) => Some((HeldFor::Run, vec![OperationClass::Read])),
        _ => None,
    }
}

/// **An Allow that holds** past the call it answered: for whom, on what at which generation,
/// which classes, and for how long.
#[derive(Clone, Debug, Eq, PartialEq)]
struct HeldAllowance {
    requester: Requester,
    resource: ResourceId,
    generation: Generation,
    classes: Vec<OperationClass>,
    held_for: HeldFor,
}

impl HeldAllowance {
    /// Whether it stands for `request`, acting on `pane`: the same caller, resource, generation,
    /// one of its classes, and — for a pane's — that pane.
    fn stands_for(&self, request: &GrantRequest, pane: Option<BrowserPaneId>) -> bool {
        self.requester == *request.requester()
            && self.resource == *request.resource().id()
            && self.generation == request.resource().generation()
            && self.classes.contains(&request.operation().class())
            && match self.held_for {
                HeldFor::Run => true,
                HeldFor::Pane(held) => pane == Some(held),
            }
    }

    /// Whether it is held under `key` — the same program, root and resource, a class of the key's.
    fn held_under(&self, key: &GrantKey) -> bool {
        self.requester.program() == Some(&key.program)
            && self.requester.root() == Some(&key.root)
            && self.resource == key.resource
            && self.classes.contains(&key.class)
    }
}

/// **A call the door admitted**, from its admission to its effect's end.
#[derive(Clone, Debug)]
struct AdmittedCall {
    /// The request it was admitted under, as the door shaped it — a write's record frozen in it.
    request: GrantRequest,
    by: AdmittedBy,
    /// The profile's marks when it was admitted.
    marks: ProfileMarks,
    /// Its effect started ([`GrantDoor::execute_admitted`]).
    running: bool,
    /// Revoked before its effect: its execution is refused.
    revoked: bool,
    /// The browser pane it acts on, if any — a revoke that closes the pane ends it too.
    pane: Option<BrowserPaneId>,
}

/// **A call waiting on its card**: the request the card shows (as the door shaped it), and the
/// card's ask once the host raised it — the one ask whose consent this call may spend.
#[derive(Clone, Debug)]
struct PendingAsk {
    request: GrantRequest,
    asked: Option<AskId>,
    /// The browser pane the call acts on, if any.
    pane: Option<BrowserPaneId>,
}

/// **Whose grant admitted something** — the key a revoke reaches it by: the request's own key, as
/// an *Always allow* of it would be recorded; `None` for a request no row can stand for.
fn reach_key(request: &GrantRequest) -> Option<GrantKey> {
    Some(GrantKey {
        program: request.requester().program()?.clone(),
        root: request.requester().root()?.clone(),
        resource: request.resource().id().clone(),
        class: request.operation().class(),
    })
}

// ---------------------------------------------------------------------------
// The door
// ---------------------------------------------------------------------------

/// **The grant door**: the Allows that hold, the calls admitted and not finished, the panes and
/// hosted instances a grant admitted, and Q8's setting. One per tool face. Nothing here is
/// persisted: a grant keyed by a session or a run lives only as long as the process.
#[derive(Debug, Default)]
pub struct GrantDoor {
    hosted_writes: HostedWrites,
    held: Vec<HeldAllowance>,
    /// The calls waiting on their card, by operation.
    asking: BTreeMap<OperationId, PendingAsk>,
    admitted: BTreeMap<OperationId, AdmittedCall>,
    /// Named-profile panes opened under a grant: by whose key, for whom.
    opened_panes: Vec<(Option<GrantKey>, BrowserPaneId)>,
    /// Hosted servers a grant admitted a call to: by whose key, for which run.
    instances: Vec<(GrantKey, Requester, ResourceId)>,
}

impl GrantDoor {
    /// A door with Q8 set to `hosted_writes`.
    #[must_use]
    pub fn new(hosted_writes: HostedWrites) -> Self {
        Self {
            hosted_writes,
            ..Self::default()
        }
    }

    /// Q8 as this door is set.
    #[must_use]
    pub const fn hosted_writes(&self) -> HostedWrites {
        self.hosted_writes
    }

    /// **The request as the door asks it**: a profile the person marked social marks every request
    /// on it but a read social — its pages are read freely once it is open (BMI §6); an act on a
    /// profile marked *Ask before acting* (or social, which brings it) is asked every time; a
    /// hosted server's write, where the owner lets one through, is asked every time.
    #[must_use]
    pub fn door_shaped(&self, request: &GrantRequest, facts: &impl DoorFacts) -> GrantRequest {
        let mut shaped = request.clone();
        let id = request.resource().id();
        let class = request.operation().class();
        match id.kind() {
            ResourceKind::Profile => {
                let marks = facts.marks_of_profile(id);
                if marks.social && class != OperationClass::Read {
                    shaped = shaped.with_social_resource();
                }
                if (marks.ask_before_acting || marks.social) && class != OperationClass::Read {
                    shaped = shaped.asked_every_time();
                }
            }
            ResourceKind::Server
                if class != OperationClass::Read
                    && self.hosted_writes == HostedWrites::AskedEveryTime =>
            {
                shaped = shaped.asked_every_time();
            }
            _ => {}
        }
        shaped
    }

    /// **Step 1, deny**: the first refusal that stands for `request` (as shaped) now.
    fn denied(
        &self,
        request: &GrantRequest,
        root_now: Option<&ConfigRoot>,
        facts: &impl DoorFacts,
    ) -> Option<DoorRefusal> {
        let resource = request.resource();
        let now = match resource.id().kind() {
            ResourceKind::Tier => Some(TIER_GENERATION),
            _ => facts.generation_now(resource.id()),
        };
        match now {
            None => return Some(DoorRefusal::ResourceGone),
            Some(now) if now != resource.generation() => {
                return Some(DoorRefusal::StaleGeneration);
            }
            Some(_) => {}
        }
        if let Some(root) = request.requester().root()
            && root_now != Some(root)
        {
            return Some(DoorRefusal::RootMoved);
        }
        if resource.id().kind() == ResourceKind::Server
            && request.operation().class() != OperationClass::Read
            && self.hosted_writes == HostedWrites::ReadsOnly
        {
            return Some(DoorRefusal::HostedReadsOnly);
        }
        None
    }

    /// **Step 3, always-allow**: what stands for `request` without a card, if anything — a row,
    /// the master switch for a named profile, an Allow that still holds.
    fn standing(
        &self,
        request: &GrantRequest,
        pane: Option<BrowserPaneId>,
        facts: &impl DoorFacts,
    ) -> Option<AdmittedBy> {
        if request.grant_key_of().is_some() && facts.always_allowed(request) {
            return Some(AdmittedBy::AlwaysAllow);
        }
        if request.resource().id().kind() == ResourceKind::Profile
            && facts.signed_in_profiles_always_allowed()
        {
            return Some(AdmittedBy::MasterSwitch);
        }
        self.held
            .iter()
            .find(|held| held.stands_for(request, pane))
            .map(|held| match held.held_for {
                HeldFor::Run => AdmittedBy::ForThisRun,
                HeldFor::Pane(_) => AdmittedBy::ForThisPane,
            })
    }

    /// **The decision on `ask`**, the call `operation` (the module's note): deny, then
    /// never-always, then always-allow, then ask. A call admitted here is the door's until
    /// [`Self::execute_admitted`] and [`Self::finish_admitted`].
    pub fn door_decides(
        &mut self,
        operation: OperationId,
        ask: &DoorAsk,
        facts: &impl DoorFacts,
    ) -> DoorDecision {
        let request = self.door_shaped(&ask.request, facts);
        if let Some(refusal) = self.denied(&request, ask.root_now.as_ref(), facts) {
            return DoorDecision::Refused(refusal);
        }
        if !(request.resource().is_social() || request.asks_every_time())
            && let Some(by) = self.standing(&request, ask.pane, facts)
        {
            self.admit(operation, request, by, ask.pane, facts);
            return DoorDecision::Admitted(by);
        }
        self.asking.insert(
            operation,
            PendingAsk {
                request: request.clone(),
                asked: None,
                pane: ask.pane,
            },
        );
        DoorDecision::Ask(Box::new(request))
    }

    /// **The card for `operation` was raised as ask `asked`**: from here only that ask's consent
    /// is spent on this call ([`Self::answer_at_door`]).
    pub fn card_raised(&mut self, operation: OperationId, asked: AskId) {
        if let Some(pending) = self.asking.get_mut(&operation) {
            pending.asked = Some(asked);
        }
    }

    /// **Whether `answer` may be applied to `operation`**: the call still waits on its card, and
    /// the answer — an Allow, a Deny or *no longer asked* alike — answers that card and no other
    /// (a revoke voids the card, and with it an answer already on its way).
    #[must_use]
    pub fn answer_is_for(&self, operation: OperationId, answer: &GrantAnswer) -> bool {
        self.asking
            .get(&operation)
            .is_some_and(|pending| pending.asked == Some(answer.answers()))
    }

    /// **The card of `operation` is no longer asked** — withdrawn, its call cancelled.
    pub fn forget_ask(&mut self, operation: OperationId) {
        self.asking.remove(&operation);
    }

    /// **What stands for a call still waiting on its card, now** (the run's Allow another card
    /// just gave, a row just recorded): the request as shaped now and what would admit it — or
    /// `None`, and it keeps waiting. Deny and never-always are asked first, exactly as at
    /// [`Self::door_decides`]; nothing of another call's consent is spent. Nothing is admitted
    /// here: the call's own card is claimed first — an answer the person already gave on it is
    /// that call's, and stands ([`Self::admit_covered`]).
    #[must_use]
    pub fn covered_now(
        &self,
        operation: OperationId,
        ask: &DoorAsk,
        facts: &impl DoorFacts,
    ) -> Option<(GrantRequest, AdmittedBy)> {
        if !self.asking.contains_key(&operation) {
            return None;
        }
        let request = self.door_shaped(&ask.request, facts);
        if self
            .denied(&request, ask.root_now.as_ref(), facts)
            .is_some()
            || request.resource().is_social()
            || request.asks_every_time()
        {
            return None;
        }
        let by = self.standing(&request, ask.pane, facts)?;
        Some((request, by))
    }

    /// **A call [`Self::covered_now`] found covered, admitted** — once its card was taken away
    /// unanswered: its ask is no longer pending, and it is the door's until its effect.
    pub fn admit_covered(
        &mut self,
        operation: OperationId,
        request: GrantRequest,
        by: AdmittedBy,
        facts: &impl DoorFacts,
    ) {
        let pane = self
            .asking
            .remove(&operation)
            .and_then(|pending| pending.pane);
        self.admit(operation, request, by, pane, facts);
    }

    /// **The card's answer, applied once** to the call `operation` it was asked for. Deny and a
    /// card no longer asked refuse it; an Allow or an *Always allow* is spent on the call as it
    /// stands now — the deny step asked again first (the resource, its generation, the root), and
    /// then the consent compared with the request whole (the caller, the resource, the
    /// generation, the operation and a write's record). An Allow then holds as long as Q9 says;
    /// an *Always allow*'s row is kept by the face once this answers `Ok`, never before.
    ///
    /// # Errors
    ///
    /// [`DoorRefusal`]: the person's Deny, the card no longer asked, or why the consent could not
    /// be spent on this call.
    pub fn answer_at_door(
        &mut self,
        operation: OperationId,
        ask: &DoorAsk,
        answer: GrantAnswer,
        facts: &impl DoorFacts,
    ) -> Result<AdmittedBy, DoorRefusal> {
        if !self.answer_is_for(operation, &answer) {
            return Err(DoorRefusal::OtherAsk);
        }
        self.asking.remove(&operation);
        let consent = match answer {
            GrantAnswer::Denied(_) => return Err(DoorRefusal::Denied),
            GrantAnswer::NoLongerAsked(_) => return Err(DoorRefusal::NoLongerAsked),
            GrantAnswer::Allowed(consent) | GrantAnswer::AlwaysAllowed(consent, _) => consent,
        };
        let request = self.door_shaped(&ask.request, facts);
        if let Some(refusal) = self.denied(&request, ask.root_now.as_ref(), facts) {
            return Err(refusal);
        }
        consent
            .spend_consent(&request)
            .map_err(|refused| match refused {
                SpendRefusal::OtherCaller => DoorRefusal::OtherCaller,
                SpendRefusal::OtherGeneration => DoorRefusal::StaleGeneration,
                SpendRefusal::OtherResource
                | SpendRefusal::OtherOperation
                | SpendRefusal::PayloadChanged => DoorRefusal::PayloadChanged,
            })?;
        let marks = marks_of(&request, facts);
        if let Some((held_for, classes)) = allow_lifetime(&request, ask.pane, marks) {
            self.hold(&request, held_for, classes);
        }
        self.admit(operation, request, AdmittedBy::Card, ask.pane, facts);
        Ok(AdmittedBy::Card)
    }

    /// Keep an Allow, once: an equal one already held is not doubled.
    fn hold(&mut self, request: &GrantRequest, held_for: HeldFor, classes: Vec<OperationClass>) {
        let held = HeldAllowance {
            requester: request.requester().clone(),
            resource: request.resource().id().clone(),
            generation: request.resource().generation(),
            classes,
            held_for,
        };
        if !self.held.contains(&held) {
            self.held.push(held);
        }
    }

    fn admit(
        &mut self,
        operation: OperationId,
        request: GrantRequest,
        by: AdmittedBy,
        pane: Option<BrowserPaneId>,
        facts: &impl DoorFacts,
    ) {
        let marks = marks_of(&request, facts);
        self.admitted.insert(
            operation,
            AdmittedCall {
                request,
                by,
                marks,
                running: false,
                revoked: false,
                pane,
            },
        );
    }

    /// **The effect of `operation` starts**, the call as it stands at its effect `at` (rebuilt by
    /// the tool from the call itself, after whatever preparation ran): admitted only if it is the
    /// request the door admitted — the same caller, resource, generation and operation, and for a
    /// write the same record, so **the record shown is the record executed** (T3a). A call the
    /// door asks every time — as the request was admitted, or as the profile's marks make it now
    /// (`facts`) — runs only on a card answered for it. A call revoked before its effect is refused
    /// and forgotten.
    ///
    /// # Errors
    ///
    /// [`DoorRefusal`]: the call was not admitted or has run, was revoked, came without its card,
    /// or differs from what was admitted.
    pub fn execute_admitted(
        &mut self,
        operation: OperationId,
        at: &GrantRequest,
        facts: &impl DoorFacts,
    ) -> Result<(), DoorRefusal> {
        // The never-always policy as it stands now: a profile marked social or *Ask before
        // acting* since the call was admitted makes it a call that runs only on its card.
        let now = self.door_shaped(at, facts);
        let Some(call) = self.admitted.get(&operation) else {
            return Err(DoorRefusal::NotAdmitted);
        };
        let never_always = call.request.resource().is_social()
            || call.request.asks_every_time()
            || now.resource().is_social()
            || now.asks_every_time();
        let refused = if call.revoked {
            Some(DoorRefusal::Revoked)
        } else if call.running {
            Some(DoorRefusal::NotAdmitted)
        } else if never_always && call.by != AdmittedBy::Card {
            Some(DoorRefusal::AskedEveryTime)
        } else if call.request.requester() != at.requester() {
            Some(DoorRefusal::OtherCaller)
        } else if call.request.resource().id() != at.resource().id() {
            Some(DoorRefusal::PayloadChanged)
        } else if call.request.resource().generation() != at.resource().generation() {
            Some(DoorRefusal::StaleGeneration)
        } else if call.request.operation() != at.operation() {
            Some(DoorRefusal::PayloadChanged)
        } else {
            None
        };
        if let Some(refusal) = refused {
            if refusal != DoorRefusal::NotAdmitted {
                self.admitted.remove(&operation);
            }
            return Err(refusal);
        }
        let call = self
            .admitted
            .get_mut(&operation)
            .ok_or(DoorRefusal::NotAdmitted)?;
        call.running = true;
        if call.request.resource().id().kind() == ResourceKind::Server
            && let Some(key) = reach_key(&call.request)
        {
            let entry = (
                key,
                call.request.requester().clone(),
                call.request.resource().id().clone(),
            );
            if !self.instances.contains(&entry) {
                self.instances.push(entry);
            }
        }
        Ok(())
    }

    /// **`operation`'s effect ended** — answered, cancelled or disconnected: the door forgets it.
    pub fn finish_admitted(&mut self, operation: OperationId) {
        self.admitted.remove(&operation);
    }

    /// **A named-profile pane `operation` opened** (`browser_open` on a named profile): an Allow
    /// that admitted it holds for that pane while it lives (Q9), and a revoke of the grant that
    /// admitted it closes it.
    pub fn opened_pane(&mut self, operation: OperationId, pane: BrowserPaneId) {
        let Some(call) = self.admitted.get(&operation) else {
            return;
        };
        if call.request.resource().id().kind() != ResourceKind::Profile {
            return;
        }
        let request = call.request.clone();
        let (by, marks) = (call.by, call.marks);
        if by == AdmittedBy::Card
            && let Some((held_for, classes)) = allow_lifetime(&request, Some(pane), marks)
        {
            self.hold(&request, held_for, classes);
        }
        self.opened_panes.push((reach_key(&request), pane));
    }

    /// **A named-profile pane closed — or handed to the person, its agent's run over** (ruling 5 on
    /// ticket 25): the Allows that held for it go, and so does what opened it, so no revoke closes
    /// a pane that is the person's now.
    pub fn pane_closed(&mut self, pane: BrowserPaneId) {
        self.held
            .retain(|held| held.held_for != HeldFor::Pane(pane));
        self.opened_panes.retain(|(_, opened)| *opened != pane);
    }

    /// **The Allows of every requester `live` no longer answers for, forgotten** — a run that
    /// ended, a child replaced, a session gone: what held for it holds for nobody.
    pub fn forget_gone(&mut self, live: impl Fn(&Requester) -> bool) {
        self.held.retain(|held| live(&held.requester));
        self.instances.retain(|(_, requester, _)| live(requester));
    }

    /// **Revoke `key`** (T3b): every Allow held under it goes, so the next call is asked again;
    /// every card still asked under it is void, so its answer — given or on its way — admits
    /// nothing and its call is refused; every call admitted under it and not yet run is refused at
    /// its effect; every call running
    /// under it is handed back to be ended `outcome_unknown:revoked`; and the panes and hosted
    /// instances it admitted are named for the host to close and stop.
    pub fn revoke_access(&mut self, key: &GrantKey) -> DoorRevoked {
        let mut revoked = DoorRevoked::default();
        // The panes the grant opened close, so what runs on them — under this key or under the
        // pane's own Allow, a read or a proposal — ends with them.
        self.opened_panes.retain(|(by, pane)| {
            let reached = by.as_ref() == Some(key);
            if reached && !revoked.panes.contains(pane) {
                revoked.panes.push(*pane);
            }
            !reached
        });
        let panes = revoked.panes.clone();
        let closing = |pane: Option<BrowserPaneId>| pane.is_some_and(|pane| panes.contains(&pane));
        self.held.retain(|held| {
            !(held.held_under(key)
                || matches!(held.held_for, HeldFor::Pane(pane) if closing(Some(pane))))
        });
        // Every card still asked under the key or on a closing pane is void: its answer, given or
        // on its way, admits nothing, and the call's next try asks afresh.
        self.asking.retain(|operation, pending| {
            let reached =
                reach_key(&pending.request).as_ref() == Some(key) || closing(pending.pane);
            if reached {
                revoked.asked.push(*operation);
            }
            !reached
        });
        let mut gone = Vec::new();
        for (operation, call) in &mut self.admitted {
            if reach_key(&call.request).as_ref() != Some(key) && !closing(call.pane) {
                continue;
            }
            if call.running {
                revoked.running.push(*operation);
                gone.push(*operation);
            } else {
                call.revoked = true;
                revoked.queued.push(*operation);
            }
        }
        for operation in gone {
            self.admitted.remove(&operation);
        }
        self.instances.retain(|(by, requester, server)| {
            let reached = by == key;
            if reached {
                revoked.instances.push((requester.clone(), server.clone()));
            }
            !reached
        });
        revoked
    }

    /// How many Allows hold now.
    #[must_use]
    pub fn held_allowances(&self) -> usize {
        self.held.len()
    }
}

/// The profile's marks, for a request on a named profile; none for any other.
fn marks_of(request: &GrantRequest, facts: &impl DoorFacts) -> ProfileMarks {
    let id = request.resource().id();
    if id.kind() == ResourceKind::Profile {
        facts.marks_of_profile(id)
    } else {
        ProfileMarks::default()
    }
}

#[cfg(test)]
mod tests;
