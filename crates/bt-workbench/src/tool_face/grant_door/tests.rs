//! The grant door's pure tests (0.5.0 T-05-GRANT-DOOR): the precedence over every class and every
//! state of the lists, how long an Allow holds (Q9), a generation's change, the record compared at
//! its effect, revoke reaching what is in flight, and ticket 10's two profile marks.

use super::*;
use crate::grant::{
    Answered, ExecutionRecord, GrantAsks, GrantChoice, Operation, ProgramName, Resource,
};
use crate::session::{AgentEpoch, Incarnation};

fn session(n: u128) -> SessionId {
    SessionId::parse(&format!("{n:032x}")).expect("thirty-two hex digits")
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

fn ask(request: GrantRequest, pane: Option<SessionId>) -> DoorAsk {
    let root_now = request.requester().root().cloned();
    DoorAsk {
        request,
        pane,
        root_now,
    }
}

/// **The person's answer to `request`'s card**, through the card's own queue.
fn answer(request: &GrantRequest, choice: GrantChoice) -> GrantAnswer {
    let mut asks = GrantAsks::new();
    let asked = asks.ask_grant(request.clone());
    match asks.answer_grant(asked, choice).expect("answered") {
        Answered::Allowed(consent) => GrantAnswer::Allowed(consent),
        Answered::AlwaysAllowed(consent, _) => GrantAnswer::AlwaysAllowed(consent),
        Answered::Denied => GrantAnswer::Denied,
    }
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
    door.answer_at_door(at, call, answer(&card, GrantChoice::Allow), facts)
        .expect("allowed")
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NeverState {
    Clear,
    Social,
    EveryTime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AlwaysState {
    Nothing,
    Row,
    Switch,
    Held,
}

#[derive(Debug, Eq, PartialEq)]
enum Expect {
    Refused(DoorRefusal),
    Admitted(AdmittedBy),
    Ask { always_offered: bool },
}

/// **What the precedence says**, written out from the note's four steps rather than from the
/// door's code: the first refusal; then never-always; then what stands; then the card.
fn expected(
    kind: ResourceKind,
    class: OperationClass,
    deny: DenyState,
    never: NeverState,
    always: AlwaysState,
) -> Expect {
    match deny {
        DenyState::Gone => return Expect::Refused(DoorRefusal::ResourceGone),
        DenyState::Stale => return Expect::Refused(DoorRefusal::StaleGeneration),
        DenyState::RootMoved => return Expect::Refused(DoorRefusal::RootMoved),
        DenyState::Clear => {}
    }
    if kind == ResourceKind::Server && class == OperationClass::Write {
        return Expect::Refused(DoorRefusal::HostedWritesNotOffered);
    }
    if never != NeverState::Clear {
        return Expect::Ask {
            always_offered: false,
        };
    }
    let held = match (kind, class) {
        (_, OperationClass::Write) => None,
        (ResourceKind::Profile, _) => Some(AdmittedBy::ForThisPane),
        (_, OperationClass::Read) => Some(AdmittedBy::ForThisRun),
        _ => None,
    };
    let stands = match always {
        AlwaysState::Nothing => None,
        AlwaysState::Row => Some(AdmittedBy::AlwaysAllow),
        AlwaysState::Switch => (kind == ResourceKind::Profile).then_some(AdmittedBy::MasterSwitch),
        AlwaysState::Held => held,
    };
    stands.map_or(
        Expect::Ask {
            always_offered: true,
        },
        Expect::Admitted,
    )
}

/// **The precedence over every class and every state of the lists** (C5 finding 4; the note's
/// deny > never-always > always-allow > ask): four kinds of resource × read, operate, write × a
/// clear deny list, a gone resource, a stale generation, a moved root × no mark, social, asked
/// every time × nothing standing, a row, the master switch, a held Allow — 576 cases, each
/// decided by the door and compared with the four steps written out. Plant 5's witness (the deny
/// list consulted after the grant) and plant 1's (a social write offered *Always allow*).
#[test]
fn the_precedence_holds_for_every_class_and_every_state_of_the_lists() {
    let kinds = [
        ResourceKind::Tier,
        ResourceKind::Profile,
        ResourceKind::Mail,
        ResourceKind::Server,
    ];
    let classes = [
        OperationClass::Read,
        OperationClass::Operate,
        OperationClass::Write,
    ];
    let denies = [
        DenyState::Clear,
        DenyState::Gone,
        DenyState::Stale,
        DenyState::RootMoved,
    ];
    let nevers = [NeverState::Clear, NeverState::Social, NeverState::EveryTime];
    let alwayses = [
        AlwaysState::Nothing,
        AlwaysState::Row,
        AlwaysState::Switch,
        AlwaysState::Held,
    ];
    let pane = session(0x9a);
    let mut cases = 0;
    for kind in kinds {
        for class in classes {
            for deny in denies {
                for never in nevers {
                    for always in alwayses {
                        if kind == ResourceKind::Tier && deny == DenyState::Gone {
                            // Nothing stands behind a tier that could go.
                            continue;
                        }
                        cases += 1;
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
                        let mut shown = resource(&resource_id, generation);
                        if never == NeverState::Social {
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
                        if never == NeverState::EveryTime {
                            request = request.asked_every_time();
                        }
                        let mut door = GrantDoor::default();
                        let call = ask(request.clone(), Some(pane));
                        match always {
                            AlwaysState::Nothing => {}
                            AlwaysState::Row => facts.rows.push((
                                request.grant_key_of().unwrap_or(GrantKey {
                                    program: ProgramName::recognised("codex").expect("a name"),
                                    root: ConfigRoot::resolved("/home/someone/.codex")
                                        .expect("a root"),
                                    resource: resource_id.clone(),
                                    class,
                                }),
                                Generation::new(generation),
                            )),
                            AlwaysState::Switch => facts.switch = true,
                            AlwaysState::Held => {
                                // An earlier call of the same run, answered Allow on its card.
                                if let DoorDecision::Ask(card) =
                                    door.door_decides(operation(1), &call, &facts)
                                {
                                    let _ = door.answer_at_door(
                                        operation(1),
                                        &call,
                                        answer(&card, GrantChoice::Allow),
                                        &facts,
                                    );
                                }
                                door.finish_admitted(operation(1));
                            }
                        }
                        let mut call = call;
                        match deny {
                            DenyState::Clear => {}
                            DenyState::Gone => facts.generations.clear(),
                            DenyState::Stale => {
                                if kind == ResourceKind::Tier {
                                    call.request = GrantRequest::new(
                                        caller(1),
                                        resource(&resource_id, 1),
                                        op_of(class),
                                    );
                                    if never == NeverState::EveryTime {
                                        call.request = call.request.asked_every_time();
                                    }
                                    if never == NeverState::Social {
                                        call.request = call.request.with_social_resource();
                                    }
                                } else {
                                    facts.set_generation(&resource_id, 2);
                                }
                            }
                            DenyState::RootMoved => call.root_now = root("/home/someone/.other"),
                        }
                        let decided = door.door_decides(operation(2), &call, &facts);
                        let got = match decided {
                            DoorDecision::Refused(refusal) => Expect::Refused(refusal),
                            DoorDecision::Admitted(by) => {
                                assert_eq!(
                                    door.execute_admitted(operation(2), &call.request),
                                    Ok(()),
                                    "an admitted call runs: {kind:?} {class:?} {deny:?} {never:?} {always:?}"
                                );
                                Expect::Admitted(by)
                            }
                            DoorDecision::Ask(card) => {
                                let offered =
                                    card.grant_choices().contains(&GrantChoice::AlwaysAllow);
                                if card.resource().is_social() {
                                    assert!(!offered, "a social card offers no Always allow");
                                }
                                Expect::Ask {
                                    always_offered: offered,
                                }
                            }
                        };
                        assert_eq!(
                            got,
                            expected(kind, class, deny, never, always),
                            "{kind:?} {class:?} {deny:?} {never:?} {always:?}"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(cases, 4 * 3 * 4 * 3 * 4 - 3 * 3 * 4);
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
        DoorDecision::Refused(DoorRefusal::HostedWritesNotOffered)
    );
    let mut door = GrantDoor::new(HostedWrites::AskedEveryTime);
    let card = asked(door.door_decides(operation(1), &call, &facts));
    assert_eq!(
        card.grant_choices(),
        [GrantChoice::Allow, GrantChoice::Deny]
    );
    assert_eq!(
        door.answer_at_door(
            operation(1),
            &call,
            answer(&card, GrantChoice::Allow),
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
    let (first, second) = (session(0x51), session(0x52));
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
    let opened = session(0x53);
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
    let _ = allow_through_card(&mut door, operation(1), &read_at(1), &facts);
    facts.rows.push((
        read_at(1).request.grant_key_of().expect("a key"),
        Generation::new(1),
    ));
    // A card asked under 1, answered after the account moved to 2.
    let card = asked(GrantDoor::default().door_decides(
        operation(2),
        &read_at(1),
        &Facts::at_one(&[&mail]),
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
        door.answer_at_door(
            operation(5),
            &read_at(1),
            answer(&card, GrantChoice::Allow),
            &facts
        ),
        Err(DoorRefusal::StaleGeneration)
    );
    // A card asked under 2 is not spent on a call composed under 1.
    assert_eq!(
        door.answer_at_door(
            operation(6),
            &read_at(2),
            answer(&read_at(1).request, GrantChoice::Allow),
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
        door.answer_at_door(
            operation(5),
            &retargeted,
            answer(&card, GrantChoice::Allow),
            &facts
        ),
        Err(DoorRefusal::RootMoved)
    );
}

/// **Deny refuses, a card no longer asked refuses, and one answer is spent on its own call**
/// (C5 finding 8): a consent given to one caller, resource or operation is refused on another.
#[test]
fn an_answer_is_applied_once_to_its_own_call() {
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
        door.answer_at_door(
            operation(1),
            &read,
            answer(&card, GrantChoice::Deny),
            &facts
        ),
        Err(DoorRefusal::Denied)
    );
    assert_eq!(
        door.answer_at_door(operation(1), &read, GrantAnswer::NoLongerAsked, &facts),
        Err(DoorRefusal::NoLongerAsked)
    );
    let elsewhere = ask(
        GrantRequest::new(caller(1), resource(&other, 1), Operation::Read),
        None,
    );
    assert_eq!(
        door.answer_at_door(
            operation(2),
            &elsewhere,
            answer(&card, GrantChoice::Allow),
            &facts
        ),
        Err(DoorRefusal::PayloadChanged)
    );
    let another_run = ask(
        GrantRequest::new(caller(2), resource(&mail, 1), Operation::Read),
        None,
    );
    assert_eq!(
        door.answer_at_door(
            operation(3),
            &another_run,
            answer(&card, GrantChoice::Allow),
            &facts
        ),
        Err(DoorRefusal::OtherCaller)
    );
    assert_eq!(
        door.held_allowances(),
        0,
        "no refused answer holds anything"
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
        door.execute_admitted(operation(1), &mutated),
        Err(DoorRefusal::PayloadChanged)
    );
    assert_eq!(
        door.execute_admitted(operation(1), &shown),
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
        door.execute_admitted(operation(2), &wider),
        Err(DoorRefusal::PayloadChanged)
    );
    let _ = allow_through_card(&mut door, operation(3), &call, &facts);
    assert_eq!(door.execute_admitted(operation(3), &shown), Ok(()));
    assert_eq!(
        door.execute_admitted(operation(3), &shown),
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
    door.execute_admitted(operation(1), &read(&server).request)
        .expect("runs");
    // Queued: admitted, not yet run.
    let _ = door.door_decides(operation(2), &read(&server), &facts);
    // Another key's call, running.
    let _ = door.door_decides(operation(3), &read(&other), &facts);
    door.execute_admitted(operation(3), &read(&other).request)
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
    door.execute_admitted(operation(4), &open.request)
        .expect("runs");
    door.opened_pane(operation(4), session(0x77));
    door.finish_admitted(operation(4));

    let revoked = door.revoke_access(&key);
    assert_eq!(revoked.running, [operation(1)]);
    assert_eq!(revoked.queued, [operation(2)]);
    assert_eq!(revoked.panes, Vec::<SessionId>::new());
    assert_eq!(revoked.instances, [(caller(1), server.clone())]);
    assert_eq!(
        door.execute_admitted(operation(2), &read(&server).request),
        Err(DoorRefusal::Revoked)
    );
    let ended_panes = door.revoke_access(&profile_key);
    assert_eq!(ended_panes.panes, [session(0x77)]);
    // The other key's call still runs and finishes.
    door.finish_admitted(operation(3));
    assert!(door.revoke_access(&key).running.is_empty(), "said once");
}

// ---------------------------------------------------------------------------
// The profile marks (ticket 10's seam)
// ---------------------------------------------------------------------------

/// **Ticket 10's two marks, read through the seam** (the browser note §6): *Ask before acting*
/// asks every act on the profile — never a row, the switch or a held Allow — and leaves its reads
/// to the usual steps; *Social sites* makes the profile never always allowed: no card offers
/// *Always allow*, no row or switch stands for it, and its writes are asked every time.
#[test]
fn the_profile_marks_read_through_the_seam_decide_what_is_asked() {
    let profile = id(ResourceKind::Profile, "p1");
    let pane = Some(session(0x61));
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
    let _ = door.answer_at_door(
        operation(2),
        &on(OperationClass::Operate),
        answer(&act, GrantChoice::Allow),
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
    let read = asked(door.door_decides(operation(4), &on(OperationClass::Read), &facts));
    assert!(read.resource().is_social());
    assert_eq!(
        read.grant_choices(),
        [GrantChoice::Allow, GrantChoice::Deny]
    );
    assert_eq!(
        door.answer_at_door(
            operation(4),
            &on(OperationClass::Read),
            answer(&read, GrantChoice::Allow),
            &facts
        ),
        Ok(AdmittedBy::Card)
    );
    let post = asked(door.door_decides(operation(5), &on(OperationClass::Write), &facts));
    assert!(post.asks_every_time() && post.resource().is_social());
    assert_eq!(
        door.answer_at_door(
            operation(5),
            &on(OperationClass::Write),
            GrantAnswer::AlwaysAllowed(match answer(&post, GrantChoice::Allow) {
                GrantAnswer::Allowed(consent) => consent,
                _ => unreachable!("allowed"),
            }),
            &facts
        ),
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
        door.execute_admitted(operation(1), &post).is_err(),
        "not admitted by asking"
    );
    let _ = door.answer_at_door(
        operation(1),
        &call,
        answer(&card, GrantChoice::Allow),
        &facts,
    );
    assert_eq!(door.execute_admitted(operation(1), &post), Ok(()));
}
