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
use crate::window_seam::Glass as _;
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
    assert!(
        folio
            .window
            .grant_strips
            .get(&seat)
            .is_some_and(|strip| strip.put_away),
        "the question is put away: the pane only says the agent waits"
    );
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

/// The words of the strip a read with a reason wears, and the widths its verbs are measured at,
/// in `lang`, against the window's own font.
fn read_strip_in(
    folio: &mut HeadlessFolio,
    lang: crate::i18n::Lang,
) -> (String, Vec<NoticeVerb>, Vec<f32>) {
    let sentence = Text::GrantCardAsksRead
        .in_lang(lang)
        .replace("{agent}", "Claude Code")
        .replace("{resource}", "Work mail");
    let verbs = vec![
        NoticeVerb::GrantRecord,
        NoticeVerb::Grant(GrantVerb::Allow),
        NoticeVerb::Grant(GrantVerb::Deny),
        NoticeVerb::Grant(GrantVerb::AlwaysAllow),
    ];
    let font = crate::notice::FONT_LOGICAL_PX;
    let widths = verbs
        .iter()
        .map(|verb| {
            let word = match verb {
                NoticeVerb::Grant(GrantVerb::Allow) => Text::GrantCardAllow.in_lang(lang),
                NoticeVerb::Grant(GrantVerb::Deny) => Text::GrantCardDeny.in_lang(lang),
                NoticeVerb::Grant(GrantVerb::AlwaysAllow) => {
                    Text::GrantCardAlwaysAllow.in_lang(lang)
                }
                _ => return crate::notice::tool_verb_width(1.0),
            };
            folio
                .window
                .renderer
                .measure_chrome_text(&mut folio.app.gpu, word, font)
        })
        .collect();
    (sentence, verbs, widths)
}

/// RED (the fix round of 2026-12-04, Codex P2 narrow panes) — **a narrow pane drops *Always
/// allow* first, then *Allow* and *Deny* together, and keeps the request and its `⌄`**, in
/// English and in Chinese, measured against the window's own font.
///
/// The strip is laid out at every width from a wide pane down to one that holds nothing but the
/// `⌄`. At every width the sentence keeps at least its floor while any answer is on the row; the
/// two answers are never split; what is not on the row is what the layout says it dropped; and
/// each threshold is tight — one pixel wider and the verb it dropped would have fitted beside the
/// floor.
///
/// MUTATIONS: lay a grant strip out leftmost-first (the house's order) — the `⌄` goes first and
/// the sentence with it; rank *Allow* and *Deny* apart — the row offers *Allow* alone.
#[test]
fn a_narrow_pane_drops_always_allow_first_and_keeps_the_request() {
    let (mut folio, _, _) = window_with_an_agent("grant-strip-narrow");
    let floor = 120.0;
    for lang in [crate::i18n::Lang::English, crate::i18n::Lang::Chinese] {
        let (sentence, verbs, widths) = read_strip_in(&mut folio, lang);
        let say = crate::notice::NoticeSay::grant(&sentence, &verbs, true, true);
        let mut seen = Vec::new();
        let mut last: Option<(Vec<NoticeVerb>, f32)> = None;
        for width in (100..=900).rev() {
            let strip = [0.0, 0.0, width as f32, 30.0];
            let bar = crate::notice::lay_out(strip, say, &widths, 1.0);
            let on_row: Vec<NoticeVerb> = bar.verbs.iter().map(|(verb, _)| *verb).collect();
            let text = bar.text[2] - bar.text[0];
            let allow = on_row.contains(&NoticeVerb::Grant(GrantVerb::Allow));
            let deny = on_row.contains(&NoticeVerb::Grant(GrantVerb::Deny));
            assert_eq!(allow, deny, "{lang:?} at {width}: {on_row:?}");
            if allow {
                assert!(
                    text >= floor,
                    "{lang:?} at {width}: the request keeps {text}"
                );
            }
            let mut all: Vec<NoticeVerb> = on_row.clone();
            all.extend(bar.dropped.iter().copied());
            all.sort_by_key(|verb| verbs.iter().position(|given| given == verb));
            assert_eq!(all, verbs, "{lang:?} at {width}: dropped is the rest");
            if let Some((wider, wider_text)) = &last
                && *wider != on_row
            {
                // The verb that went at this width would not have fitted beside the floor here.
                let gone: Vec<NoticeVerb> = wider
                    .iter()
                    .filter(|verb| !on_row.contains(verb))
                    .copied()
                    .collect();
                if on_row.contains(&NoticeVerb::GrantRecord) {
                    let gone_width: f32 = gone
                        .iter()
                        .map(|verb| {
                            let at = verbs.iter().position(|given| given == verb).unwrap_or(0);
                            (widths[at] + 14.0).round() + 8.0
                        })
                        .sum();
                    assert!(
                        text - gone_width < floor,
                        "{lang:?} at {width}: {gone:?} would have fitted ({text} − {gone_width})"
                    );
                    assert!(*wider_text >= floor, "{lang:?}: tight above {width}");
                }
                seen.push(on_row.clone());
            }
            last = Some((on_row, text));
        }
        assert_eq!(
            seen,
            vec![
                vec![
                    NoticeVerb::GrantRecord,
                    NoticeVerb::Grant(GrantVerb::Allow),
                    NoticeVerb::Grant(GrantVerb::Deny),
                ],
                vec![NoticeVerb::GrantRecord],
            ],
            "{lang:?}: Always allow first, then Allow and Deny together; the ⌄ stays"
        );
    }
}

