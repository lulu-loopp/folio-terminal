//! The grant card's tests (0.5.0 T-05-CARD): no default answer, `Escape` only puts it away, one
//! answer across every window, a card gone with its asker, and what the card says — each against a
//! requester the session registry itself answers for.

use std::cell::RefCell;
use std::rc::Rc;

use bt_workbench::grant::{
    ConfigRoot, ExecutionRecord, Generation, GrantRequest, Operation, ProgramName, Requester,
    Resource, ResourceId, ResourceKind,
};
use bt_workbench::session::{
    AgentEpoch, ChildLanding, ChildProgram, ChildPurpose, HookLine, Incarnation, LineSays,
    NamedSession, SendStamp, SessionId,
};

use super::*;
use crate::grant_records::GrantStore;
use crate::update_card::{Card, Key, key};

/// **A session of `registry`'s whose current child is Claude Code**, landed.
pub(crate) fn landed_child(
    registry: &mut crate::SessionRegistry,
    session: SessionId,
) -> Incarnation {
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            crate::tool_credential::mint_child_credentials(None).fresh,
            ChildProgram::Agent {
                vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
            },
            None,
        )
        .expect("a live session takes its next child");
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("the token is the reservation")
        .incarnation
}

/// **The child's agent starts a conversation**, as its hook's start line says, and the run it
/// opened.
pub(crate) fn started(
    registry: &mut crate::SessionRegistry,
    session: SessionId,
    incarnation: Incarnation,
) -> AgentEpoch {
    started_at_home(registry, session, incarnation, None)
}

/// [`started`], the hook's start line naming `home` as the agent's configuration folder.
pub(crate) fn started_at_home(
    registry: &mut crate::SessionRegistry,
    session: SessionId,
    incarnation: Incarnation,
    home: Option<String>,
) -> AgentEpoch {
    let conversation = "c0a7e5a1-0000-4000-8000-00000000c0de".to_owned();
    let message = crate::attention_wire::Message {
        capability: String::new(),
        family: crate::attention_map::CLAUDE_CODE.to_owned(),
        event: "SessionStart".to_owned(),
        id: Some(conversation.clone()),
        text: None,
        resume: None,
        another_client: false,
        ended: None,
        command: None,
        sent: Some(crate::test_support::next_sent()),
    };
    let line = HookLine {
        vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
        says: LineSays::Started(NamedSession {
            id: conversation.clone(),
            cwd: "/work".to_owned(),
            home,
            launch: None,
        }),
        command: None,
        sent: Some(SendStamp::from_ticks(crate::test_support::next_sent())),
        conversation: Some(conversation),
    };
    let _ = registry.hear(session, incarnation, vec![(message, line)]);
    registry
        .run(session, incarnation)
        .expect("the agent's start opens a run")
}

/// **A running agent of `registry`'s, as the grant door would name it**: its session, its current
/// child and the child's open run, with the program its hook recognised and its root.
pub(crate) fn running_agent(registry: &mut crate::SessionRegistry) -> Requester {
    let session = registry
        .create(bt_platform::attention_pipe::unguessable_bits())
        .expect("fresh bits are no issued id");
    agent_in_session(registry, session)
}

/// **`session`'s next child is a running agent**, named as the grant door would name it — the
/// asker a pane's own session holds.
pub(crate) fn agent_in_session(
    registry: &mut crate::SessionRegistry,
    session: SessionId,
) -> Requester {
    let incarnation = landed_child(registry, session);
    let run = started(registry, session, incarnation);
    Requester::new(session, incarnation, run)
        .with_program(ProgramName::recognised(crate::attention_map::CLAUDE_CODE).expect("a family"))
        .with_root(ConfigRoot::resolved("C:/Users/someone/.claude").expect("a root"))
}

pub(crate) fn mailbox() -> Resource {
    Resource::new(
        ResourceId::new(ResourceKind::Mail, "6f1c").expect("an id"),
        Generation::new(2),
        "Work mail",
    )
}

pub(crate) fn read_by(requester: &Requester) -> GrantRequest {
    GrantRequest::new(requester.clone(), mailbox(), Operation::Read)
}

/// What the asker heard, in order, named.
pub(crate) type Heard = Rc<RefCell<Vec<&'static str>>>;

