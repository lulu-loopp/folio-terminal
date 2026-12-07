//! **`card_ask`'s question strip on the real host** (0.5.0 T-05-MCP-PANE-TOOLS, the coordinator's
//! ruling of 2026-12-05): an agent asks through `folio mcp`'s loop and the real endpoint, the
//! window settles and draws the strip on the agent's own pane, and the person answers it with the
//! pointer and the keyboard as a hand would — through the window's own press and key ladders.

use serde_json::json;
use winit::dpi::PhysicalPosition;
use winit::keyboard::{Key, KeyCode, NamedKey};

use super::{Bench, LogKind, envelope};
use crate::NoticeHost;
use crate::notice::{NoticeElement, NoticeVerb};
use bt_layout::SeatId;

/// The seat of the agent's own pane.
fn callers_seat(bench: &mut Bench) -> SeatId {
    let session = bench.session;
    let runtime = bench.folio.runtime();
    runtime
        .sessions
        .iter()
        .find(|(_, pane)| pane.identity == session)
        .map(|(seat, _)| *seat)
        .expect("the agent's pane is in the tab in front")
}

/// The window's turn for its strips, then a frame composed and presented.
fn settle_and_draw(bench: &mut Bench) {
    let mut runtime = bench.folio.runtime();
    runtime.settle_pane_notices().expect("the strips settle");
    runtime
        .publish_frame(bt_render::FrameTrigger {
            occurred_at: std::time::Instant::now(),
            source: bt_render::FrameSource::Expose,
        })
        .expect("a headless frame composes");
    runtime.redraw().expect("and reaches the glass");
}

/// The verbs the strip on `seat` was drawn with, and the words they show.
fn drawn(bench: &mut Bench, seat: SeatId) -> Vec<(NoticeVerb, String)> {
    let runtime = bench.folio.runtime();
    runtime
        .window
        .notice_layouts
        .get(&NoticeHost::Seat(seat))
        .map(|strip| {
            strip
                .bar
                .verbs
                .iter()
                .map(|(verb, _)| (*verb, strip.bar.word(*verb).to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// The middle of the box `verb` was drawn in on the strip of `seat`.
fn middle_of(bench: &mut Bench, seat: SeatId, element: NoticeElement) -> PhysicalPosition<f64> {
    let runtime = bench.folio.runtime();
    let strip = runtime
        .window
        .notice_layouts
        .get(&NoticeHost::Seat(seat))
        .expect("the pane wears a strip");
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

/// A hand's click: the pointer there, the button down and up.
fn click(bench: &mut Bench, at: PhysicalPosition<f64>) {
    let mut runtime = bench.folio.runtime();
    runtime.pointer_moved(at).expect("a move is answered");
    for state in [
        winit::event::ElementState::Pressed,
        winit::event::ElementState::Released,
    ] {
        runtime
            .mouse_input(state, winit::event::MouseButton::Left)
            .expect("a press is answered");
    }
}

/// One key, through the window's whole ladder.
fn key(bench: &mut Bench, key: Key, code: KeyCode, text: Option<&str>) {
    bench
        .folio
        .runtime()
        .keyboard_input(&crate::headless::key_down(key, code, text), false)
        .expect("a key is answered");
}

/// A letter typed.
fn letter(bench: &mut Bench, letter: &str, code: KeyCode) {
    key(bench, Key::Character(letter.into()), code, Some(letter));
}

/// Whether the question field holds the keyboard, as the key and IME ladders read it.
fn field_holds_the_keyboard(bench: &mut Bench) -> bool {
    let runtime = bench.folio.runtime();
    matches!(
        crate::ime_owner(runtime.keyboard_owner()),
        crate::ImeOwner::QuestionField
    )
}

/// The agent asks `arguments` and the window draws its strip.
fn asked(bench: &mut Bench, mcp: &mut super::Mcp, id: u64, arguments: &serde_json::Value) {
    mcp.call(id, "card_ask", arguments);
    bench.serve_until(|app| !app.question_desk.waiting_operations().is_empty());
    settle_and_draw(bench);
}

/// RED — **a choice pressed is the answer, in the agent's own words on the button**: the strip on
/// the asking agent's pane carries every choice and nothing else, a press on the second answers
/// `answered` with choice 1, and the strip leaves the pane.
///
/// MUTATION: draw the choices from the verb table instead of the agent's words — the buttons say
/// nothing and the first assertion goes red.
#[test]
fn a_choice_pressed_on_the_strip_is_the_answer() {
    let mut bench = Bench::start("question-choice", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let seat = callers_seat(&mut bench);
    asked(
        &mut bench,
        &mut mcp,
        1,
        &json!({"title": "Deploy?", "lines": ["The build is green."], "choices": ["Ship it", "Not yet"]}),
    );
    assert_eq!(
        drawn(&mut bench, seat),
        vec![
            (NoticeVerb::QuestionChoice(0), "Ship it".to_owned()),
            (NoticeVerb::QuestionChoice(1), "Not yet".to_owned()),
        ],
        "the agent's choices are the strip's buttons, in its order and words"
    );
    assert!(!field_holds_the_keyboard(&mut bench));
    let second = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionChoice(1)),
    );
    click(&mut bench, second);
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "answered");
    assert_eq!(answered["source"]["choice"], 1);
    settle_and_draw(&mut bench);
    assert!(drawn(&mut bench, seat).is_empty(), "the strip is gone");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **the field takes the keyboard only when clicked into, and Enter or *Answer* sends its
/// line**: on appearance a typed letter is the shell's and the field holds nothing; a click gives
/// it the keyboard; `Enter` answers with what was typed. A second question is answered by a press
/// on *Answer*; an empty line answers nothing.
///
/// MUTATION: let the field take the keyboard when the strip appears — the first assertion on the
/// keyboard's owner goes red.
#[test]
fn a_typed_line_is_answered_by_enter_or_by_answer_and_the_field_waits_for_a_click() {
    let mut bench = Bench::start("question-text", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let seat = callers_seat(&mut bench);
    asked(
        &mut bench,
        &mut mcp,
        1,
        &json!({"title": "Branch name?", "lines": ["For the fix."], "text": true}),
    );
    let verbs: Vec<NoticeVerb> = drawn(&mut bench, seat)
        .into_iter()
        .map(|(verb, _)| verb)
        .collect();
    assert_eq!(
        verbs,
        vec![NoticeVerb::QuestionField, NoticeVerb::QuestionAnswer]
    );
    assert_eq!(
        drawn(&mut bench, seat)[1].1,
        crate::i18n::Text::QuestionAnswer.text()
    );
    // On appearance the keys are the shell's.
    assert!(!field_holds_the_keyboard(&mut bench));
    letter(&mut bench, "x", KeyCode::KeyX);
    assert!(bench.folio.runtime().window.question_field.is_none());
    // A click into the field gives it the keyboard.
    let field = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionField),
    );
    click(&mut bench, field);
    assert!(field_holds_the_keyboard(&mut bench));
    // *Answer* on an empty line answers nothing.
    let answer = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionAnswer),
    );
    click(&mut bench, answer);
    assert_eq!(bench.app().question_desk.waiting_operations().len(), 1);
    letter(&mut bench, "o", KeyCode::KeyO);
    letter(&mut bench, "k", KeyCode::KeyK);
    key(
        &mut bench,
        Key::Named(NamedKey::Enter),
        KeyCode::Enter,
        None,
    );
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "answered");
    assert_eq!(answered["source"]["text"], "ok");
    settle_and_draw(&mut bench);
    assert!(
        !field_holds_the_keyboard(&mut bench),
        "the keyboard goes back"
    );

    asked(
        &mut bench,
        &mut mcp,
        2,
        &json!({"title": "Tag?", "lines": ["For the release."], "text": true}),
    );
    let field = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionField),
    );
    click(&mut bench, field);
    letter(&mut bench, "v", KeyCode::KeyV);
    letter(&mut bench, "5", KeyCode::Digit5);
    settle_and_draw(&mut bench);
    let answer = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionAnswer),
    );
    click(&mut bench, answer);
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "answered");
    assert_eq!(answered["source"]["text"], "v5");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **`Escape` gives the field's keyboard back and then puts the question away; *Show* brings