/// RED (the fix round of 2026-12-04, Codex P2 narrow panes) — **a pane too narrow for its answers
/// offers them under its `⌄`**: the row keeps the request and the `⌄`, the panel the `⌄` opens
/// holds the record and, in its foot, every answer the row dropped, and a press there answers the
/// card once.
///
/// MUTATION: leave `NoticeRecord::verbs` out of `notice::hit` — the press on the foot's *Allow*
/// is the panel's body and answers nothing.
#[test]
fn a_pane_too_narrow_for_its_answers_offers_them_under_its_chevron() {
    // Five panes side by side in the window's 1200 pixels: each is under 240 wide.
    let mut folio = HeadlessFolio::with_tabs(
        "grant-strip-narrow-pane",
        vec![crate::test_support::cross_tab(
            1,
            &["一", "二", "三", "四", "五"],
        )],
        0,
    );
    let seat = folio.runtime().focused_leaf;
    let session = folio.runtime().focused_pane().expect("the pane").identity;
    let asker = agent_in_session(&mut folio.app.session_registry, session);
    let heard = Heard::default();
    let _ = folio.app.grant_desk.ask_grant(
        read_by(&asker).with_reason("to file the invoice"),
        road(&heard),
    );
    settle_strips_and_draw(&mut folio);
    let strip = strip_on(&folio, seat).expect("the strip").clone();
    assert!(
        !strip.say.is_empty(),
        "the request stays on the row: {:?}",
        strip.bar
    );
    assert!(
        strip
            .bar
            .dropped
            .contains(&NoticeVerb::Grant(GrantVerb::AlwaysAllow)),
        "{:?}",
        strip.bar
    );
    let chevron = middle_of(&folio, seat, NoticeElement::Verb(NoticeVerb::GrantRecord));
    click_once_at(&mut folio, chevron);
    settle_strips_and_draw(&mut folio);
    let record = strip_on(&folio, seat)
        .and_then(|strip| strip.bar.record.clone())
        .expect("the record is open");
    let foot: Vec<NoticeVerb> = record.verbs.iter().map(|(verb, _)| *verb).collect();
    assert_eq!(
        foot, strip.bar.dropped,
        "every answer the row dropped stands in the foot"
    );
    let allow = record
        .verbs
        .iter()
        .find(|(verb, _)| *verb == NoticeVerb::Grant(GrantVerb::Allow))
        .map(|(_, rect)| *rect)
        .expect("Allow stands in the foot");
    click_once_at(
        &mut folio,
        PhysicalPosition::new(
            f64::from((allow[0] + allow[2]) / 2.0),
            f64::from((allow[1] + allow[3]) / 2.0),
        ),
    );
    assert_eq!(*heard.borrow(), vec!["allowed"], "answered once");
}

/// A write whose record is longer than any panel: a value of `words` words, a value of two lines
/// of its own, and `fields` more arguments.
fn a_long_write(asker: &Requester, words: usize, fields: usize) -> GrantRequest {
    let long: Vec<String> = (0..words).map(|at| format!("word{at}")).collect();
    let mut record = ExecutionRecord::new("op-long", "mail_send", "a@example.com")
        .with_effect("body", &long.join(" "))
        .with_effect("lines", &format!("first line{}second line", char::from(10)));
    for at in 0..fields {
        record = record.with_effect(&format!("field{at}"), &format!("value{at}"));
    }
    GrantRequest::new(asker.clone(), mailbox(), Operation::Write(record))
        .with_reason("the person asked")
}