/// The asker's road: it writes down what it hears.
pub(crate) fn road(heard: &Heard) -> impl FnOnce(GrantReply) + 'static {
    let heard = Rc::clone(heard);
    move |reply| {
        heard.borrow_mut().push(match reply {
            GrantReply::Allowed(_) => "allowed",
            GrantReply::Denied(_) => "denied",
            GrantReply::AlwaysAllowed(..) => "always allowed",
            GrantReply::NoLongerAsked(_) => "no longer asked",
        });
    }
}

/// A grant store over a scratch `grants.json` of the test's own.
fn scratch_store(case: &str) -> (std::path::PathBuf, GrantStore) {
    let dir = bt_testpath::temp_path(case);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    let store = GrantStore::at(dir.join(crate::grant_records::GRANTS_FILE_NAME));
    (dir, store)
}

/// RED (plant 1) — **the grant card has no default answer** (packet Q2): no verb is drawn in the
/// accent, and `Enter` on the card as it rises presses nothing — so a return key already on its
/// way, typed into a terminal, answers no grant. Only a ring a key lit is pressed.
///
/// MUTATION: make `GrantVerb::recommended` answer `verbs.first().copied()` (Allow as the card's
/// default button): `primary()` names it.
#[test]
fn the_grant_card_has_no_default_answer() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let paint = grant_paint(&read_by(&asker), AskShows::Asking);
    assert_eq!(
        paint.verbs,
        vec![GrantVerb::Allow, GrantVerb::Deny, GrantVerb::AlwaysAllow],
        "the three answers, Allow first"
    );
    assert_eq!(paint.primary(), None, "no answer is drawn as the default");
    let mut card = Card::<GrantVerb>::default();
    assert_eq!(
        key(&mut card, &paint.verbs, Key::Press),
        None,
        "Enter on the card as it rises answers nothing"
    );
    assert_eq!(
        key(&mut card, &paint.verbs, Key::Step { forward: true }),
        None
    );
    assert_eq!(
        key(&mut card, &paint.verbs, Key::Press),
        Some(GrantVerb::AlwaysAllow),
        "a ring a key lit is pressed: the rightmost drawn, as on every card of the family"
    );
}

