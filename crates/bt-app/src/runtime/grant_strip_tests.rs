//! **The grant strip, through the real frame** (0.5.0 T-05-CARD, the coordinator's ruling of
//! 2026-12-04: option A). A headless window holds one pane whose session runs an agent; the agent
//! asks through the desk's seam; the window settles its strips, composes a frame, and is pressed
//! and typed into as a hand would — the press router, the keyboard ladder and the notice band are
//! the product's own.

use bt_workbench::grant::{ExecutionRecord, GrantRequest, Operation, Requester};
use winit::dpi::PhysicalPosition;
use winit::keyboard::{Key, KeyCode, NamedKey};

use crate::grant_card::GrantVerb;
use crate::grant_card::grant_card_tests::{
    Heard, agent_in_session, landed_child, mailbox, read_by, road,
};
use crate::headless::{HeadlessFolio, key_down};
use crate::i18n::Text;
use crate::notice::{NoticeElement, NoticeVerb};
use crate::test_support::{leaf_saying, tab_holding};
use crate::{NoticeHost, SeatId};

/// A window of one pane whose session's child is a running agent, and that agent as the grant
/// door names it.
fn window_with_an_agent(tag: &str) -> (HeadlessFolio, SeatId, Requester) {
    let mut folio = HeadlessFolio::with_tabs(tag, vec![tab_holding(leaf_saying("代理 agent"))], 0);
    let seat = folio.runtime().seats.identity();
    let session = folio.runtime().focused_pane().expect("the pane").identity;
    let asker = agent_in_session(&mut folio.app.session_registry, session);
    (folio, seat, asker)
}

/// The window's turn for its strips, then a frame composed and presented — what the window's
/// own loop does after an ask arrives.
fn settle_strips_and_draw(folio: &mut HeadlessFolio) {
    folio
        .runtime()
        .settle_pane_notices()
        .expect("the strips settle");
    folio.draw();
}

/// The strip the pane wears, as the last frame laid it out: its sentence and its verbs' boxes.
fn strip_on(folio: &HeadlessFolio, seat: SeatId) -> Option<&crate::NoticeStrip> {
    folio.window.notice_layouts.get(&NoticeHost::Seat(seat))
}

/// The middle of the box `element` was drawn in on the pane's strip.
fn middle_of(folio: &HeadlessFolio, seat: SeatId, element: NoticeElement) -> PhysicalPosition<f64> {
    let strip = strip_on(folio, seat).expect("the pane wears a strip");
    let rect = match element {
        NoticeElement::Verb(verb) => {
            strip
                .bar
                .verbs
                .iter()
                .find(|(drawn, _)| *drawn == verb)
                .unwrap_or_else(|| panic!("{verb:?} is drawn on {:?}", strip.bar.verbs))
                .1
        }
        NoticeElement::Close => strip.bar.close.expect("the strip's ×"),
        NoticeElement::Body => strip.bar.text,
    };
    PhysicalPosition::new(
        f64::from((rect[0] + rect[2]) / 2.0),
        f64::from((rect[1] + rect[3]) / 2.0),
    )
}

/// A hand's click: down and up at one point.
fn click_once_at(folio: &mut HeadlessFolio, at: PhysicalPosition<f64>) {
    folio.press(at);
    folio.release(at);
}

/// One key, through the window's whole ladder.
fn type_into_window(folio: &mut HeadlessFolio, key: Key, code: KeyCode, text: Option<&str>) {
    folio
        .runtime()
        .keyboard_input(&key_down(key, code, text), false)
        .expect("a headless key is answered");
}

