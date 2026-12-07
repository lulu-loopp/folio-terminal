//! **An agent's own question: `card_ask`'s card** (V6a's first asker; MC1's `card_ask`; 0.5.0
//! T-05-MCP-PANE-TOOLS; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §4).
//!
//! The agent asks the person something — a title, one or two lines, and up to four choices or one
//! line of text — and waits for the answer. It is **the agent's content, never a grant request**:
//! Folio asks nothing here and answers nothing for the person. Its rules are the grant card's
//! ([`crate::grant_card`]), and it stands where the grant card stands — the pane notice band at
//! the top of the asking agent's own pane:
//!
//! - **One object across windows**: one desk on the application ([`QuestionDesk`]), answered once
//!   wherever it is pressed.
//! - **Arrival order, one at a time per pane**, the oldest shown with *n more* behind it.
//! - **No default answer, no focus taken**: a choice is a press; the text form's field takes the
//!   keyboard only when the person clicks into it, and `Enter` there (or *Answer*) submits.
//! - **`Escape` and the `×` put it away**: the asker hears nothing and keeps waiting.
//! - **Gone with its asker** ([`QuestionDesk::settle_gone`]): its session ended, its child was
//!   replaced, its run ended or its connection went — the agent hears `gone`, once.
//! - **Withdrawn by its asker** ([`QuestionDesk::withdraw`]): the agent cancelled; the card goes.
//!
//! **Where it stands** (the coordinator's ruling of 2026-12-05 on Q-b3): beside the grant strip, on
//! the same pane band ([`QuestionStrip`], drawn and pressed by `runtime::attention`). A pane shows
//! its agent's grant card first when one waits — Folio's own question holds the agent's call — and
//! its oldest question otherwise. The choices are the strip's buttons, in the agent's order and in
//! the agent's words; the text form is a field and one verb, *Answer*. A row too narrow for every
//! choice offers none of them ([`crate::notice::NoticeDrops::Together`]): a row that offered some
//! of the agent's answers and not the others would lean the person towards them.

use bt_workbench::session::SessionId;
use bt_workbench::tool_face::{CardAnswer, CardAnswerForm, CardQuestion, OperationId, ToolCaller};

use crate::i18n::Text;
use crate::notice::NoticeVerb;

/// The most choices a question offers (`card_ask`'s schema says four).
pub(crate) const CHOICES_SHOWN: usize = 4;

/// One question waiting for the person.
#[derive(Clone, Debug)]
struct Question {
    operation: OperationId,
    asker: ToolCaller,
    question: CardQuestion,
    /// The agent as the strip names it, from the program its hook named when it asked.
    agent: String,
    /// The `×` or `Escape` put it away: it keeps waiting, and the pane only says so.
    put_away: bool,
}

/// **What one pane's question strip says**: the question it shows, its buttons, and the agent's
/// choices those buttons carry.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuestionStrip {
    /// The question the strip shows, which its verbs answer.
    pub(crate) operation: OperationId,
    /// The question in the agent's words, marked as the agent's, with *n more* when more of the
    /// same agent's questions wait behind it; or, put away, that the agent is waiting.
    pub(crate) sentence: String,
    /// The agent's choices, in its order: [`NoticeVerb::QuestionChoice`]`(n)` draws `choices[n]`.
    pub(crate) choices: Vec<String>,
    /// The choices, or the field and *Answer*; *Show* on the strip that only says the agent waits.
    pub(crate) verbs: Vec<NoticeVerb>,
    /// Every question this pane's agent asked was put away: the strip wears no `×`.
    pub(crate) put_away: bool,
}

/// **A question strip's field holding the keyboard** (the person clicked into it): the question
/// it answers, the seat whose strip it is on, and the line typed so far. Enter or *Answer* sends
/// the line; `Escape` gives the keyboard back and keeps the line.
#[derive(Debug)]
pub(crate) struct QuestionFieldHold {
    pub(crate) operation: OperationId,
    pub(crate) seat: crate::SeatId,
    pub(crate) field: crate::text_field::TextField,
    /// Whether the field holds the keyboard now: a click into it gives it, `Escape` and a press
    /// elsewhere take it back — and the line stays.
    pub(crate) holds_keyboard: bool,
}

impl QuestionFieldHold {
    /// Whether the field holds the keyboard now.
    pub(crate) fn holds(hold: Option<&Self>) -> bool {
        hold.is_some_and(|hold| hold.holds_keyboard)
    }
}

/// **The questions agents asked, and the answers not yet carried back** — one desk for every
/// window, on the application.
#[derive(Debug, Default)]
pub(crate) struct QuestionDesk {
    /// Waiting, in arrival order.
    asks: Vec<Question>,
    /// Answered (or gone), oldest first, for the tool face.
    answers: Vec<(OperationId, CardAnswer)>,
}

impl QuestionDesk {
    /// **`asker` asks `question`** under `operation`, named `agent` on the strip: it joins the
    /// queue behind every question already waiting.
    pub(crate) fn raise(
        &mut self,
        asker: &ToolCaller,
        operation: OperationId,
        question: CardQuestion,
        agent: String,
    ) {
        self.asks.push(Question {
            operation,
            asker: *asker,
            question,
            agent,
            put_away: false,
        });
    }

    /// **The asker withdrew `operation`'s question** (its cancel, its connection's end): the card
    /// goes, and nothing is carried back — the tool face has answered the call already.
    pub(crate) fn withdraw(&mut self, operation: OperationId) {
        self.asks.retain(|ask| ask.operation != operation);
    }