/// **`Escape` puts the card away, and it is not a Deny** (packet Q2): the key answers *put away*,
/// a press of it folds the card, the asker hears nothing, and the card is answered later.
#[test]
fn escape_puts_the_grant_card_away_and_the_asker_hears_nothing() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let (dir, store) = scratch_store("folio-grant-card-escape");
    let heard = Heard::default();
    let mut desk = GrantDesk::default();
    let first = desk.ask_grant(read_by(&asker), road(&heard));
    let second = desk.ask_grant(read_by(&asker), road(&heard));
    let live = |requester: &Requester| asker_is_live(&registry, requester);

    let mut card = Card::<GrantVerb>::default();
    let put_away = key(&mut card, &[], Key::Later).expect("Escape answers a verb");
    assert_eq!(put_away, GrantVerb::PutAway);
    assert!(desk.press_grant_verb(first, put_away, live, &store));
    assert!(
        heard.borrow().is_empty(),
        "putting a card away tells its asker nothing"
    );
    assert_eq!(
        desk.grant_strip_of(asker.session(), true)
            .map(|strip| strip.id),
        Some(second),
        "the next card in arrival order is shown"
    );
    assert!(desk.press_grant_verb(second, GrantVerb::Deny, live, &store));
    assert_eq!(*heard.borrow(), vec!["denied"]);
    assert!(desk.asks.raise_folded());
    assert!(desk.press_grant_verb(first, GrantVerb::Allow, live, &store));
    assert_eq!(
        *heard.borrow(),
        vec!["denied", "allowed"],
        "the folded card is answered later"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **One answer, wherever it is clicked** (C5 finding 8): the card two windows show is one object;
/// the first press answers it and the asker hears once; the second window's press answers
/// nothing and records nothing.
#[test]
fn a_grant_card_is_answered_once_across_windows() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let (dir, store) = scratch_store("folio-grant-card-once");
    let heard = Heard::default();
    let mut desk = GrantDesk::default();
    let request = read_by(&asker);
    let id = desk.ask_grant(request.clone(), road(&heard));
    let live = |requester: &Requester| asker_is_live(&registry, requester);
    assert!(desk.press_grant_verb(id, GrantVerb::Allow, live, &store));
    assert!(!desk.press_grant_verb(id, GrantVerb::AlwaysAllow, live, &store));
    assert_eq!(*heard.borrow(), vec!["allowed"], "the asker heard once");
    assert!(
        desk.grant_strip_of(asker.session(), true).is_none(),
        "and no window shows the card any more"
    );
    assert!(
        !store.grant_matches(&request),
        "the second press recorded nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED (plant P1-1) — **An *Always allow* hands its row on with the answer and keeps nothing
/// itself**: the asker hears the press once, the row it proposes is the request's own key under
/// its generation, and `grants.json` holds nothing yet — the face keeps it only once the call
/// stands again at the door (`ToolHost::keep_always`).
#[test]
fn always_allow_hands_its_row_on_with_the_answer_and_records_nothing_at_the_press() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let (dir, store) = scratch_store("folio-grant-card-always");
    let proposed: Rc<RefCell<Vec<bt_workbench::grant::AlwaysRecord>>> = Rc::default();
    let mut desk = GrantDesk::default();
    let request = read_by(&asker);
    let heard = Rc::clone(&proposed);
    let id = desk.ask_grant(request.clone(), move |reply| {
        if let GrantReply::AlwaysAllowed(_, record) = reply {
            heard.borrow_mut().push(record);
        }
    });
    let live = |requester: &Requester| asker_is_live(&registry, requester);
    assert!(desk.press_grant_verb(id, GrantVerb::AlwaysAllow, live, &store));
    let proposed = proposed.borrow();
    assert_eq!(proposed.len(), 1, "heard once");
    assert_eq!(
        Some(&proposed[0].key),
        request.grant_key_of().as_ref(),
        "the row is the request's own key"
    );
    assert_eq!(proposed[0].generation, request.resource().generation());
    assert!(
        !store.grant_matches(&request),
        "the press itself records nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A card whose asker went is taken away unanswered** (packet Q2; Q37), on the session
/// registry's word: while the agent's run is open its card stays; once its child is replaced the
/// card reads *No longer asked*, offers nothing, its asker hears so once, and an *Always allow*
/// pressed on it in another window records nothing.
#[test]
fn a_card_whose_asker_went_reads_no_longer_asked_and_records_nothing() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let (dir, store) = scratch_store("folio-grant-card-gone");
    let heard = Heard::default();
    let mut desk = GrantDesk::default();
    let request = read_by(&asker);
    let id = desk.ask_grant(request.clone(), road(&heard));

    assert!(asker_is_live(&registry, &asker));
    assert_eq!(
        desk.settle_gone(|requester| asker_is_live(&registry, requester)),
        Vec::new(),
        "a live asker's card stays"
    );

    let _ = landed_child(&mut registry, asker.session());
    assert!(
        !asker_is_live(&registry, &asker),
        "a replaced child asks no more"
    );
    assert_eq!(
        desk.settle_gone(|requester| asker_is_live(&registry, requester)),
        vec![id]
    );
    assert_eq!(*heard.borrow(), vec!["no longer asked"]);
    let strip = desk
        .grant_strip_of(asker.session(), true)
        .expect("shown until it is put away");
    assert_eq!(strip.id, id);
    assert!(
        strip.verbs.is_empty(),
        "a card no longer asked offers no answer"
    );
    assert!(
        strip
            .sentence
            .ends_with(Text::GrantCardNoLongerAsked.text()),
        "{}",
        strip.sentence
    );
    let live = |requester: &Requester| asker_is_live(&registry, requester);
    assert!(!desk.press_grant_verb(id, GrantVerb::AlwaysAllow, live, &store));
    assert!(!store.grant_matches(&request), "nothing was recorded");
    assert_eq!(*heard.borrow(), vec!["no longer asked"], "heard once");
    assert!(desk.press_grant_verb(id, GrantVerb::PutAway, live, &store));
    assert!(
        desk.grant_strip_of(asker.session(), true).is_none(),
        "put away, it is gone"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A card the asker withdraws** reads *No longer asked* and its asker hears so once.
#[test]
fn a_withdrawn_grant_card_tells_its_asker_once() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let heard = Heard::default();
    let mut desk = GrantDesk::default();
    let id = desk.ask_grant(read_by(&asker), road(&heard));
    assert!(desk.withdraw_grant_ask(id));
    assert!(!desk.withdraw_grant_ask(id));
    assert_eq!(*heard.borrow(), vec!["no longer asked"]);
}

/// **What the card says**: Folio's statement naming the agent by its product and the resource by
/// its label; for a write, the record that runs, every argument by name; then the agent's reason
/// as the agent's own words. A program this build does not know is named as its hook named it,
/// and none established is *An agent*.
#[test]
fn the_grant_card_states_who_asks_for_what_and_the_reason_as_the_agents() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let write = GrantRequest::new(
        asker.clone(),
        mailbox(),
        Operation::Write(
            ExecutionRecord::new("op-1", "mail_send", "a@example.com")
                .with_effect("subject", "Hi")
                .with_effect("body", "See you"),
        ),
    )
    .with_reason("the person asked for a reply");
    let paint = grant_paint(&write, AskShows::Asking);
    assert_eq!(
        paint.heading.as_deref(),
        Some(
            Text::GrantCardAsksWrite
                .text()
                .replace("{agent}", "Claude Code")
                .replace("{resource}", "Work mail")
                .as_str()
        )
    );
    let reason = Text::GrantCardReason
        .text()
        .replace("{agent}", "Claude Code")
        .replace("{reason}", "the person asked for a reply");
    assert_eq!(
        paint.detail,
        Some(format!(
            "a@example.com · subject: Hi · body: See you {reason}"
        ))
    );

    let unknown = Requester::new(asker.session(), asker.incarnation(), asker.run())
        .with_program(ProgramName::recognised("aider").expect("a family"));
    let paint = grant_paint(&read_by(&unknown), AskShows::Asking);
    assert!(
        paint
            .heading
            .as_deref()
            .is_some_and(|text| text.contains("aider"))
    );
    assert_eq!(
        paint.detail, None,
        "a read carries no record and no reason was given"
    );
    let bare = Requester::new(asker.session(), asker.incarnation(), asker.run());
    let paint = grant_paint(&read_by(&bare), AskShows::Asking);
    assert!(
        paint
            .heading
            .as_deref()
            .is_some_and(|text| text.contains(Text::GrantCardAnAgent.text()))
    );
    assert_eq!(
        paint.verbs,
        vec![GrantVerb::Allow, GrantVerb::Deny],
        "no Always allow for a program not established"
    );
}

/// **The strip says the card in one line** (option A, 2026-12-04): Folio's statement, a write's
/// record collapsed after it, *n more* when the same agent waits behind; the `⌄` first when there
/// is a record or a reason to open, then the answers in the card's order — no default among them,
/// because the strip's verbs are the card's and the card has none.
#[test]
fn the_grant_strip_says_the_card_in_one_line_and_opens_the_record() {
    let mut registry = crate::test_support::fixture_registry();
    let asker = running_agent(&mut registry);
    let write = GrantRequest::new(
        asker.clone(),
        mailbox(),
        Operation::Write(
            ExecutionRecord::new("op-1", "mail_send", "a@example.com").with_effect("subject", "Hi"),
        ),
    )
    .with_reason("the person asked for a reply");
    let heading = grant_paint(&write, AskShows::Asking)
        .heading
        .expect("a statement");
    let mut desk = GrantDesk::default();
    let id = desk.ask_grant(write.clone(), |_| {});
    let _ = desk.ask_grant(read_by(&asker), |_| {});

    let strip = desk.grant_strip_of(asker.session(), true).expect("a strip");
    assert_eq!(strip.id, id, "the oldest of the pane's cards");
    let more = Text::GrantStripMore.text().replace("{n}", "1");
    assert_eq!(
        strip.sentence,
        format!("{heading} · a@example.com · subject: Hi · {more}")
    );
    assert_eq!(
        strip.verbs,
        vec![
            NoticeVerb::GrantRecord,
            NoticeVerb::Grant(GrantVerb::Allow),
            NoticeVerb::Grant(GrantVerb::Deny),
            NoticeVerb::Grant(GrantVerb::AlwaysAllow),
        ]
    );
    let reason = Text::GrantCardReason
        .text()
        .replace("{agent}", "Claude Code")
        .replace("{reason}", "the person asked for a reply");
    assert_eq!(
        strip.record,
        vec!["a@example.com".to_owned(), "subject: Hi".to_owned(), reason]
    );
    assert!(
        desk.grant_strip_of(running_agent(&mut registry).session(), true)
            .is_none(),
        "a pane whose agent asked nothing wears no strip"
    );
}
