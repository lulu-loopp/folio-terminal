//! The grant door's pure tests (0.5.0 T-05-CARD): the card's rules as the owner's packet Q2 assumes
//! them, one answer per ask, the asker's going, the social rule and the frozen request.

use super::*;

fn session(n: u128) -> SessionId {
    SessionId::parse(&format!("{n:032x}")).expect("thirty-two hex digits")
}

/// Run `run` of child `child` of session `n`, its program and root established.
fn caller(n: u128, child: u32, run: u32) -> Requester {
    Requester::new(
        session(n),
        Incarnation::from_number(child),
        AgentEpoch::from_number(run),
    )
    .with_program(ProgramName::recognised("claude-code").expect("a family"))
    .with_root(ConfigRoot::resolved("C:/Users/someone/.claude").expect("a root"))
}

fn mailbox(generation: u64) -> Resource {
    Resource::new(
        ResourceId::new(ResourceKind::Mail, "6f1c").expect("an id"),
        Generation::new(generation),
        "Work mail",
    )
}

fn send(body: &str) -> Operation {
    Operation::Write(
        ExecutionRecord::new("op-1", "mail_send", "a@example.com")
            .with_effect("subject", "Hi")
            .with_effect("body", body),
    )
}

fn read_of(n: u128) -> GrantRequest {
    GrantRequest::new(caller(n, 1, 1), mailbox(1), Operation::Read)
}

/// **Several cards wait in the order they arrived, one shown at a time** (packet Q2).
#[test]
fn cards_wait_in_arrival_order_and_one_is_shown() {
    let mut asks = GrantAsks::new();
    assert!(asks.shown_ask().is_none(), "nothing asked, nothing shown");
    let first = asks.ask_grant(read_of(1));
    let second = asks.ask_grant(read_of(2));
    assert_ne!(
        first, second,
        "an ask is one object with an identity of its own"
    );
    let (shown, _, says) = asks.shown_ask().expect("the first is shown");
    assert_eq!((shown, says), (first, AskShows::Asking));
    assert!(asks.answer_grant(first, GrantChoice::Deny).is_ok());
    assert_eq!(asks.shown_ask().map(|(id, _, _)| id), Some(second));
}

/// RED (plant 2) — **`Escape` puts the card away, and it is not a Deny** (packet Q2): the ask keeps
/// waiting, the next card is shown, and the folded one is still answered by whatever the person
/// chooses later.
///
/// MUTATION: make `fold_grant_card` remove the ask (Escape counted as a Deny): the later Allow
/// finds nothing to answer.
#[test]
fn escape_folds_the_card_and_the_request_keeps_waiting() {
    let mut asks = GrantAsks::new();
    let first = asks.ask_grant(read_of(1));
    let second = asks.ask_grant(read_of(2));
    assert!(asks.fold_grant_card(first));
    assert_eq!(asks.pending_count(), 2, "a folded card is still a question");
    assert_eq!(
        asks.shown_ask().map(|(id, _, _)| id),
        Some(second),
        "the next card in arrival order is shown"
    );
    assert!(!asks.fold_grant_card(first), "folded once");
    assert!(asks.raise_folded());
    assert_eq!(asks.shown_ask().map(|(id, _, _)| id), Some(first));
    assert!(matches!(
        asks.answer_grant(first, GrantChoice::Allow),
        Ok(Answered::Allowed(_))
    ));
}

/// **One answer, once — answered in one window, gone in every other** (C5 finding 8): the card is
/// one object; the first answer takes it out of the queue and a second click finds nothing.
#[test]
fn an_answer_is_taken_once_wherever_it_is_clicked() {
    let mut asks = GrantAsks::new();
    let id = asks.ask_grant(read_of(1));
    let Ok(Answered::Allowed(consent)) = asks.answer_grant(id, GrantChoice::Allow) else {
        panic!("Allow is offered");
    };
    assert_eq!(consent.ask(), id);
    assert_eq!(
        asks.answer_grant(id, GrantChoice::AlwaysAllow).err(),
        Some(NotAnswered::NotAsked),
        "the second window's click answers nothing"
    );
    assert!(
        asks.shown_ask().is_none(),
        "and no window shows it any more"
    );
}