    /// **The person answered `operation`'s question** with `answer`; `false` when it no longer
    /// waits (answered elsewhere, gone, withdrawn) or the answer is not one this card offers (a
    /// choice it does not have, text to a card of choices, an empty line) — then nothing is taken.
    /// The questions are settled against `live` first (the session registry's word, as a grant
    /// card's press is): a press after its asker went finds the question gone, and its asker hears
    /// `gone`, never this answer.
    pub(crate) fn answer(
        &mut self,
        operation: OperationId,
        answer: CardAnswer,
        live: impl Fn(&ToolCaller) -> bool,
    ) -> bool {
        self.settle_gone(live);
        let Some(at) = self.asks.iter().position(|ask| ask.operation == operation) else {
            return false;
        };
        let offered = match (&answer, &self.asks[at].question.answer) {
            (CardAnswer::Chosen(choice), CardAnswerForm::Choices(choices)) => {
                *choice < choices.len().min(CHOICES_SHOWN)
            }
            (CardAnswer::Typed(text), CardAnswerForm::Text) => !text.is_empty(),
            _ => false,
        };
        if !offered {
            return false;
        }
        self.asks.remove(at);
        self.answers.push((operation, answer));
        true
    }

    /// **The `×` or `Escape` on `operation`'s strip**: the question is put away and keeps
    /// waiting; its asker hears nothing. `false` when it no longer waits.
    pub(crate) fn put_away(&mut self, operation: OperationId) -> bool {
        let Some(ask) = self.asks.iter_mut().find(|ask| ask.operation == operation) else {
            return false;
        };
        ask.put_away = true;
        true
    }

    /// **The person asks for the questions `session`'s agent put away**: the oldest of them is
    /// shown again in its own place in the queue. Its asker hears nothing.
    pub(crate) fn reopen(&mut self, session: SessionId) -> Option<OperationId> {
        let ask = self
            .asks
            .iter_mut()
            .find(|ask| ask.asker.session == session && ask.put_away)?;
        ask.put_away = false;
        Some(ask.operation)
    }

    /// **What the pane of `session` shows**: its agent's oldest question not put away, with the
    /// number of its other questions waiting behind it; or, when every one of them was put away,
    /// the strip that says the agent is waiting and offers *Show*. `None` when it asked nothing.
    pub(crate) fn question_strip_of(&self, session: SessionId) -> Option<QuestionStrip> {
        let mine: Vec<&Question> = self
            .asks
            .iter()
            .filter(|ask| ask.asker.session == session)
            .collect();
        let first = *mine.first()?;
        let more = |sentence: &mut String, n: usize| {
            if n > 0 {
                sentence.push_str(" · ");
                sentence.push_str(&Text::GrantStripMore.text().replace("{n}", &n.to_string()));
            }
        };
        let Some(shown) = mine.iter().find(|ask| !ask.put_away) else {
            let mut sentence = Text::GrantStripWaiting
                .text()
                .replace("{agent}", &first.agent);
            more(&mut sentence, mine.len() - 1);
            return Some(QuestionStrip {
                operation: first.operation,
                sentence,
                choices: Vec::new(),
                verbs: vec![NoticeVerb::QuestionReopen],
                put_away: true,
            });
        };
        let asked: Vec<&str> = std::iter::once(shown.question.title.as_str())
            .chain(shown.question.lines.iter().map(String::as_str))
            .filter(|part| !part.is_empty())
            .collect();
        let mut sentence = Text::GrantCardReason
            .text()
            .replace("{agent}", &shown.agent)
            .replace("{reason}", &asked.join(" · "));
        more(&mut sentence, mine.len() - 1);
        let (choices, verbs) = match &shown.question.answer {
            CardAnswerForm::Choices(choices) => {
                let choices: Vec<String> = choices.iter().take(CHOICES_SHOWN).cloned().collect();
                let verbs = (0..choices.len())
                    .map(|n| NoticeVerb::QuestionChoice(n as u8))
                    .collect();
                (choices, verbs)
            }
            CardAnswerForm::Text => (
                Vec::new(),
                vec![NoticeVerb::QuestionField, NoticeVerb::QuestionAnswer],
            ),
        };
        Some(QuestionStrip {
            operation: shown.operation,
            sentence,
            choices,
            verbs,
            put_away: false,
        })
    }

    /// **Every question whose asker is no longer live, gone**: `live` answers whether a caller's
    /// session, child, run and connection still stand (the session registry's word). Each such
    /// asker is owed `gone`, once.
    pub(crate) fn settle_gone(&mut self, live: impl Fn(&ToolCaller) -> bool) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.asks)
            .into_iter()
            .partition(|ask| !live(&ask.asker));
        self.asks = kept;
        self.answers.extend(
            gone.into_iter()
                .map(|ask| (ask.operation, CardAnswer::Gone)),
        );
    }

    /// **The process is going**: every question still waiting is gone, its asker told so once.
    pub(crate) fn end_every_question(&mut self) {
        self.settle_gone(|_| false);
    }

    /// **The answers not yet carried to the tool face**, oldest first.
    pub(crate) fn take_answers(&mut self) -> Vec<(OperationId, CardAnswer)> {
        std::mem::take(&mut self.answers)
    }

    /// The operations of the questions waiting, oldest first.
    #[cfg(test)]
    pub(crate) fn waiting_operations(&self) -> Vec<OperationId> {
        self.asks.iter().map(|ask| ask.operation).collect()
    }
}
