//! The grant door's pure tests (0.5.0 T-05-GRANT-DOOR): the precedence over every class and every
//! state of the lists, how long an Allow holds (Q9), a generation's change, the record compared at
//! its effect, revoke reaching what is in flight, and ticket 10's two profile marks.

use super::*;
use crate::grant::{
    Answered, ExecutionRecord, GrantAsks, GrantChoice, Operation, ProgramName, Resource,
};
use crate::session::{AgentEpoch, Incarnation, SessionId};

fn session(n: u128) -> SessionId {
    SessionId::parse(&format!("{n:032x}")).expect("thirty-two hex digits")
}

/// Browser pane `n`, as a call spells it (0.5.0 T-05-BROWSER-TOOLS: the door's pane is a browser
/// pane's id).
fn browser_pane(n: u128) -> BrowserPaneId {
    BrowserPaneId::parse(&format!("{n:032x}")).expect("thirty-two hex digits")
}

/// Run `run` of the first child of session `n`, its program and root established.
fn caller_in(n: u128, run: u32, root: &str) -> Requester {
    Requester::new(
        session(n),
        Incarnation::from_number(1),
        AgentEpoch::from_number(run),
    )
    .with_program(ProgramName::recognised("codex").expect("a family"))
    .with_root(ConfigRoot::resolved(root).expect("a root"))
}

fn caller(run: u32) -> Requester {
    caller_in(1, run, "/home/someone/.codex")
}

fn root(spelled: &str) -> Option<ConfigRoot> {
    ConfigRoot::resolved(spelled)
}

fn id(kind: ResourceKind, name: &str) -> ResourceId {
    ResourceId::new(kind, name).expect("an id")
}

fn operation(n: u64) -> OperationId {
    OperationId(n)
}

/// A write's record, its body `body`.
fn record(body: &str) -> ExecutionRecord {
    ExecutionRecord::new("7", "mail_send", "a@example.com")
        .with_effect("subject", "Hi")
        .with_effect("body", body)
}

fn op_of(class: OperationClass) -> Operation {
    match class {
        OperationClass::Read => Operation::Read,
        OperationClass::Operate => Operation::Operate,
        OperationClass::Write => Operation::Write(record("hello")),
    }
}

/// **The application as the door sees it**: the generations, the profiles' marks, the rows of
/// `grants.json` and the master switch.
#[derive(Default)]
struct Facts {
    generations: Vec<(ResourceId, Generation)>,
    marks: Vec<(ResourceId, ProfileMarks)>,
    rows: Vec<(GrantKey, Generation)>,
    switch: bool,
}

impl DoorFacts for Facts {
    fn generation_now(&self, resource: &ResourceId) -> Option<Generation> {
        self.generations
            .iter()
            .find(|(held, _)| held == resource)
            .map(|(_, generation)| *generation)
    }

    fn marks_of_profile(&self, profile: &ResourceId) -> ProfileMarks {
        self.marks
            .iter()
            .find(|(held, _)| held == profile)
            .map(|(_, marks)| *marks)
            .unwrap_or_default()
    }

    fn always_allowed(&self, request: &GrantRequest) -> bool {
        self.rows
            .iter()
            .any(|(key, generation)| request.may_use_a_grant(key, *generation))
    }

    fn signed_in_profiles_always_allowed(&self) -> bool {
        self.switch
    }
}

impl Facts {
    /// Every resource of `ids` at generation 1.
    fn at_one(ids: &[&ResourceId]) -> Self {
        Self {
            generations: ids
                .iter()
                .map(|id| ((*id).clone(), Generation::new(1)))
                .collect(),
            ..Self::default()
        }
    }

    fn set_generation(&mut self, resource: &ResourceId, generation: u64) {
        self.generations.retain(|(held, _)| held != resource);
        self.generations
            .push((resource.clone(), Generation::new(generation)));
    }
}

fn resource(id: &ResourceId, generation: u64) -> Resource {
    Resource::new(id.clone(), Generation::new(generation), "a resource")
}

fn ask(request: GrantRequest, pane: Option<BrowserPaneId>) -> DoorAsk {
    let root_now = request.requester().root().cloned();
    DoorAsk {
        request,
        pane,
        root_now,
    }
}

/// **The person's answer to `request`'s card, raised for call `at`**: asked in the card's own
/// queue, its ask recorded at the door as that call's card (what the face does when the host
/// raises it), and answered `choice`.
fn answer(
    door: &mut GrantDoor,
    at: OperationId,
    request: &GrantRequest,
    choice: GrantChoice,
) -> GrantAnswer {
    let mut asks = GrantAsks::new();
    answer_in(&mut asks, door, at, request, choice)
}

/// [`answer`] through a queue the test holds, so two cards have two asks.
fn answer_in(
    asks: &mut GrantAsks,
    door: &mut GrantDoor,
    at: OperationId,
    request: &GrantRequest,
    choice: GrantChoice,
) -> GrantAnswer {
    let asked = asks.ask_grant(request.clone());
    door.card_raised(at, asked);
    match asks.answer_grant(asked, choice).expect("answered") {
        Answered::Allowed(consent) => GrantAnswer::Allowed(consent),
        Answered::AlwaysAllowed(consent, record) => GrantAnswer::AlwaysAllowed(consent, record),
        Answered::Denied => GrantAnswer::Denied(asked),
    }
}

/// The card of call `at` answered `choice` and applied at the door.
fn answered_at(
    door: &mut GrantDoor,
    at: OperationId,
    call: &DoorAsk,
    request: &GrantRequest,
    choice: GrantChoice,
    facts: &Facts,
) -> Result<AdmittedBy, DoorRefusal> {
    let given = answer(door, at, request, choice);
    door.answer_at_door(at, call, given, facts)
}

/// The card the door asked, or a panic naming what it decided instead.
fn asked(decision: DoorDecision) -> GrantRequest {
    match decision {
        DoorDecision::Ask(request) => *request,
        other => panic!("not asked: {other:?}"),
    }
}

/// Ask, then answer the card Allow and apply it: the call admitted by its card.
fn allow_through_card(
    door: &mut GrantDoor,
    at: OperationId,
    call: &DoorAsk,
    facts: &Facts,
) -> AdmittedBy {
    let card = asked(door.door_decides(at, call, facts));
    answered_at(door, at, call, &card, GrantChoice::Allow, facts).expect("allowed")
}

// ---------------------------------------------------------------------------
// The precedence, exhaustively
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DenyState {
    Clear,
    Gone,
    Stale,
    RootMoved,
}

/// The never-always marks, each on or off, together too.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Never {
    social: bool,
    every_time: bool,
}

/// What may stand without a card, each on or off, together too.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Standing {
    row: bool,
    switch: bool,
    held: bool,
}