/// **The asker's going takes its cards away unanswered** (packet Q2; Q37): a session's end, its
/// child's replacement and its run's end each end exactly their own asks; each reads *No longer
/// asked* until retired, and an *Always allow* clicked on one records nothing.
#[test]
fn an_askers_going_leaves_its_cards_unanswered() {
    let mut asks = GrantAsks::new();
    let ended_run = asks.ask_grant(GrantRequest::new(
        caller(1, 1, 1),
        mailbox(1),
        Operation::Read,
    ));
    let other_run = asks.ask_grant(GrantRequest::new(
        caller(1, 1, 2),
        mailbox(1),
        Operation::Read,
    ));
    let other_pane = asks.ask_grant(read_of(2));

    let gone = asks.asker_gone(Gone::Run(
        session(1),
        Incarnation::from_number(1),
        AgentEpoch::from_number(1),
    ));
    assert_eq!(gone, vec![ended_run], "only that run's card");
    assert_eq!(
        asks.shown_ask().map(|(id, _, says)| (id, says)),
        Some((ended_run, AskShows::NoLongerAsked))
    );
    assert_eq!(
        asks.answer_grant(ended_run, GrantChoice::AlwaysAllow).err(),
        Some(NotAnswered::NoLongerAsked),
        "a card whose asker went records nothing"
    );
    assert!(asks.retire_ask(ended_run));

    assert_eq!(
        asks.asker_gone(Gone::Child(session(1), Incarnation::from_number(2))),
        Vec::<AskId>::new(),
        "another child of the same session asked nothing"
    );
    assert_eq!(
        asks.asker_gone(Gone::Child(session(1), Incarnation::from_number(1))),
        vec![other_run],
        "a replaced child takes every card it asked"
    );
    assert!(
        asks.fold_grant_card(other_run),
        "Escape retires a card no longer asked"
    );
    assert_eq!(asks.asker_gone(Gone::Session(session(2))), vec![other_pane]);
    assert!(!asks.withdraw_ask(other_pane), "already no longer asked");
}

/// **A card the asker withdraws** reads *No longer asked*, and a folded card whose asker goes is
/// taken away at once.
#[test]
fn a_withdrawn_card_is_no_longer_asked() {
    let mut asks = GrantAsks::new();
    let withdrawn = asks.ask_grant(read_of(1));
    let folded = asks.ask_grant(read_of(2));
    assert!(asks.withdraw_ask(withdrawn));
    assert_eq!(
        asks.answer_grant(withdrawn, GrantChoice::Allow).err(),
        Some(NotAnswered::NoLongerAsked)
    );
    assert!(asks.fold_grant_card(folded));
    assert_eq!(asks.asker_gone(Gone::Session(session(2))), vec![folded]);
    assert!(
        asks.request_of(folded).is_none(),
        "nobody was looking at it"
    );
    assert!(
        asks.request_of(withdrawn).is_some(),
        "shown until it is retired"
    );
}

/// RED (plant 3) — **a resource marked social is never always allowed** (Q35's social rule): its
/// card offers Allow and Deny only, an *Always allow* answered anyway is refused, and a grant row
/// keyed as it would be never stands for it.
///
/// MUTATION: drop the social arm of `GrantRequest::always_bar`: the card offers *Always allow* and
/// a row stands for the social write.
#[test]
fn a_social_resource_never_offers_always_allow() {
    let social = GrantRequest::new(caller(1, 1, 1), mailbox(1).marked_social(), send("hello"));
    assert_eq!(social.always_bar(), Some(AlwaysBar::Social));
    assert_eq!(
        social.grant_choices(),
        vec![GrantChoice::Allow, GrantChoice::Deny]
    );
    assert!(social.grant_key_of().is_none());
    let mut asks = GrantAsks::new();
    let id = asks.ask_grant(social.clone());
    assert_eq!(
        asks.answer_grant(id, GrantChoice::AlwaysAllow).err(),
        Some(NotAnswered::NotOffered)
    );
    assert_eq!(asks.pending_count(), 1, "a refused answer changes nothing");

    let plain = GrantRequest::new(caller(1, 1, 1), mailbox(1), send("hello"));
    let key = plain
        .grant_key_of()
        .expect("a plain write may be always allowed");
    assert!(plain.may_use_a_grant(&key, Generation::new(1)));
    assert!(
        !social.may_use_a_grant(&key, Generation::new(1)),
        "never-always comes before always-allow"
    );
}