/// RED (the fix round of 2026-12-04, Codex P1 3) — **the record is given whole: wrapped, kept to
/// its own lines, and paged**, never cut to the lines that fit nor each value to one line.
///
/// A write with a 400-word value, a value of two lines and forty more arguments. The panel shows
/// at most `RECORD_PAGE_LINES` lines a page, says `1 / n`, and pages on and back with its foot's
/// chevrons, never past either end. Read page by page, the lines hold every word of the long value
/// in order, the two lines as two lines, every argument, and the agent's reason — and no line is
/// wider than the panel's text.
///
/// MUTATIONS: lay the panel out from the entries as given (no `wrap_record`) — the long value is
/// one line, clipped; drop the pager (`per_page` = what fits, `pages` = 1) — the arguments past
/// the first page are never shown.
#[test]
fn a_long_record_is_wrapped_and_paged_whole() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-long-record");
    let heard = Heard::default();
    let _ = folio
        .app
        .grant_desk
        .ask_grant(a_long_write(&asker, 400, 40), road(&heard));
    settle_strips_and_draw(&mut folio);
    let chevron = middle_of(&folio, seat, NoticeElement::Verb(NoticeVerb::GrantRecord));
    click_once_at(&mut folio, chevron);
    settle_strips_and_draw(&mut folio);

    let record_now = |folio: &HeadlessFolio| {
        strip_on(folio, seat)
            .and_then(|strip| strip.bar.record.clone())
            .expect("the record is open")
    };
    let pager = |folio: &HeadlessFolio, verb: NoticeVerb| {
        let rect = record_now(folio)
            .verbs
            .iter()
            .find(|(drawn, _)| *drawn == verb)
            .map(|(_, rect)| *rect)
            .expect("the pager is in the foot");
        PhysicalPosition::new(
            f64::from((rect[0] + rect[2]) / 2.0),
            f64::from((rect[1] + rect[3]) / 2.0),
        )
    };
    let first = record_now(&folio);
    assert!(first.pages > 1, "a page away: {first:?}");
    assert!(first.lines.len() <= crate::notice::RECORD_PAGE_LINES);
    assert_eq!(
        first.page_label.as_ref().map(|(_, label)| label.clone()),
        Some(format!("1 / {}", first.pages))
    );
    let mut lines: Vec<String> = Vec::new();
    for page in 0..first.pages {
        let record = record_now(&folio);
        assert_eq!(record.page, page);
        let font = crate::notice::FONT_LOGICAL_PX;
        for (rect, text) in &record.lines {
            let drawn = folio
                .window
                .renderer
                .measure_chrome_text(&mut folio.app.gpu, text, font);
            assert!(
                drawn <= rect[2] - rect[0] + 1.0,
                "page {page}: {text:?} is {drawn} wide in {}",
                rect[2] - rect[0]
            );
        }
        lines.extend(record.lines.iter().map(|(_, text)| text.clone()));
        let later = pager(&folio, NoticeVerb::RecordLater);
        click_once_at(&mut folio, later);
        settle_strips_and_draw(&mut folio);
    }
    assert_eq!(
        record_now(&folio).page,
        first.pages - 1,
        "never past the last page"
    );
    let earlier = pager(&folio, NoticeVerb::RecordEarlier);
    for _ in 0..first.pages + 1 {
        click_once_at(&mut folio, earlier);
        settle_strips_and_draw(&mut folio);
    }
    assert_eq!(record_now(&folio).page, 0, "nor before the first");

    let words: Vec<&str> = lines.iter().flat_map(|line| line.split(' ')).collect();
    let body_at = words
        .iter()
        .position(|word| *word == "word0")
        .expect("the long value is there");
    let expected: Vec<String> = (0..400).map(|at| format!("word{at}")).collect();
    assert_eq!(
        words[body_at..body_at + 400].to_vec(),
        expected.iter().map(String::as_str).collect::<Vec<_>>(),
        "every word of the long value, in order"
    );
    assert!(lines.contains(&"lines: first line".to_owned()), "{lines:?}");
    assert!(lines.contains(&"second line".to_owned()), "{lines:?}");
    for at in 0..40 {
        assert!(
            lines.contains(&format!("field{at}: value{at}")),
            "field{at}: {lines:?}"
        );
    }
    assert!(
        lines
            .last()
            .is_some_and(|line| line.contains("the person asked")),
        "the reason closes the record: {lines:?}"
    );
    assert!(heard.borrow().is_empty(), "paging answers nothing");
}