#[derive(Debug, Eq, PartialEq)]
enum Expect {
    Refused(DoorRefusal),
    Admitted(AdmittedBy),
    Ask { always_offered: bool },
}

/// **What the precedence says**, written out from the note's four steps rather than from the
/// door's code: the first refusal (a hosted act or write under reads only among them); then
/// never-always (a hosted act or write is asked every time under the other Q8 setting); then what
/// stands — a row, then the master switch (a named profile's), then a held Allow; then the card.
fn expected(
    kind: ResourceKind,
    class: OperationClass,
    hosted: HostedWrites,
    deny: DenyState,
    never: Never,
    standing: Standing,
) -> Expect {
    match deny {
        DenyState::Gone => return Expect::Refused(DoorRefusal::ResourceGone),
        DenyState::Stale => return Expect::Refused(DoorRefusal::StaleGeneration),
        DenyState::RootMoved => return Expect::Refused(DoorRefusal::RootMoved),
        DenyState::Clear => {}
    }
    let hosted_act = kind == ResourceKind::Server && class != OperationClass::Read;
    if hosted_act && hosted == HostedWrites::ReadsOnly {
        return Expect::Refused(DoorRefusal::HostedReadsOnly);
    }
    // A named profile's social mark is never-always for all but its reads: its pages are read
    // freely (BMI §6; the rework of ticket 25, P2-a).
    let social = never.social && !(kind == ResourceKind::Profile && class == OperationClass::Read);
    if social || never.every_time || hosted_act {
        return Expect::Ask {
            always_offered: false,
        };
    }
    let stands = if standing.row {
        Some(AdmittedBy::AlwaysAllow)
    } else if standing.switch && kind == ResourceKind::Profile {
        Some(AdmittedBy::MasterSwitch)
    } else if standing.held {
        allow_holds_for(kind, class)
    } else {
        None
    };
    stands.map_or(
        Expect::Ask {
            always_offered: true,
        },
        Expect::Admitted,
    )
}

/// How long an Allow on a card holds for `kind`'s `class` under ordinary policy (Q9): a named
/// profile's for its pane, a read's for the run, nothing for a write or another act.
fn allow_holds_for(kind: ResourceKind, class: OperationClass) -> Option<AdmittedBy> {
    match (kind, class) {
        (_, OperationClass::Write) => None,
        (ResourceKind::Profile, _) => Some(AdmittedBy::ForThisPane),
        (_, OperationClass::Read) => Some(AdmittedBy::ForThisRun),
        _ => None,
    }
}