/// RED — **a press on Allow answers the card once**: the agent hears *allowed*, the strip is gone
/// from the pane, and a second press where Allow stood answers nothing.
#[test]
fn a_press_on_the_strips_allow_answers_the_card_once() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-allow");
    let heard = Heard::default();
    let _ = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    settle_strips_and_draw(&mut folio);
    let statement = Text::GrantCardAsksRead
        .text()
        .replace("{agent}", "Claude Code")
        .replace("{resource}", "Work mail");
    assert_eq!(
        strip_on(&folio, seat).map(|strip| strip.say.as_str()),
        Some(statement.as_str()),
        "the pane wears the card's statement"
    );
    assert!(
        folio.runtime().seats.seat_wears_notice(seat),
        "and the band takes its row from the body"
    );

    let allow = middle_of(
        &folio,
        seat,
        NoticeElement::Verb(NoticeVerb::Grant(GrantVerb::Allow)),
    );
    click_once_at(&mut folio, allow);
    assert_eq!(*heard.borrow(), vec!["allowed"]);
    settle_strips_and_draw(&mut folio);
    assert!(
        strip_on(&folio, seat).is_none(),
        "answered, the strip is gone"
    );
    assert!(!folio.runtime().seats.seat_wears_notice(seat));

    click_once_at(&mut folio, allow);
    assert_eq!(*heard.borrow(), vec!["allowed"], "the agent heard once");
}

/// RED (plant 5) — **the strip has no default button**: `Enter` typed while it is up answers
/// nothing, the strip stays, and the key goes on to the shell as if the strip were not there.
///
/// MUTATION: answer the strip's first offered answer from the keyboard's `Enter` (a default
/// button): the agent hears *allowed*.
#[test]
fn enter_answers_nothing_on_the_strip_and_reaches_the_shell() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-enter");
    let heard = Heard::default();
    let id = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    settle_strips_and_draw(&mut folio);
    folio.runtime().pending_keyboard_at = None;

    type_into_window(
        &mut folio,
        Key::Named(NamedKey::Enter),
        KeyCode::Enter,
        Some("\r"),
    );
    settle_strips_and_draw(&mut folio);
    assert!(heard.borrow().is_empty(), "Enter answers no grant");
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(id),
        "the strip is still up"
    );
    assert!(
        folio.runtime().pending_keyboard_at.is_some(),
        "the key reached the shell"
    );
}

/// RED (plant 6) — **the strip never holds the keyboard**: a letter typed while it is up reaches
/// the shell and answers nothing — the only key the strip answers is `Escape`.
///
/// MUTATION: let the Esc rung swallow every key while the focused pane wears a grant strip: the
/// letter never reaches the shell.
#[test]
fn the_strip_leaves_the_keyboard_to_the_shell() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-keys");
    let heard = Heard::default();
    let _ = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    settle_strips_and_draw(&mut folio);
    folio.runtime().pending_keyboard_at = None;

    type_into_window(
        &mut folio,
        Key::Character("y".into()),
        KeyCode::KeyY,
        Some("y"),
    );
    assert!(
        folio.runtime().pending_keyboard_at.is_some(),
        "the letter reached the shell"
    );
    assert!(heard.borrow().is_empty(), "and answered nothing");
    assert!(folio.window.grant_strips.contains_key(&seat));
}

/// RED — **`Escape` puts the strip away and the agent is told nothing**: the card is folded, not
/// denied — its asker hears nothing and the question keeps waiting.
#[test]
fn escape_puts_the_strip_away_and_the_agent_hears_nothing() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-escape");
    let heard = Heard::default();
    let _ = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    settle_strips_and_draw(&mut folio);
    assert!(strip_on(&folio, seat).is_some());

    type_into_window(
        &mut folio,
        Key::Named(NamedKey::Escape),
        KeyCode::Escape,
        None,
    );
    settle_strips_and_draw(&mut folio);
    assert!(heard.borrow().is_empty(), "the agent is told nothing");
    assert!(strip_on(&folio, seat).is_none(), "the strip is put away");
    assert_eq!(
        folio.app.grant_desk.pending_grants(),
        1,
        "and the question keeps waiting"
    );
}