/// RED (the fix round of 2026-12-04, Codex P2 reopen) — **a question put away comes back by the
/// strip's *Show*, in its place, and the agent hears nothing; the next `Escape` is the shell's.**
///
/// Two questions; `Escape` puts the first away and the second takes the row; `Escape` again puts
/// the second away and the pane wears the strip that says the agent is waiting, with *1 more*,
/// *Show* and no `×`. A third `Escape` reaches the shell and changes nothing. *Show* brings the
/// oldest back first; answered, the one still put away is a press of *Show* away again.
///
/// MUTATIONS: show nothing for a session whose questions are all put away (drop the `folded_of`
/// arm in `GrantDesk::grant_strip_of`) — the questions are unreachable; let the reminder strip
/// count for the Esc rung (drop `!strip.put_away` in `focused_pane_wears_notice`) — the third
/// `Escape` never reaches the shell; raise the newest folded question (`rev()` in
/// `raise_oldest_folded_of`) — *Show* brings the second back first.
#[test]
fn a_question_put_away_comes_back_by_show_and_escape_goes_on_to_the_shell() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-reopen");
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
    let escape = |folio: &mut HeadlessFolio| {
        type_into_window(folio, Key::Named(NamedKey::Escape), KeyCode::Escape, None);
        settle_strips_and_draw(folio);
    };
    escape(&mut folio);
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(second)
    );
    escape(&mut folio);
    let waiting = Text::GrantStripWaiting
        .text()
        .replace("{agent}", "Claude Code");
    let more = Text::GrantStripMore.text().replace("{n}", "1");
    let strip = strip_on(&folio, seat).expect("the pane says the agent waits");
    assert_eq!(strip.say, format!("{waiting} · {more}"));
    assert_eq!(
        strip
            .bar
            .verbs
            .iter()
            .map(|(verb, _)| *verb)
            .collect::<Vec<_>>(),
        vec![NoticeVerb::GrantReopen]
    );
    assert!(strip.bar.close.is_none(), "nothing left to put away");
    assert!(heard.borrow().is_empty(), "the agent heard nothing");

    folio.runtime().pending_keyboard_at = None;
    escape(&mut folio);
    assert!(
        folio.runtime().pending_keyboard_at.is_some(),
        "the third Escape reached the shell"
    );
    assert_eq!(folio.app.grant_desk.pending_grants(), 2);

    let show = middle_of(&folio, seat, NoticeElement::Verb(NoticeVerb::GrantReopen));
    click_once_at(&mut folio, show);
    settle_strips_and_draw(&mut folio);
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(first),
        "the oldest comes back first"
    );
    assert!(heard.borrow().is_empty(), "and its asker hears nothing");
    let allow = middle_of(
        &folio,
        seat,
        NoticeElement::Verb(NoticeVerb::Grant(GrantVerb::Allow)),
    );
    click_once_at(&mut folio, allow);
    settle_strips_and_draw(&mut folio);
    assert_eq!(*heard.borrow(), vec!["allowed"]);
    assert_eq!(
        strip_on(&folio, seat).map(|strip| strip.say.clone()),
        Some(waiting),
        "the one still put away, no count"
    );
    let show = middle_of(&folio, seat, NoticeElement::Verb(NoticeVerb::GrantReopen));
    click_once_at(&mut folio, show);
    settle_strips_and_draw(&mut folio);
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(second)
    );
}