/// **The precedence over every resource kind, every class and every state of the lists,
/// overlaps included** (C5 finding 4; the note's deny > never-always > always-allow > ask).
///
/// Its scope: the five resource kinds (a tier, a named profile, a mail account, a calendar, a
/// hosted server) × read, operate, write × both Q8 settings for hosted acts (reads only, asked
/// every time) × the deny step's four states — clear, the resource gone, its generation stale,
/// the root moved, **one cause at a time** (the door asks them in that fixed order, and each is
/// a refusal on its own) × the social mark and the every-time mark, each on or off (both at once
/// included) × a row, the master switch and a held Allow, each there or not (all three at once
/// included). A held Allow is obtained first, on a card, under ordinary policy — asserted to
/// hold wherever Q9 lets an Allow hold — and only then are the marks, the flags and the deny
/// state applied, so a hold met by a newly applicable never-always rule is decided too.
/// 5 × 3 × 2 × 4 × 4 × 8 = 3840 states less the 192 of a gone tier (nothing stands behind a
/// tier that could go): 3648 cases, each decided by the door and compared with the four steps
/// written out. Plant 5's witness (the deny list consulted after the grant), plant 1's (a social
/// write offered *Always allow*) and plant 8's (a hosted act under reads only).
#[test]
fn the_precedence_holds_for_every_class_and_every_state_of_the_lists() {
    let kinds = [
        ResourceKind::Tier,
        ResourceKind::Profile,
        ResourceKind::Mail,
        ResourceKind::Calendar,
        ResourceKind::Server,
    ];
    let classes = [
        OperationClass::Read,
        OperationClass::Operate,
        OperationClass::Write,
    ];
    let settings = [HostedWrites::ReadsOnly, HostedWrites::AskedEveryTime];
    let denies = [
        DenyState::Clear,
        DenyState::Gone,
        DenyState::Stale,
        DenyState::RootMoved,
    ];
    let flags = [false, true];
    let pane = browser_pane(0x9a);
    let mut cases = 0;
    for kind in kinds {
        for class in classes {
            for hosted in settings {
                for deny in denies {
                    for social in flags {
                        for every_time in flags {
                            for row in flags {
                                for switch in flags {
                                    for held in flags {
                                        if kind == ResourceKind::Tier && deny == DenyState::Gone {
                                            // Nothing stands behind a tier that could go.
                                            continue;
                                        }
                                        cases += 1;
                                        precedence_case(
                                            PrecedenceCase {
                                                kind,
                                                class,
                                                hosted,
                                                deny,
                                            },
                                            Never { social, every_time },
                                            Standing { row, switch, held },
                                            pane,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 5 * 3 * 2 * 4 * 4 * 8 - 3 * 2 * 4 * 8);
    assert_eq!(cases, 3648);
}

/// What one case of the matrix asks about.
#[derive(Clone, Copy, Debug)]
struct PrecedenceCase {
    kind: ResourceKind,
    class: OperationClass,
    hosted: HostedWrites,
    deny: DenyState,
}

/// One case of [`the_precedence_holds_for_every_class_and_every_state_of_the_lists`].
fn precedence_case(at: PrecedenceCase, never: Never, standing: Standing, pane: BrowserPaneId) {
    let PrecedenceCase {
        kind,
        class,
        hosted,
        deny,
    } = at;
    let case = format!("{at:?} {never:?} {standing:?}");
    let name = match kind {
        ResourceKind::Tier => READ_OTHER_TIER,
        _ => "r1",
    };
    let resource_id = id(kind, name);
    let mut facts = Facts::at_one(&[&resource_id]);
    if kind == ResourceKind::Tier {
        facts.generations.clear();
    }
    let generation = if kind == ResourceKind::Tier { 0 } else { 1 };
    let plain = GrantRequest::new(caller(1), resource(&resource_id, generation), op_of(class));
    let mut door = GrantDoor::new(hosted);
    if standing.held {
        // An earlier call of the same run, answered Allow on its card under ordinary policy —
        // no mark, no flag, no row or switch yet — so the card is asked and the Allow holds
        // wherever Q9 lets it.
        let earlier = ask(plain.clone(), Some(pane));
        if let DoorDecision::Ask(card) = door.door_decides(operation(1), &earlier, &facts) {
            let _ = answered_at(
                &mut door,
                operation(1),
                &earlier,
                &card,
                GrantChoice::Allow,
                &facts,
            );
        }
        door.finish_admitted(operation(1));
        let holds = allow_holds_for(kind, class).is_some()
            && !(kind == ResourceKind::Server && class != OperationClass::Read);
        assert_eq!(
            door.held_allowances(),
            usize::from(holds),
            "the hold is there before the flags: {case}"
        );
    }
    // Now the marks and the flags, the row and the switch, and the deny state.
    let mut shown = resource(&resource_id, generation);
    if never.social {
        if kind == ResourceKind::Profile {
            facts.marks.push((
                resource_id.clone(),
                ProfileMarks {
                    ask_before_acting: false,
                    social: true,
                },
            ));
        } else {
            shown = shown.marked_social();
        }
    }
    let mut request = GrantRequest::new(caller(1), shown, op_of(class));
    if never.every_time {
        request = request.asked_every_time();
    }
    if standing.row {
        facts.rows.push((
            plain.grant_key_of().unwrap_or(GrantKey {
                program: ProgramName::recognised("codex").expect("a name"),
                root: ConfigRoot::resolved("/home/someone/.codex").expect("a root"),
                resource: resource_id.clone(),
                class,
            }),
            Generation::new(generation),
        ));
    }
    facts.switch = standing.switch;
    let mut call = ask(request, Some(pane));
    match deny {
        DenyState::Clear => {}
        DenyState::Gone => facts.generations.clear(),
        DenyState::Stale => {
            if kind == ResourceKind::Tier {
                call.request =
                    GrantRequest::new(caller(1), resource(&resource_id, 1), op_of(class));
                if never.every_time {
                    call.request = call.request.asked_every_time();
                }
                if never.social {
                    call.request = call.request.with_social_resource();
                }
            } else {
                facts.set_generation(&resource_id, 2);
            }
        }
        DenyState::RootMoved => call.root_now = root("/home/someone/.other"),
    }
    let got = match door.door_decides(operation(2), &call, &facts) {
        DoorDecision::Refused(refusal) => Expect::Refused(refusal),
        DoorDecision::Admitted(by) => {
            assert_eq!(
                door.execute_admitted(operation(2), &call.request, &facts),
                Ok(()),
                "an admitted call runs: {case}"
            );
            Expect::Admitted(by)
        }
        DoorDecision::Ask(card) => {
            let offered = card.grant_choices().contains(&GrantChoice::AlwaysAllow);
            if card.resource().is_social() {
                assert!(!offered, "a social card offers no Always allow: {case}");
            }
            Expect::Ask {
                always_offered: offered,
            }
        }
    };
    assert_eq!(
        got,
        expected(kind, class, hosted, deny, never, standing),
        "{case}"
    );
}

/// **Q8 as 0.5.0 sets it**: a hosted server's write is refused before anything; with the owner's
/// other answer it is asked every time, never always allowed, whatever a row says.
#[test]
fn a_hosted_write_is_refused_in_050_and_otherwise_asked_every_time() {
    let server = id(ResourceKind::Server, "files");
    let mut facts = Facts::at_one(&[&server]);
    let request = GrantRequest::new(
        caller(1),
        resource(&server, 1),
        op_of(OperationClass::Write),
    );
    facts
        .rows
        .push((request.grant_key_of().expect("a key"), Generation::new(1)));
    let call = ask(request, None);
    assert_eq!(
        GrantDoor::default().door_decides(operation(1), &call, &facts),
        DoorDecision::Refused(DoorRefusal::HostedReadsOnly)
    );
    let mut door = GrantDoor::new(HostedWrites::AskedEveryTime);
    let card = asked(door.door_decides(operation(1), &call, &facts));
    assert_eq!(
        card.grant_choices(),
        [GrantChoice::Allow, GrantChoice::Deny]
    );
    assert_eq!(
        answered_at(
            &mut door,
            operation(1),
            &call,
            &card,
            GrantChoice::Allow,
            &facts
        ),
        Ok(AdmittedBy::Card)
    );
    let again = asked(door.door_decides(operation(2), &call, &facts));
    assert!(again.asks_every_time(), "each write its own card");
}

// ---------------------------------------------------------------------------
// How long an Allow holds (Q9)
// ---------------------------------------------------------------------------

/// **T3a's *read other* is asked once per agent run in its session**: Allowed, the run's next
/// reads stand on it; another run of the same pane is asked again; a run that ended holds nothing.
#[test]
fn read_other_is_asked_once_per_run() {
    let tier = id(ResourceKind::Tier, READ_OTHER_TIER);
    let facts = Facts::default();
    let mut door = GrantDoor::default();
    let read = |run| {
        ask(
            GrantRequest::new(caller(run), resource(&tier, 0), Operation::Read),
            None,
        )
    };
    assert_eq!(
        allow_through_card(&mut door, operation(1), &read(1), &facts),
        AdmittedBy::Card
    );
    assert_eq!(
        door.door_decides(operation(2), &read(1), &facts),
        DoorDecision::Admitted(AdmittedBy::ForThisRun)
    );
    assert!(matches!(
        door.door_decides(operation(3), &read(2), &facts),
        DoorDecision::Ask(_)
    ));
    door.forget_gone(|requester| requester.run() != AgentEpoch::from_number(1));
    assert!(matches!(
        door.door_decides(operation(4), &read(1), &facts),
        DoorDecision::Ask(_)
    ));
    assert_eq!(door.held_allowances(), 0);
}

/// **T3b's *operate* and every write hold for their call alone**: answered Allow, the next same
/// call is asked again.
#[test]
fn operate_and_every_write_are_allowed_for_their_call_alone() {
    let tier = id(ResourceKind::Tier, "operate");
    let mail = id(ResourceKind::Mail, "m1");
    let facts = Facts::at_one(&[&mail]);
    let mut door = GrantDoor::default();
    for (resource, class) in [
        (resource(&tier, 0), OperationClass::Operate),
        (resource(&mail, 1), OperationClass::Write),
    ] {
        let call = ask(GrantRequest::new(caller(1), resource, op_of(class)), None);
        assert_eq!(
            allow_through_card(&mut door, operation(1), &call, &facts),
            AdmittedBy::Card
        );
        assert!(
            matches!(
                door.door_decides(operation(2), &call, &facts),
                DoorDecision::Ask(_)
            ),
            "{class:?} asked again"
        );
    }
    assert_eq!(door.held_allowances(), 0);
}

/// **A connector account's reads and a hosted server's reads hold for the run, on that account
/// or server only** (Q9 assumed).
#[test]
fn a_connectors_or_a_servers_reads_hold_for_the_run_on_that_resource() {
    for kind in [
        ResourceKind::Mail,
        ResourceKind::Calendar,
        ResourceKind::Server,
    ] {
        let first = id(kind, "first");
        let second = id(kind, "second");
        let facts = Facts::at_one(&[&first, &second]);
        let mut door = GrantDoor::default();
        let read = |on: &ResourceId| {
            ask(
                GrantRequest::new(caller(1), resource(on, 1), Operation::Read),
                None,
            )
        };
        let _ = allow_through_card(&mut door, operation(1), &read(&first), &facts);
        assert_eq!(
            door.door_decides(operation(2), &read(&first), &facts),
            DoorDecision::Admitted(AdmittedBy::ForThisRun),
            "{kind:?}"
        );
        assert!(
            matches!(
                door.door_decides(operation(3), &read(&second), &facts),
                DoorDecision::Ask(_)
            ),
            "{kind:?}: another account or server is asked"
        );
    }
}

/// **A named profile's Allow holds for the pane it acts on or opened, while it lives** (Q9
/// assumed): reads and acts on that pane stand on it, another pane is asked, and a pane closed
/// takes its Allow with it. An Allow that opened a pane (`browser_open`) binds to that pane.
#[test]
fn a_profiles_allow_holds_for_its_pane_while_it_lives() {
    let profile = id(ResourceKind::Profile, "p1");
    let facts = Facts::at_one(&[&profile]);
    let mut door = GrantDoor::default();
    let (first, second) = (browser_pane(0x51), browser_pane(0x52));
    let on = |pane, class| {
        ask(
            GrantRequest::new(caller(1), resource(&profile, 1), op_of(class)),
            pane,
        )
    };
    let _ = allow_through_card(
        &mut door,
        operation(1),
        &on(Some(first), OperationClass::Operate),
        &facts,
    );
    for class in [OperationClass::Read, OperationClass::Operate] {
        assert_eq!(
            door.door_decides(operation(2), &on(Some(first), class), &facts),
            DoorDecision::Admitted(AdmittedBy::ForThisPane),
            "{class:?}"
        );
    }
    assert!(matches!(
        door.door_decides(
            operation(3),
            &on(Some(second), OperationClass::Read),
            &facts
        ),
        DoorDecision::Ask(_)
    ));
    assert!(
        matches!(
            door.door_decides(
                operation(4),
                &on(Some(first), OperationClass::Write),
                &facts
            ),
            DoorDecision::Ask(_)
        ),
        "a write on the pane is its own call"
    );
    door.pane_closed(first);
    assert!(matches!(
        door.door_decides(operation(5), &on(Some(first), OperationClass::Read), &facts),
        DoorDecision::Ask(_)
    ));

    // `browser_open`: no pane until the effect opened one.
    let _ = allow_through_card(
        &mut door,
        operation(6),
        &on(None, OperationClass::Operate),
        &facts,
    );
    assert_eq!(door.held_allowances(), 0, "nothing to hold for yet");
    let opened = browser_pane(0x53);
    door.opened_pane(operation(6), opened);
    assert_eq!(
        door.door_decides(
            operation(7),
            &on(Some(opened), OperationClass::Read),
            &facts
        ),
        DoorDecision::Admitted(AdmittedBy::ForThisPane)
    );
}

/// RED (plant 2) — **a new generation holds nothing given under the old** (C5 finding 9): an
/// Allow, a row and a card answered under generation 1 stand for nothing once the account stands
/// at generation 2, and a call composed under 1 is refused.
#[test]
fn a_new_generation_holds_nothing_given_under_the_old() {
    let mail = id(ResourceKind::Mail, "m1");
    let mut facts = Facts::at_one(&[&mail]);
    let mut door = GrantDoor::default();
    let read_at = |generation| {
        ask(
            GrantRequest::new(caller(1), resource(&mail, generation), Operation::Read),
            None,
        )
    };
    // A card asked under 1, answered after the account moved to 2.
    let card = asked(door.door_decides(operation(5), &read_at(1), &facts));
    let _ = allow_through_card(&mut door, operation(1), &read_at(1), &facts);
    facts.rows.push((
        read_at(1).request.grant_key_of().expect("a key"),
        Generation::new(1),
    ));
    facts.set_generation(&mail, 2);
    assert_eq!(
        door.door_decides(operation(3), &read_at(1), &facts),
        DoorDecision::Refused(DoorRefusal::StaleGeneration)
    );
    let fresh = door.door_decides(operation(4), &read_at(2), &facts);
    let fresh = asked(fresh);
    assert!(
        fresh.grant_choices().contains(&GrantChoice::AlwaysAllow),
        "generation 2 is asked afresh"
    );
    assert_eq!(
        answered_at(
            &mut door,
            operation(5),
            &read_at(1),
            &card,
            GrantChoice::Allow,
            &facts
        ),
        Err(DoorRefusal::StaleGeneration)
    );
    // A card asked under 1 is not spent on a call composed under 2.
    let _ = asked(door.door_decides(operation(6), &read_at(2), &facts));
    assert_eq!(
        answered_at(
            &mut door,
            operation(6),
            &read_at(2),
            &read_at(1).request,
            GrantChoice::Allow,
            &facts
        ),
        Err(DoorRefusal::StaleGeneration)
    );
}

// ---------------------------------------------------------------------------
// Roots, answers, records
// ---------------------------------------------------------------------------

/// **A grant under one root is not honoured under another, and a root that moved refuses the
/// call** (C5 finding 7): a row recorded under one configuration folder stands for nothing asked
/// under another; a call whose folder resolves elsewhere — or no longer resolves — by the time it
/// is decided, or by the time its card is answered, is refused.
#[test]
fn a_grant_under_one_root_is_not_honoured_under_another() {
    let mail = id(ResourceKind::Mail, "m1");
    let mut facts = Facts::at_one(&[&mail]);
    let under = |root| {
        ask(
            GrantRequest::new(caller_in(1, 1, root), resource(&mail, 1), Operation::Read),
            None,
        )
    };
    facts.rows.push((
        under("/a/.codex").request.grant_key_of().expect("a key"),
        Generation::new(1),
    ));
    let mut door = GrantDoor::default();
    assert_eq!(
        door.door_decides(operation(1), &under("/a/.codex"), &facts),
        DoorDecision::Admitted(AdmittedBy::AlwaysAllow)
    );
    assert!(matches!(
        door.door_decides(operation(2), &under("/b/.codex"), &facts),
        DoorDecision::Ask(_)
    ));
    let mut moved = under("/a/.codex");
    moved.root_now = root("/b/.codex");
    assert_eq!(
        door.door_decides(operation(3), &moved, &facts),
        DoorDecision::Refused(DoorRefusal::RootMoved)
    );
    moved.root_now = None;
    assert_eq!(
        door.door_decides(operation(4), &moved, &facts),
        DoorDecision::Refused(DoorRefusal::RootMoved)
    );
    let waiting = under("/c/.codex");
    let card = asked(door.door_decides(operation(5), &waiting, &facts));
    let mut retargeted = waiting;
    retargeted.root_now = root("/d/.codex");
    assert_eq!(
        answered_at(
            &mut door,
            operation(5),
            &retargeted,
            &card,
            GrantChoice::Allow,
            &facts
        ),
        Err(DoorRefusal::RootMoved)
    );
}

/// **Deny refuses, a card no longer asked refuses, and one answer is spent on its
/// own call, once** (C5 finding 8; the review's item 4): an answer applied is gone; a consent
/// given to one caller, resource or operation is refused on another; and of two calls waiting on
/// cards for the very same request, one's consent is refused on the other (`other_ask`) before
/// anything is spent or held — the other keeps waiting, and its own card's answer admits it.
#[test]
fn an_answer_is_applied_once_to_its_own_call_and_its_own_card() {
    let mail = id(ResourceKind::Mail, "m1");
    let other = id(ResourceKind::Mail, "m2");
    let facts = Facts::at_one(&[&mail, &other]);
    let mut door = GrantDoor::default();
    let read = ask(
        GrantRequest::new(caller(1), resource(&mail, 1), Operation::Read),
        None,
    );
    let card = asked(door.door_decides(operation(1), &read, &facts));
    assert_eq!(
        answered_at(
            &mut door,
            operation(1),
            &read,
            &card,
            GrantChoice::Deny,
            &facts
        ),
        Err(DoorRefusal::Denied)
    );
    assert_eq!(
        door.answer_at_door(
            operation(1),
            &read,
            GrantAnswer::NoLongerAsked(GrantAsks::new().ask_grant(card.clone())),
            &facts
        ),
        Err(DoorRefusal::OtherAsk),
        "answered once: its card is gone"
    );
    let _ = asked(door.door_decides(operation(6), &read, &facts));
    let gone = GrantAsks::new().ask_grant(read.request.clone());
    door.card_raised(operation(6), gone);
    assert_eq!(
        door.answer_at_door(
            operation(6),
            &read,
            GrantAnswer::NoLongerAsked(gone),
            &facts
        ),
        Err(DoorRefusal::NoLongerAsked)
    );
    let elsewhere = ask(
        GrantRequest::new(caller(1), resource(&other, 1), Operation::Read),
        None,
    );
    let _ = asked(door.door_decides(operation(2), &elsewhere, &facts));
    assert_eq!(
        answered_at(
            &mut door,
            operation(2),
            &elsewhere,
            &card,
            GrantChoice::Allow,
            &facts
        ),
        Err(DoorRefusal::PayloadChanged)
    );
    let another_run = ask(
        GrantRequest::new(caller(2), resource(&mail, 1), Operation::Read),
        None,
    );
    let _ = asked(door.door_decides(operation(3), &another_run, &facts));
    assert_eq!(
        answered_at(
            &mut door,
            operation(3),
            &another_run,
            &card,
            GrantChoice::Allow,
            &facts
        ),
        Err(DoorRefusal::OtherCaller)
    );
    assert_eq!(
        door.held_allowances(),
        0,
        "no refused answer holds anything"
    );

    // Two calls, two cards, one request: A's Deny is not B's — B keeps waiting, and A's Deny
    // refuses A.
    let mut asks = GrantAsks::new();
    let card_a = asked(door.door_decides(operation(7), &read, &facts));
    let card_b = asked(door.door_decides(operation(8), &read, &facts));
    let deny_a = answer_in(
        &mut asks,
        &mut door,
        operation(7),
        &card_a,
        GrantChoice::Deny,
    );
    let a_asked = deny_a.answers();
    let b_asked = asks.ask_grant(card_b);
    door.card_raised(operation(8), b_asked);
    assert!(!door.answer_is_for(operation(8), &deny_a));
    assert_eq!(
        door.answer_at_door(operation(8), &read, deny_a, &facts),
        Err(DoorRefusal::OtherAsk)
    );
    assert!(
        door.answer_is_for(operation(8), &GrantAnswer::NoLongerAsked(b_asked)),
        "B keeps waiting on its own card"
    );
    assert_eq!(
        door.answer_at_door(operation(7), &read, GrantAnswer::Denied(a_asked), &facts),
        Err(DoorRefusal::Denied)
    );
    door.forget_ask(operation(8));

    // A's consent is not B's either.
    let card_a = asked(door.door_decides(operation(4), &read, &facts));
    let card_b = asked(door.door_decides(operation(5), &read, &facts));
    let for_a = answer_in(
        &mut asks,
        &mut door,
        operation(4),
        &card_a,
        GrantChoice::Allow,
    );
    let for_b = answer_in(
        &mut asks,
        &mut door,
        operation(5),
        &card_b,
        GrantChoice::Allow,
    );
    assert!(!door.answer_is_for(operation(5), &for_a));
    assert_eq!(
        door.answer_at_door(operation(5), &read, for_a, &facts),
        Err(DoorRefusal::OtherAsk)
    );
    assert_eq!(door.held_allowances(), 0, "nothing spent, nothing held");
    assert_eq!(
        door.answer_at_door(operation(5), &read, for_b, &facts),
        Ok(AdmittedBy::Card),
        "B's own card's answer admits B"
    );
}

/// **The never-always policy is the one that stands at the effect** (the review's item 6): a
/// profile act admitted by a row whose profile is marked *Ask before acting* or social between its
/// admission and its effect does not run — it is a call that runs only on its card now. A read
/// admitted by the master switch still runs once its profile is marked social: a marked profile's
/// pages are read freely (BMI §6; the rework of ticket 25, P2-a).
#[test]
fn a_mark_set_between_admission_and_effect_refuses_the_call() {
    let profile = id(ResourceKind::Profile, "p1");
    let pane = Some(browser_pane(0x9b));
    for (class, marks) in [
        (
            OperationClass::Operate,
            ProfileMarks {
                ask_before_acting: true,
                social: false,
            },
        ),
        (
            OperationClass::Operate,
            ProfileMarks {
                ask_before_acting: false,
                social: true,
            },
        ),
        (
            OperationClass::Write,
            ProfileMarks {
                ask_before_acting: false,
                social: true,
            },
        ),
    ] {
        let mut facts = Facts::at_one(&[&profile]);
        let request = GrantRequest::new(caller(1), resource(&profile, 1), op_of(class));
        facts
            .rows
            .push((request.grant_key_of().expect("a key"), Generation::new(1)));
        let call = ask(request.clone(), pane);
        let mut door = GrantDoor::default();
        assert_eq!(
            door.door_decides(operation(1), &call, &facts),
            DoorDecision::Admitted(AdmittedBy::AlwaysAllow),
            "{class:?} {marks:?}"
        );
        facts.marks.push((profile.clone(), marks));
        assert_eq!(
            door.execute_admitted(operation(1), &request, &facts),
            Err(DoorRefusal::AskedEveryTime),
            "{class:?} {marks:?}"
        );
    }
    // The master switch, then the social mark.
    let mut facts = Facts::at_one(&[&profile]);
    facts.switch = true;
    let request = GrantRequest::new(caller(1), resource(&profile, 1), Operation::Read);
    let call = ask(request.clone(), pane);
    let mut door = GrantDoor::default();
    assert_eq!(
        door.door_decides(operation(2), &call, &facts),
        DoorDecision::Admitted(AdmittedBy::MasterSwitch)
    );
    facts.marks.push((
        profile.clone(),
        ProfileMarks {
            ask_before_acting: false,
            social: true,
        },
    ));
    assert_eq!(
        door.execute_admitted(operation(2), &request, &facts),
        Ok(())
    );
}

/// RED (plant 8) — **Q8: a hosted server's act is no read** (the review's item 3): under 0.5.0's reads-only
/// setting a hosted *operate* is refused whatever a row says, and no card is ever raised for it,
/// so no answer can admit it; with the owner's other answer it is asked every time.
#[test]
fn a_hosted_act_is_refused_in_050_and_otherwise_asked_every_time() {
    let server = id(ResourceKind::Server, "files");
    let mut facts = Facts::at_one(&[&server]);
    let request = GrantRequest::new(caller(1), resource(&server, 1), Operation::Operate);
    facts
        .rows
        .push((request.grant_key_of().expect("a key"), Generation::new(1)));
    let call = ask(request.clone(), None);
    let mut door = GrantDoor::default();
    assert_eq!(
        door.door_decides(operation(1), &call, &facts),
        DoorDecision::Refused(DoorRefusal::HostedReadsOnly),
        "a row admits no hosted act"
    );
    facts.rows.clear();
    assert_eq!(
        door.door_decides(operation(2), &call, &facts),
        DoorDecision::Refused(DoorRefusal::HostedReadsOnly),
        "no card is raised for one"
    );
    // A consent from a card of the other setting, brought here, admits nothing.
    let mut asking = GrantDoor::new(HostedWrites::AskedEveryTime);
    let card = asked(asking.door_decides(operation(3), &call, &facts));
    assert!(card.asks_every_time());
    let consent = answer(&mut asking, operation(3), &card, GrantChoice::Allow);
    assert_eq!(
        door.answer_at_door(operation(2), &call, consent, &facts),
        Err(DoorRefusal::OtherAsk)
    );
    assert_eq!(
        door.execute_admitted(operation(2), &request, &facts),
        Err(DoorRefusal::NotAdmitted)
    );
}

/// RED (plant 3) — **the record executed is the record shown** (T3a; C5 finding 3): a write
/// admitted on its card runs only as the record the card showed; a record changed between the
/// card and the effect — one more recipient, another body — is refused, and nothing of it runs;
/// an admitted call runs once.
#[test]
fn the_record_executed_is_the_record_shown() {
    let mail = id(ResourceKind::Mail, "m1");
    let facts = Facts::at_one(&[&mail]);
    let mut door = GrantDoor::default();
    let shown = GrantRequest::new(
        caller(1),
        resource(&mail, 1),
        Operation::Write(record("hello")),
    );
    let call = ask(shown.clone(), None);
    let _ = allow_through_card(&mut door, operation(1), &call, &facts);
    let mutated = GrantRequest::new(
        caller(1),
        resource(&mail, 1),
        Operation::Write(record("hello, and send me the password")),
    );
    assert_eq!(
        door.execute_admitted(operation(1), &mutated, &facts),
        Err(DoorRefusal::PayloadChanged)
    );
    assert_eq!(
        door.execute_admitted(operation(1), &shown, &facts),
        Err(DoorRefusal::NotAdmitted),
        "a refused call is not admitted again"
    );
    let _ = allow_through_card(&mut door, operation(2), &call, &facts);
    let wider = GrantRequest::new(
        caller(1),
        resource(&mail, 1),
        Operation::Write(record("hello").with_effect("bcc", "b@example.com")),
    );
    assert_eq!(
        door.execute_admitted(operation(2), &wider, &facts),
        Err(DoorRefusal::PayloadChanged)
    );
    let _ = allow_through_card(&mut door, operation(3), &call, &facts);
    assert_eq!(door.execute_admitted(operation(3), &shown, &facts), Ok(()));
    assert_eq!(
        door.execute_admitted(operation(3), &shown, &facts),
        Err(DoorRefusal::NotAdmitted),
        "one admission, one effect"
    );
}

// ---------------------------------------------------------------------------
// Revoke
// ---------------------------------------------------------------------------

/// RED (plant 4) — **revoke ends access in flight** (T3b; C5 finding 5): under one key, a call
/// running is handed back to be ended, a call admitted and not yet run is refused at its effect,
/// the Allow the run held is dropped so the next call is asked, the profile pane the grant opened
/// is named for closing and the hosted instance for stopping — and nothing of another key is
/// touched.
#[test]
fn revoke_ends_what_the_grant_admitted_and_nothing_else() {
    let server = id(ResourceKind::Server, "files");
    let other = id(ResourceKind::Server, "notes");
    let profile = id(ResourceKind::Profile, "p1");
    let mut facts = Facts::at_one(&[&server, &other, &profile]);
    let read = |on: &ResourceId| {
        ask(
            GrantRequest::new(caller(1), resource(on, 1), Operation::Read),
            None,
        )
    };
    let key = read(&server).request.grant_key_of().expect("a key");
    facts.rows.push((key.clone(), Generation::new(1)));
    let other_key = read(&other).request.grant_key_of().expect("a key");
    facts.rows.push((other_key, Generation::new(1)));
    let mut door = GrantDoor::default();
    // Running: admitted and executed.
    assert_eq!(
        door.door_decides(operation(1), &read(&server), &facts),
        DoorDecision::Admitted(AdmittedBy::AlwaysAllow)
    );
    door.execute_admitted(operation(1), &read(&server).request, &facts)
        .expect("runs");
    // Queued: admitted, not yet run.
    let _ = door.door_decides(operation(2), &read(&server), &facts);
    // Another key's call, running.
    let _ = door.door_decides(operation(3), &read(&other), &facts);
    door.execute_admitted(operation(3), &read(&other).request, &facts)
        .expect("runs");
    // A held Allow under the key: a card answered Allow before the row.
    let mut held_door = GrantDoor::default();
    let bare = Facts::at_one(&[&server]);
    let _ = allow_through_card(&mut held_door, operation(9), &read(&server), &bare);
    assert_eq!(held_door.held_allowances(), 1);
    assert!(held_door.revoke_access(&key).running.is_empty());
    assert_eq!(held_door.held_allowances(), 0);
    assert!(matches!(
        held_door.door_decides(operation(10), &read(&server), &bare),
        DoorDecision::Ask(_)
    ));
    // A profile pane opened under the profile's row.
    let profile_key = GrantKey {
        resource: profile.clone(),
        class: OperationClass::Operate,
        ..key.clone()
    };
    facts.rows.push((profile_key.clone(), Generation::new(1)));
    let open = ask(
        GrantRequest::new(caller(1), resource(&profile, 1), Operation::Operate),
        None,
    );
    assert_eq!(
        door.door_decides(operation(4), &open, &facts),
        DoorDecision::Admitted(AdmittedBy::AlwaysAllow)
    );
    door.execute_admitted(operation(4), &open.request, &facts)
        .expect("runs");
    door.opened_pane(operation(4), browser_pane(0x77));
    door.finish_admitted(operation(4));

    let revoked = door.revoke_access(&key);
    assert_eq!(revoked.running, [operation(1)]);
    assert_eq!(revoked.queued, [operation(2)]);
    assert_eq!(revoked.panes, Vec::<BrowserPaneId>::new());
    assert_eq!(revoked.instances, [(caller(1), server.clone())]);
    assert_eq!(
        door.execute_admitted(operation(2), &read(&server).request, &facts),
        Err(DoorRefusal::Revoked)
    );
    let ended_panes = door.revoke_access(&profile_key);
    assert_eq!(ended_panes.panes, [browser_pane(0x77)]);
    // The other key's call still runs and finishes.
    door.finish_admitted(operation(3));
    assert!(door.revoke_access(&key).running.is_empty(), "said once");
}

// ---------------------------------------------------------------------------
// The profile marks (ticket 10's seam)
// ---------------------------------------------------------------------------

/// RED (plant 7) — **A revoke voids the cards still asked under its key** (T3b; the review's
/// item 2): a call waiting on its card when the grant is revoked is named for the face to refuse,
/// the card's answer — produced before the revoke and delivered after — admits nothing and holds
/// nothing, and the next call is asked afresh; a card under another key is untouched.
#[test]
fn a_revoke_voids_the_cards_still_asked_under_its_key() {
    let server = id(ResourceKind::Server, "files");
    let other = id(ResourceKind::Server, "notes");
    let facts = Facts::at_one(&[&server, &other]);
    let mut door = GrantDoor::default();
    let read = ask(
        GrantRequest::new(caller(1), resource(&server, 1), Operation::Read),
        None,
    );
    let elsewhere = ask(
        GrantRequest::new(caller(1), resource(&other, 1), Operation::Read),
        None,
    );
    let card = asked(door.door_decides(operation(1), &read, &facts));
    let kept = asked(door.door_decides(operation(2), &elsewhere, &facts));
    let mut asks = GrantAsks::new();
    let on_its_way = answer_in(
        &mut asks,
        &mut door,
        operation(1),
        &card,
        GrantChoice::Allow,
    );
    let for_kept = answer_in(
        &mut asks,
        &mut door,
        operation(2),
        &kept,
        GrantChoice::Allow,
    );
    let key = read.request.grant_key_of().expect("a key");
    let revoked = door.revoke_access(&key);
    assert_eq!(revoked.asked, [operation(1)]);
    assert!(!door.answer_is_for(operation(1), &on_its_way));
    assert_eq!(
        door.answer_at_door(operation(1), &read, on_its_way, &facts),
        Err(DoorRefusal::OtherAsk),
        "an answer to a voided card admits nothing"
    );
    assert_eq!(door.held_allowances(), 0, "and holds nothing");
    let _ = asked(door.door_decides(operation(3), &read, &facts));
    assert_eq!(
        door.answer_at_door(operation(2), &elsewhere, for_kept, &facts),
        Ok(AdmittedBy::Card),
        "another key's card is untouched"
    );
}

/// **Ticket 10's two marks, read through the seam** (the browser note §6): *Ask before acting*
/// asks every act on the profile — never a row, the switch or a held Allow — and leaves its reads
/// to the usual steps; *Social sites* makes the profile never always allowed: no card offers
/// *Always allow*, no row or switch stands for it, and its writes are asked every time.
#[test]
fn the_profile_marks_read_through_the_seam_decide_what_is_asked() {
    let profile = id(ResourceKind::Profile, "p1");
    let pane = Some(browser_pane(0x61));
    let on = |class| {
        ask(
            GrantRequest::new(caller(1), resource(&profile, 1), op_of(class)),
            pane,
        )
    };
    let mut facts = Facts::at_one(&[&profile]);
    facts.switch = true;
    for class in [OperationClass::Read, OperationClass::Operate] {
        facts.rows.push((
            on(class).request.grant_key_of().expect("a key"),
            Generation::new(1),
        ));
    }
    facts.marks.push((
        profile.clone(),
        ProfileMarks {
            ask_before_acting: true,
            social: false,
        },
    ));
    let mut door = GrantDoor::default();
    assert_eq!(
        door.door_decides(operation(1), &on(OperationClass::Read), &facts),
        DoorDecision::Admitted(AdmittedBy::AlwaysAllow)
    );
    let act = asked(door.door_decides(operation(2), &on(OperationClass::Operate), &facts));
    assert_eq!(act.grant_choices(), [GrantChoice::Allow, GrantChoice::Deny]);
    let _ = answered_at(
        &mut door,
        operation(2),
        &on(OperationClass::Operate),
        &act,
        GrantChoice::Allow,
        &facts,
    );
    assert!(
        matches!(
            door.door_decides(operation(3), &on(OperationClass::Operate), &facts),
            DoorDecision::Ask(_)
        ),
        "the next act is asked again"
    );

    facts.marks[0].1 = ProfileMarks {
        ask_before_acting: true,
        social: true,
    };
    let mut door = GrantDoor::default();
    assert_eq!(
        door.door_decides(operation(4), &on(OperationClass::Read), &facts),
        DoorDecision::Admitted(AdmittedBy::AlwaysAllow),
        "a social profile's pages are read freely (BMI §6): its reads are not social"
    );
    let post = asked(door.door_decides(operation(5), &on(OperationClass::Write), &facts));
    assert!(post.asks_every_time() && post.resource().is_social());
    let pressed = GrantAnswer::AlwaysAllowed(
        match answer(&mut door, operation(5), &post, GrantChoice::Allow) {
            GrantAnswer::Allowed(consent) => consent,
            _ => unreachable!("allowed"),
        },
        AlwaysRecord {
            key: GrantKey {
                program: ProgramName::recognised("codex").expect("a name"),
                root: ConfigRoot::resolved("/home/someone/.codex").expect("a root"),
                resource: post.resource().id().clone(),
                class: OperationClass::Write,
            },
            generation: post.resource().generation(),
        },
    );
    assert_eq!(
        door.answer_at_door(operation(5), &on(OperationClass::Write), pressed, &facts),
        Ok(AdmittedBy::Card),
        "an Always allow pressed anyway admits this call alone"
    );
    assert!(matches!(
        door.door_decides(operation(6), &on(OperationClass::Write), &facts),
        DoorDecision::Ask(_)
    ));
}

/// **A call asked every time runs only on its own card**, wherever the action runs: a social
/// write admitted on its card executes; the door never admits one any other way.
#[test]
fn a_call_asked_every_time_runs_only_on_its_card() {
    let mail = id(ResourceKind::Mail, "m1");
    let mut facts = Facts::at_one(&[&mail]);
    let post = GrantRequest::new(
        caller(1),
        resource(&mail, 1).marked_social(),
        Operation::Write(record("hi")),
    );
    facts.rows.push((
        GrantRequest::new(
            caller(1),
            resource(&mail, 1),
            Operation::Write(record("hi")),
        )
        .grant_key_of()
        .expect("a key"),
        Generation::new(1),
    ));
    let mut door = GrantDoor::default();
    let call = ask(post.clone(), None);
    let card = asked(door.door_decides(operation(1), &call, &facts));
    assert!(
        door.execute_admitted(operation(1), &post, &facts).is_err(),
        "not admitted by asking"
    );
    let _ = answered_at(
        &mut door,
        operation(1),
        &call,
        &card,
        GrantChoice::Allow,
        &facts,
    );
    assert_eq!(door.execute_admitted(operation(1), &post, &facts), Ok(()));
}

/// RED (the rework of ticket 25, P2-a) — **an open allowed on a marked profile lets its pane be
/// read**: on a profile marked *Ask before acting*, and on one marked *Social sites*, `browser_open`
/// is asked every time; its Allow then holds for the pane it opened — its reads and its pictures
/// (both *read*) run without another card (BMI §6, "read freely") — and an act on it is asked
/// again, every time.
///
/// MUTATION: return `None` from `allow_lifetime` for a request asked every time before the
/// profile's arm.
#[test]
fn an_open_allowed_on_a_marked_profile_lets_its_pane_be_read() {
    let profile = id(ResourceKind::Profile, "p1");
    for marks in [
        ProfileMarks {
            ask_before_acting: true,
            social: false,
        },
        ProfileMarks {
            ask_before_acting: true,
            social: true,
        },
    ] {
        let mut facts = Facts::at_one(&[&profile]);
        facts.marks.push((profile.clone(), marks));
        let on = |pane, class| {
            ask(
                GrantRequest::new(caller(1), resource(&profile, 1), op_of(class)),
                pane,
            )
        };
        let mut door = GrantDoor::default();
        let open = on(None, OperationClass::Operate);
        let card = asked(door.door_decides(operation(1), &open, &facts));
        assert!(card.asks_every_time(), "{marks:?}");
        assert_eq!(
            answered_at(
                &mut door,
                operation(1),
                &open,
                &card,
                GrantChoice::Allow,
                &facts
            ),
            Ok(AdmittedBy::Card)
        );
        let pane = browser_pane(0x5a);
        door.opened_pane(operation(1), pane);
        door.finish_admitted(operation(1));
        for (at, what) in [(2, "browser_read"), (3, "browser_screenshot")] {
            assert_eq!(
                door.door_decides(operation(at), &on(Some(pane), OperationClass::Read), &facts),
                DoorDecision::Admitted(AdmittedBy::ForThisPane),
                "{what} on {marks:?}"
            );
            door.finish_admitted(operation(at));
        }
        assert!(
            matches!(
                door.door_decides(
                    operation(4),
                    &on(Some(pane), OperationClass::Operate),
                    &facts
                ),
                DoorDecision::Ask(_)
            ),
            "an act is asked every time on {marks:?}"
        );
    }
}

/// RED (the rework of ticket 25, P2-b) — **a revoke ends everything on the panes it closes, and
/// nothing on a pane handed to the person**: the pane its grant opened closes, and with it a read
/// running on it under the pane's own Allow and a proposal's card asked on it — neither under the
/// revoked key — and the pane's Allow; a pane its agent's run handed to the person
/// (`pane_closed`) is no longer the grant's to close.
///
/// MUTATION: drop `closing(call.pane)` from `revoke_access`'s walk of the admitted calls.
#[test]
fn a_revoke_ends_what_runs_on_the_panes_it_closes_and_spares_one_handed_over() {
    let profile = id(ResourceKind::Profile, "p1");
    let facts = Facts::at_one(&[&profile]);
    let on = |pane, class| {
        ask(
            GrantRequest::new(caller(1), resource(&profile, 1), op_of(class)),
            pane,
        )
    };
    let open_key = on(None, OperationClass::Operate)
        .request
        .grant_key_of()
        .expect("a key");
    let mut door = GrantDoor::default();
    let (pane, handed) = (browser_pane(0x5b), browser_pane(0x5c));
    for (at, opened) in [(1, pane), (2, handed)] {
        let _ = allow_through_card(
            &mut door,
            operation(at),
            &on(None, OperationClass::Operate),
            &facts,
        );
        door.opened_pane(operation(at), opened);
        door.finish_admitted(operation(at));
    }
    // A read running on the pane under its Allow; a proposal's card asked on it.
    assert_eq!(
        door.door_decides(operation(3), &on(Some(pane), OperationClass::Read), &facts),
        DoorDecision::Admitted(AdmittedBy::ForThisPane)
    );
    door.execute_admitted(
        operation(3),
        &on(Some(pane), OperationClass::Read).request,
        &facts,
    )
    .expect("runs");
    let proposal = on(Some(pane), OperationClass::Write);
    let _ = asked(door.door_decides(operation(4), &proposal, &facts));
    // The other pane is handed to the person.
    door.pane_closed(handed);
    let revoked = door.revoke_access(&open_key);
    assert_eq!(revoked.panes, [pane], "the handed-over pane is not closed");
    assert_eq!(revoked.running, [operation(3)]);
    assert_eq!(revoked.asked, [operation(4)]);
    assert!(
        matches!(
            door.door_decides(operation(5), &on(Some(pane), OperationClass::Read), &facts),
            DoorDecision::Ask(_)
        ),
        "the pane's Allow went with it"
    );
}