/// **Every other bar on *Always allow***: an operation asked every time, a program not
/// recognised, a root not resolved.
#[test]
fn always_allow_needs_its_program_and_root_and_an_ordinary_operation() {
    let every_time = read_of(1).asked_every_time();
    assert_eq!(every_time.always_bar(), Some(AlwaysBar::EveryTime));
    let bare = Requester::new(
        session(1),
        Incarnation::from_number(1),
        AgentEpoch::from_number(1),
    );
    let no_program = GrantRequest::new(bare.clone(), mailbox(1), Operation::Read);
    assert_eq!(no_program.always_bar(), Some(AlwaysBar::ProgramUnknown));
    let no_root = GrantRequest::new(
        bare.with_program(ProgramName::recognised("codex").expect("a family")),
        mailbox(1),
        Operation::Read,
    );
    assert_eq!(no_root.always_bar(), Some(AlwaysBar::RootUnresolved));
    for request in [every_time, no_program, no_root] {
        assert!(!request.grant_choices().contains(&GrantChoice::AlwaysAllow));
    }
    assert!(ProgramName::recognised("").is_none());
    assert!(ConfigRoot::resolved("").is_none());
    assert!(ResourceId::new(ResourceKind::Tier, "").is_none());
    assert!(ResourceId::new(ResourceKind::Tier, "read\nother").is_none());
}

/// **An *Always allow* names its key and the generation it was given under**, and a row of
/// another generation stands for nothing (the note's §5: one account's consent is never another's).
#[test]
fn always_allow_records_its_key_and_generation() {
    let mut asks = GrantAsks::new();
    let request = GrantRequest::new(caller(1, 1, 1), mailbox(4), Operation::Read);
    let id = asks.ask_grant(request.clone());
    let Ok(Answered::AlwaysAllowed(_, record)) = asks.answer_grant(id, GrantChoice::AlwaysAllow)
    else {
        panic!("Always allow is offered");
    };
    assert_eq!(record.generation, Generation::new(4));
    assert_eq!(record.key.class, OperationClass::Read);
    assert_eq!(record.key.resource.to_string(), "mail:6f1c");
    assert!(request.may_use_a_grant(&record.key, Generation::new(4)));
    assert!(!request.may_use_a_grant(&record.key, Generation::new(3)));
    let renewed = GrantRequest::new(caller(1, 1, 1), mailbox(5), Operation::Read);
    assert!(
        !renewed.may_use_a_grant(&record.key, record.generation),
        "another mailbox signed into under the same id inherits nothing"
    );
}

/// **The frozen payload is compared where the call runs**: a consent is spent only on the request
/// its card asked — the same caller, resource, generation and execution record.
#[test]
fn a_consent_is_spent_only_on_the_request_it_answered() {
    let asked = GrantRequest::new(caller(1, 1, 1), mailbox(1), send("as shown"));
    let consent = |asks: &mut GrantAsks| {
        let id = asks.ask_grant(asked.clone());
        match asks.answer_grant(id, GrantChoice::Allow) {
            Ok(Answered::Allowed(consent)) => consent,
            other => panic!("{other:?}"),
        }
    };
    let mut asks = GrantAsks::new();
    assert_eq!(consent(&mut asks).spend_consent(&asked), Ok(()));
    let cases = [
        (
            GrantRequest::new(caller(1, 1, 1), mailbox(1), send("changed after the card")),
            SpendRefusal::PayloadChanged,
        ),
        (
            GrantRequest::new(caller(1, 2, 1), mailbox(1), send("as shown")),
            SpendRefusal::OtherCaller,
        ),
        (
            GrantRequest::new(caller(1, 1, 1), mailbox(2), send("as shown")),
            SpendRefusal::OtherGeneration,
        ),
        (
            GrantRequest::new(caller(1, 1, 1), mailbox(1), Operation::Read),
            SpendRefusal::OtherOperation,
        ),
    ];
    for (at, refusal) in cases {
        assert_eq!(
            consent(&mut asks).spend_consent(&at),
            Err(refusal),
            "{at:?}"
        );
    }
}