/// RED (the fix round of 2026-12-04, Codex P2 evidence) — **a press that arrives after its asker
/// was replaced answers nothing**, not even the new child's question: the strip the hand pressed
/// still showed the old card, the press settles the asks first, the old asker hears *no longer
/// asked* once, and the new child's question waits for its own answer.
///
/// MUTATION: answer before settling in `GrantDesk::press_grant_verb` (move `settle_gone` after
/// the answer) — the replaced child's card is answered *allowed*.
#[test]
fn a_late_press_after_its_asker_was_replaced_answers_nothing() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-late-press");
    let heard_old = Heard::default();
    let heard_new = Heard::default();
    let old = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), road(&heard_old));
    settle_strips_and_draw(&mut folio);
    let allow = middle_of(
        &folio,
        seat,
        NoticeElement::Verb(NoticeVerb::Grant(GrantVerb::Allow)),
    );

    let successor = agent_in_session(&mut folio.app.session_registry, asker.session());
    let new = folio
        .app
        .grant_desk
        .ask_grant(read_by(&successor), road(&heard_new));
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(old),
        "the window has not settled since"
    );
    click_once_at(&mut folio, allow);
    assert_eq!(*heard_old.borrow(), vec!["no longer asked"]);
    assert!(
        heard_new.borrow().is_empty(),
        "the new question is not answered"
    );
    settle_strips_and_draw(&mut folio);
    assert_eq!(folio.app.grant_desk.pending_grants(), 1);
    let close = middle_of(&folio, seat, NoticeElement::Close);
    click_once_at(&mut folio, close);
    settle_strips_and_draw(&mut folio);
    assert_eq!(
        folio.window.grant_strips.get(&seat).map(|strip| strip.id),
        Some(new)
    );
}

/// What each asker heard, by the name the test gave its ask, in the order heard.
type HeardBy = std::rc::Rc<std::cell::RefCell<Vec<(&'static str, &'static str)>>>;

/// An asker's road that writes down which ask heard what.
fn named_road(
    heard: &HeardBy,
    ask: &'static str,
) -> impl FnOnce(crate::grant_card::GrantReply) + 'static {
    let heard = std::rc::Rc::clone(heard);
    move |reply| {
        let said = match reply {
            crate::grant_card::GrantReply::Allowed(_) => "allowed",
            crate::grant_card::GrantReply::Denied(_) => "denied",
            crate::grant_card::GrantReply::AlwaysAllowed(..) => "always allowed",
            crate::grant_card::GrantReply::NoLongerAsked(_) => "no longer asked",
        };
        heard.borrow_mut().push((ask, said));
    }
}

/// RED (the fix round of 2026-12-04, Codex P2 shutdown) — **the process's end answers every
/// question still waiting *no longer asked*, once, in the order they were asked** — a shown one
/// and one put away alike — at the start of the end's one seam (`App::finish`), before anything
/// is taken down; a second pass through the seam says nothing more.
///
/// MUTATION: drop `end_every_grant_card` from `App::finish` — the askers are never answered.
#[test]
fn the_end_of_the_process_answers_every_waiting_question_once() {
    let (mut folio, _, asker) = window_with_an_agent("grant-strip-final-exit");
    let heard = HeardBy::default();
    let first = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), named_road(&heard, "first"));
    let _ = folio
        .app
        .grant_desk
        .ask_grant(read_by(&asker), named_road(&heard, "second"));
    settle_strips_and_draw(&mut folio);
    assert!(folio.app.press_grant_card(first, GrantVerb::PutAway));
    folio.app.finish();
    assert_eq!(
        *heard.borrow(),
        vec![("first", "no longer asked"), ("second", "no longer asked")]
    );
    assert_eq!(folio.app.grant_desk.pending_grants(), 0);
    folio.app.finish();
    assert_eq!(heard.borrow().len(), 2, "once each");
}

/// Two headless windows: the first holds a pane running an agent, the second a pane of its own.
fn two_windows_one_agent(tag: &str) -> (crate::headless::HeadlessApplication, SeatId, Requester) {
    let (folio, seat, asker) = window_with_an_agent(tag);
    let second = crate::headless::headless_window(
        &folio.app,
        crate::headless::HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![crate::test_support::cross_tab(2, &["二 two"])],
        0,
    );
    let mut application = crate::headless::HeadlessApplication::of(folio);
    application
        .folio
        .windows
        .insert(winit::window::WindowId::from(2), second);
    let _ = application.event_loop.ledger.take();
    (application, seat, asker)
}