/// RED — **two cards queue**: the pane shows the older one with *1 more*; answered, the newer one
/// takes the row with no count.
#[test]
fn two_cards_queue_on_one_strip_with_n_more() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-queue");
    let heard = Heard::default();
    let first = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    let second = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    settle_strips_and_draw(&mut folio);
    let more = Text::GrantStripMore.text().replace("{n}", "1");
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(first)
    );
    assert!(
        strip_on(&folio, seat).is_some_and(|strip| strip.say.ends_with(&more)),
        "{:?}",
        strip_on(&folio, seat).map(|strip| &strip.say)
    );

    let deny = middle_of(
        &folio,
        seat,
        NoticeElement::Verb(NoticeVerb::Grant(GrantVerb::Deny)),
    );
    click_once_at(&mut folio, deny);
    settle_strips_and_draw(&mut folio);
    assert_eq!(*heard.borrow(), vec!["denied"]);
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(second),
        "the next card takes the row"
    );
    assert!(strip_on(&folio, seat).is_some_and(|strip| !strip.say.contains(&more)));
}

/// RED — **the gone requester's strip reads No longer asked**: its child replaced, the strip says
/// so, offers no answer, its agent heard so once, and its `×` takes it down.
#[test]
fn a_gone_requesters_strip_reads_no_longer_asked() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-gone");
    let heard = Heard::default();
    let _ = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard));
    settle_strips_and_draw(&mut folio);
    let _ = landed_child(&mut folio.app.session_registry, asker.session());
    folio.app.settle_grant_cards();
    settle_strips_and_draw(&mut folio);

    let strip = strip_on(&folio, seat).expect("the strip stays to say so");
    assert!(
        strip.say.ends_with(Text::GrantCardNoLongerAsked.text()),
        "{}",
        strip.say
    );
    assert!(
        strip.bar.verbs.is_empty(),
        "a card no longer asked offers no answer"
    );
    assert_eq!(*heard.borrow(), vec!["no longer asked"]);

    let close = middle_of(&folio, seat, NoticeElement::Close);
    click_once_at(&mut folio, close);
    settle_strips_and_draw(&mut folio);
    assert!(strip_on(&folio, seat).is_none(), "its × takes it down");
    assert_eq!(*heard.borrow(), vec!["no longer asked"], "heard once");
}

/// RED — **a write's record is one line on the strip and the `⌄` opens it**: a panel under the
/// strip lists the target, each argument by name and the agent's reason; the `⌄` again puts it
/// back. A press on the panel answers nothing.
#[test]
fn the_strips_chevron_opens_the_writes_record() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-record");
    let heard = Heard::default();
    let write = GrantRequest::new(
        asker.clone(),
        mailbox(),
        Operation::Write(
            ExecutionRecord::new("op-1", "mail_send", "a@example.com").with_effect("subject", "Hi"),
        ),
    )
    .with_reason("the person asked for a reply");
    let _ = folio.app.grant_desk.ask_grant(write, road(&heard));
    settle_strips_and_draw(&mut folio);
    assert!(
        strip_on(&folio, seat)
            .is_some_and(|strip| strip.say.contains("a@example.com · subject: Hi")),
        "the record, collapsed to one line"
    );
    assert!(strip_on(&folio, seat).is_some_and(|strip| strip.bar.record.is_none()));

    let chevron = middle_of(&folio, seat, NoticeElement::Verb(NoticeVerb::GrantRecord));
    click_once_at(&mut folio, chevron);
    settle_strips_and_draw(&mut folio);
    let record = strip_on(&folio, seat)
        .and_then(|strip| strip.bar.record.clone())
        .expect("the record is open");
    let lines: Vec<&str> = record.lines.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(lines[..2], ["a@example.com", "subject: Hi"]);
    assert!(lines[2].contains("the person asked for a reply"));

    let on_the_panel = PhysicalPosition::new(
        f64::from((record.frame[0] + record.frame[2]) / 2.0),
        f64::from((record.frame[1] + record.frame[3]) / 2.0),
    );
    folio.runtime().pending_keyboard_at = None;
    click_once_at(&mut folio, on_the_panel);
    assert!(heard.borrow().is_empty(), "the panel answers nothing");

    click_once_at(&mut folio, chevron);
    settle_strips_and_draw(&mut folio);
    assert!(
        strip_on(&folio, seat).is_some_and(|strip| strip.bar.record.is_none()),
        "the ⌄ again puts it back"
    );
}