/// **Each pane shows its own agent's oldest card**, with how many more of its own wait behind it;
/// another pane's question neither shows there nor counts there.
#[test]
fn a_pane_shows_its_own_oldest_card_and_counts_its_own() {
    let mut asks = GrantAsks::new();
    let first = asks.ask_grant(read_of(1));
    let other_pane = asks.ask_grant(read_of(2));
    let second = asks.ask_grant(read_of(1));
    assert_eq!(
        asks.shown_ask_of(session(1)).map(|(id, _, _)| id),
        Some(first)
    );
    assert_eq!(
        asks.waiting_behind(session(1), first),
        1,
        "one more of its own"
    );
    assert_eq!(
        asks.shown_ask_of(session(2)).map(|(id, _, _)| id),
        Some(other_pane)
    );
    assert_eq!(asks.waiting_behind(session(2), other_pane), 0);
    assert!(asks.fold_grant_card(first));
    assert_eq!(
        asks.shown_ask_of(session(1)).map(|(id, _, _)| id),
        Some(second),
        "put away, the next of that pane's is shown"
    );
    assert_eq!(
        asks.waiting_behind(session(1), second),
        1,
        "the folded one still waits"
    );
    assert!(asks.shown_ask_of(session(3)).is_none());
}

/// **A card no longer asked whose pane has gone is retired**, since nothing can show it; one
/// whose pane stands stays until it is put away.
#[test]
fn a_card_no_longer_asked_with_no_pane_left_is_retired() {
    let mut asks = GrantAsks::new();
    let gone = asks.ask_grant(read_of(1));
    let standing = asks.ask_grant(read_of(2));
    let waiting = asks.ask_grant(read_of(3));
    let _ = asks.asker_gone(Gone::Session(session(1)));
    let _ = asks.asker_gone(Gone::Session(session(2)));
    assert_eq!(asks.retire_unseen(|seen| seen != session(1)), vec![gone]);
    assert!(asks.request_of(standing).is_some());
    assert!(
        asks.request_of(waiting).is_some(),
        "a waiting card is never retired here"
    );
}

/// **A question put away comes back in its own place** (the fix round's reopen): the oldest of a
/// pane's folded questions is raised alone, ahead of a newer one that is showing, and the rest
/// stay put away; another pane's are untouched.
#[test]
fn the_oldest_question_put_away_comes_back_in_its_place() {
    let mut asks = GrantAsks::new();
    let first = asks.ask_grant(read_of(1));
    let second = asks.ask_grant(read_of(1));
    let other_pane = asks.ask_grant(read_of(2));
    let newest = asks.ask_grant(read_of(1));
    assert!(asks.fold_grant_card(first));
    assert!(asks.fold_grant_card(second));
    assert!(asks.fold_grant_card(other_pane));
    assert_eq!(
        asks.folded_of(session(1)).map(|(id, _, count)| (id, count)),
        Some((first, 2))
    );
    assert_eq!(
        asks.shown_ask_of(session(1)).map(|(id, _, _)| id),
        Some(newest)
    );
    assert_eq!(asks.raise_oldest_folded_of(session(1)), Some(first));
    assert_eq!(
        asks.shown_ask_of(session(1)).map(|(id, _, _)| id),
        Some(first),
        "the raised one is older than the one showing, so it shows"
    );
    assert_eq!(
        asks.folded_of(session(1)).map(|(id, _, count)| (id, count)),
        Some((second, 1)),
        "the next stays put away"
    );
    assert_eq!(
        asks.folded_of(session(2)).map(|(id, _, _)| id),
        Some(other_pane)
    );
    assert_eq!(asks.raise_oldest_folded_of(session(3)), None);
}

/// **The process going ends every ask**: the waiting ones, folded or not, are answered in
/// arrival order; a card already no longer asked is not owed a second word.
#[test]
fn every_waiting_ask_ends_once_as_the_process_goes() {
    let mut asks = GrantAsks::new();
    let first = asks.ask_grant(read_of(1));
    let folded = asks.ask_grant(read_of(2));
    let gone = asks.ask_grant(read_of(3));
    let last = asks.ask_grant(read_of(1));
    assert!(asks.fold_grant_card(folded));
    assert_eq!(
        asks.end_asks_unless(|requester| requester.session != session(3)),
        vec![gone]
    );
    assert_eq!(asks.end_every_ask(), vec![first, folded, last]);
    assert_eq!(asks.pending_count(), 0);
    assert!(
        asks.shown_ask_of(session(3)).is_none(),
        "the queue is empty"
    );
    assert_eq!(asks.end_every_ask(), Vec::new());
}