/// RED (the fix round of 2026-12-04, Codex P2 shutdown) — **a window that closes answers its
/// agents' questions *no longer asked*, once, as it lets go** — not at a later turn, and not
/// again at the process's end.
///
/// MUTATION: drop `settle_grant_cards` from `Runtime::let_go_of_this_window` — the asker hears
/// nothing when its window closes.
#[test]
fn a_window_that_closes_answers_its_agents_questions_once() {
    let (mut application, _, asker) = two_windows_one_agent("grant-strip-window-close");
    let heard = HeardBy::default();
    let _ = application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .grant_desk
        .ask_grant(read_by(&asker), named_road(&heard, "asked"));
    application
        .folio
        .close(winit::window::WindowId::from(1))
        .expect("the window closes");
    assert_eq!(
        *heard.borrow(),
        vec![("asked", "no longer asked")],
        "heard as the window let go"
    );
    application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .finish();
    assert_eq!(heard.borrow().len(), 1, "once");
}

/// RED (the fix round of 2026-12-04, Codex P2 shutdown and multiwindow) — **a pane moved to
/// another window keeps its question**: its tab moves out and the window it left closes; the
/// agent is still the running one, so it hears nothing, and the window it moved to wears its
/// strip. At the process's end it hears *no longer asked*, once.
///
/// MUTATION: end every question of a window that closes (`end_every_grant_ask` in
/// `let_go_of_this_window` in place of `settle_grant_cards`) — the moved agent is told its
/// question went when it did not.
#[test]
fn a_pane_moved_out_of_a_closing_window_keeps_its_question() {
    let (mut application, _, asker) = two_windows_one_agent("grant-strip-moved");
    let heard = HeardBy::default();
    let _ = application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .grant_desk
        .ask_grant(read_by(&asker), named_road(&heard, "asked"));
    let tab = application
        .folio
        .windows
        .get_mut(winit::window::WindowId::from(1))
        .map(|window| window.tabs[0].id)
        .expect("window 1 holds the agent's tab");
    let moved = application
        .folio
        .transfer_tab(tab, winit::window::WindowId::from(2))
        .expect("the move is answered");
    assert!(
        matches!(moved, crate::TransferOutcome::Moved(_)),
        "the tab moved"
    );
    assert!(
        application
            .event_loop
            .ledger
            .take()
            .iter()
            .any(|effect| matches!(
                effect,
                crate::headless::WindowEffect::Noted(line)
                    if line.starts_with("Folio: window closed")
            )),
        "the window it left closed"
    );
    assert!(heard.borrow().is_empty(), "the agent is still asking");

    let mut destination = application
        .folio
        .runtime(winit::window::WindowId::from(2))
        .expect("the window it moved to");
    let index = destination
        .window
        .tabs
        .iter()
        .position(|held| held.id == tab)
        .expect("the tab arrived");
    destination
        .activate_tab(index, true)
        .expect("the moved tab in front");
    destination
        .settle_pane_notices()
        .expect("the strips settle");
    assert!(
        destination
            .window
            .grant_strips
            .values()
            .any(|strip| !strip.put_away),
        "the window it moved to wears the question"
    );
    application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .finish();
    assert_eq!(*heard.borrow(), vec![("asked", "no longer asked")]);
}