/// it back**: the line typed stays, the asker hears nothing while the question is put away, and the
/// pane says its agent is waiting with *Show* and no `×`.
#[test]
fn escape_gives_the_keyboard_back_then_puts_the_question_away_and_show_brings_it_back() {
    let mut bench = Bench::start("question-escape", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let seat = callers_seat(&mut bench);
    asked(
        &mut bench,
        &mut mcp,
        1,
        &json!({"title": "Name?", "lines": ["One word."], "text": true}),
    );
    let field = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionField),
    );
    click(&mut bench, field);
    letter(&mut bench, "a", KeyCode::KeyA);
    key(
        &mut bench,
        Key::Named(NamedKey::Escape),
        KeyCode::Escape,
        None,
    );
    assert!(!field_holds_the_keyboard(&mut bench));
    assert_eq!(
        bench
            .folio
            .runtime()
            .window
            .question_field
            .as_ref()
            .map(|hold| hold.field.text().to_owned()),
        Some("a".to_owned()),
        "the line stays"
    );
    // The focused pane is the agent's: the next Escape puts the question away.
    key(
        &mut bench,
        Key::Named(NamedKey::Escape),
        KeyCode::Escape,
        None,
    );
    settle_and_draw(&mut bench);
    assert_eq!(
        drawn(&mut bench, seat)
            .into_iter()
            .map(|(verb, _)| verb)
            .collect::<Vec<_>>(),
        vec![NoticeVerb::QuestionReopen]
    );
    assert_eq!(bench.app().question_desk.waiting_operations().len(), 1);
    bench.folio.folio.serve_tools_turn();
    let show = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionReopen),
    );
    click(&mut bench, show);
    settle_and_draw(&mut bench);
    assert!(
        drawn(&mut bench, seat)
            .iter()
            .any(|(verb, _)| *verb == NoticeVerb::QuestionField)
    );
    mcp.cancel(1);
    bench.serve_until(|app| app.question_desk.waiting_operations().is_empty());
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **a withdrawn question leaves the strip, and a question whose session ended is `gone`
/// and leaves it too**: no strip stays for a question nobody waits on.
#[test]
fn the_strip_goes_when_its_question_is_withdrawn_or_gone() {
    let mut bench = Bench::start("question-goes", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let seat = callers_seat(&mut bench);
    asked(
        &mut bench,
        &mut mcp,
        1,
        &json!({"title": "Which?", "lines": ["Pick one."], "choices": ["A", "B"]}),
    );
    assert!(!drawn(&mut bench, seat).is_empty());
    mcp.cancel(1);
    bench.serve_until(|app| app.question_desk.waiting_operations().is_empty());
    settle_and_draw(&mut bench);
    assert!(
        drawn(&mut bench, seat).is_empty(),
        "withdrawn: the strip goes"
    );

    asked(
        &mut bench,
        &mut mcp,
        2,
        &json!({"title": "Which now?", "lines": ["Pick one."], "choices": ["A", "B"]}),
    );
    assert!(!drawn(&mut bench, seat).is_empty());
    let session = bench.session;
    assert!(bench.app().session_registry.end(session));
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "gone");
    settle_and_draw(&mut bench);
    assert!(drawn(&mut bench, seat).is_empty(), "gone: the strip goes");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED (Codex's part-2 review, P2-7) — **a press after its asker went answers `gone`**: the
/// question is drawn, then its session ends in the registry; before the turn's sweep, the person
/// presses a choice. The press settles the questions first, so the asker hears `gone` — never
/// `answered` — and the strip goes.
///
/// MUTATION: take the answer without settling against the registry in `QuestionDesk::answer` —
/// the call is answered `answered` for an asker that is gone.
#[test]
fn a_press_after_its_asker_went_answers_gone() {
    let mut bench = Bench::start("question-press-gone", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let seat = callers_seat(&mut bench);
    asked(
        &mut bench,
        &mut mcp,
        1,
        &json!({"title": "Which?", "lines": ["Pick one."], "choices": ["A", "B"]}),
    );
    let first = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionChoice(0)),
    );
    let session = bench.session;
    assert!(bench.app().session_registry.end(session));
    click(&mut bench, first);
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "gone", "{answered}");
    settle_and_draw(&mut bench);
    assert!(drawn(&mut bench, seat).is_empty(), "gone: the strip goes");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED (Codex's part-2 r3 review, P2-6) — **a clipped choice's tip is the question on the strip
/// now**: a question whose choices are long enough to take the sentence's room is drawn and
/// tipped; it is withdrawn and its agent asks another before the window's next turn for its
/// strips, so the strip stays at the same height with the second question on it — a repaint of
/// the overlay alone. Over the first choice, the tip says the second question, never the first.
///
/// MUTATION: read the tip out of the anchor list built with the chrome — it still says the first
/// question.
#[test]
fn a_clipped_choice_tips_the_question_now_on_its_strip() {
    let mut bench = Bench::start("question-tip-replaced", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let seat = callers_seat(&mut bench);
    let long = |n: usize| -> Vec<String> {
        (0..4)
            .map(|i| format!("Choice {n}.{i} {}", "W".repeat(29)))
            .collect()
    };
    asked(
        &mut bench,
        &mut mcp,
        1,
        &json!({"title": "The first question?", "lines": ["Pick one."], "choices": long(1)}),
    );
    let first = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionChoice(0)),
    );
    {
        let runtime = bench.folio.runtime();
        let (id, _) = runtime
            .tooltip_anchor_at(first)
            .expect("the first question's clipped choice is tipped");
        let (text, ..) = runtime.tooltip_of(id).expect("its words");
        assert!(text.contains("The first question?"), "{text}");
    }
    mcp.cancel(1);
    bench.serve_until(|app| app.question_desk.waiting_operations().is_empty());
    mcp.call(
        2,
        "card_ask",
        &json!({"title": "The second question?", "lines": ["Pick one."], "choices": long(2)}),
    );
    bench.serve_until(|app| !app.question_desk.waiting_operations().is_empty());
    // The window's turn for its strips alone: the strip stays, its question changes, and only
    // the overlay is repainted.
    bench
        .folio
        .runtime()
        .settle_pane_notices()
        .expect("the strips settle");
    let now = middle_of(
        &mut bench,
        seat,
        NoticeElement::Verb(NoticeVerb::QuestionChoice(0)),
    );
    {
        let runtime = bench.folio.runtime();
        let (id, _) = runtime
            .tooltip_anchor_at(now)
            .expect("the second question's clipped choice is tipped");
        let (text, ..) = runtime.tooltip_of(id).expect("its words");
        assert!(
            text.contains("The second question?") && !text.contains("The first question?"),
            "{text}"
        );
    }
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}