/// RED (plant P8; the rework of ticket 25 after Codex's review, P1-3 and P1-4) — **a proposal's
/// card offers *Allow* only while its own picture is drawn**: its record opens as the strip rises;
/// with no picture decoded for it — or only another call's of the same digest — the strip and the
/// record's foot offer no *Allow*; with its own picture drawn under the record, they do; the
/// record put back, the picture is not drawn and *Allow* goes again.
///
/// MUTATION: drop the second lay-out without *Allow* from `notice_layers`.
#[test]
fn a_proposals_allow_is_offered_only_while_its_own_picture_is_drawn() {
    let (mut folio, seat, asker) = window_with_an_agent("grant-strip-proposal");
    let ops = crate::agent_browsers::tests::operations(2);
    let (mine, another) = (ops[0], ops[1]);
    let heard = Heard::default();
    let proposal = GrantRequest::new(
        asker.clone(),
        mailbox(),
        Operation::Write(
            ExecutionRecord::new(&mine.to_string(), "browser_propose", "https://example.org/")
                .with_effect("action", "click")
                .with_revision("picture", "ab12"),
        ),
    )
    .asked_every_time();
    let _ = folio.app.grant_desk.ask_grant(proposal, road(&heard));
    let offers_allow = |folio: &HeadlessFolio| {
        let strip = strip_on(folio, seat).expect("the pane wears the proposal's strip");
        let allow = NoticeVerb::Grant(GrantVerb::Allow);
        strip.bar.verbs.iter().any(|(verb, _)| *verb == allow)
            || strip
                .bar
                .record
                .as_ref()
                .is_some_and(|record| record.verbs.iter().any(|(verb, _)| *verb == allow))
    };
    settle_strips_and_draw(&mut folio);
    assert!(
        strip_on(&folio, seat).is_some_and(|strip| strip.bar.record.is_some()),
        "the record opens as the strip rises"
    );
    assert!(!offers_allow(&folio), "no picture, no Allow");
    let picture_at = |key: &str, element: [f64; 4]| crate::agent_page_tools::ProposalPicture {
        png: Vec::new(),
        digest: "ab12".to_owned(),
        element,
        decoded: Some(crate::web_thumb::Picture {
            key: key.to_owned(),
            rgba: vec![128; 200 * 120 * 4].into(),
            width_px: 200,
            height_px: 120,
        }),
    };
    let picture = |key: &str| picture_at(key, [0.25, 0.25, 0.1, 0.1]);
    folio
        .app
        .page_tools
        .keep_a_proposal_picture(another, picture("another"));
    // What the shrinker's answer does in the window's turn: the overlay is laid out again.
    let _ = folio.runtime().refresh_overlay();
    settle_strips_and_draw(&mut folio);
    assert!(
        !offers_allow(&folio),
        "another call's picture of the same pixels is not this card's"
    );
    // Its own picture, its element outside it: no outline to show, no Allow (Codex's second
    // review, P1-4).
    folio
        .app
        .page_tools
        .keep_a_proposal_picture(mine, picture_at("mine-outside", [1.2, 0.25, 0.1, 0.1]));
    let _ = folio.runtime().refresh_overlay();
    settle_strips_and_draw(&mut folio);
    assert!(
        !offers_allow(&folio),
        "an element outside its picture has no outline, and its card no Allow"
    );
    folio.app.page_tools.forget_picture(mine);
    folio
        .app
        .page_tools
        .keep_a_proposal_picture(mine, picture("mine"));
    let _ = folio.runtime().refresh_overlay();
    settle_strips_and_draw(&mut folio);
    assert!(
        offers_allow(&folio),
        "its own picture drawn, its Allow offered"
    );
    let chevron = middle_of(&folio, seat, NoticeElement::Verb(NoticeVerb::GrantRecord));
    click_once_at(&mut folio, chevron);
    settle_strips_and_draw(&mut folio);
    assert!(
        strip_on(&folio, seat).is_some_and(|strip| strip.bar.record.is_none()),
        "the record put back"
    );
    assert!(!offers_allow(&folio), "the picture not drawn, no Allow");
    assert!(heard.borrow().is_empty());
}

/// RED (plant P15; Codex's third review, P1-4) — **the outline is drawn inside the element's box**:
/// an element that fills its picture still shows all four sides of its ring, inside the picture;
/// one with no part inside the picture draws nothing, so its card offers no Allow.
///
/// MUTATION: draw the ring's strips outside the box again.
#[test]
fn a_picture_filling_element_shows_its_ring_inside_and_an_absent_one_none() {
    let picture = crate::web_thumb::Picture {
        key: "ring".to_owned(),
        rgba: vec![0; 100 * 50 * 4].into(),
        width_px: 100,
        height_px: 50,
    };
    let palette = bt_render::chrome_palette();
    let under = [0.0, 0.0, 400.0, 20.0];
    let body = [0.0, 0.0, 400.0, 300.0];
    let layers =
        super::proposal_picture_layers(under, body, &picture, [0.0, 0.0, 1.0, 1.0], &palette, 1.0);
    let [_, outline] = layers.as_slice() else {
        panic!("a picture and its outline: {layers:?}");
    };
    assert_eq!(outline.quads.len(), 4, "all four sides");
    let drawn = layers[0].images[0].rect;
    for quad in &outline.quads {
        assert!(
            quad.rect[0] >= drawn[0]
                && quad.rect[1] >= drawn[1]
                && quad.rect[2] <= drawn[2]
                && quad.rect[3] <= drawn[3],
            "{quad:?} inside {drawn:?}"
        );
    }
    assert!(
        super::proposal_picture_layers(under, body, &picture, [1.5, 0.2, 0.1, 0.1], &palette, 1.0)
            .is_empty()
    );
}
