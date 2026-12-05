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

use bt_workbench::tool_face::{CardAnswer, CardQuestion, OperationId, ToolCaller};

/// One question waiting for the person.
#[derive(Clone, Debug)]
struct Question {
    operation: OperationId,
    asker: ToolCaller,
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2026-12-31: the pane's strip (this ticket's second part) reads the question"
    )]
    question: CardQuestion,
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
    /// **`asker` asks `question`** under `operation`: it joins the queue behind every question
    /// already waiting.
    pub(crate) fn raise(
        &mut self,
        asker: &ToolCaller,
        operation: OperationId,
        question: CardQuestion,
    ) {
        self.asks.push(Question {
            operation,
            asker: *asker,
            question,
        });
    }

    /// **The asker withdrew `operation`'s question** (its cancel, its connection's end): the card
    /// goes, and nothing is carried back — the tool face has answered the call already.
    pub(crate) fn withdraw(&mut self, operation: OperationId) {
        self.asks.retain(|ask| ask.operation != operation);
    }

    /// **The person answered `operation`'s question** with `answer`; `false` when it no longer
    /// waits (answered elsewhere, gone, withdrawn) — then nothing is taken.
    #[cfg(test)]
    pub(crate) fn answer(&mut self, operation: OperationId, answer: CardAnswer) -> bool {
        let Some(at) = self.asks.iter().position(|ask| ask.operation == operation) else {
            return false;
        };
        let ask = self.asks.remove(at);
        let answer = match (answer, &ask.question.answer) {
            (
                CardAnswer::Chosen(choice),
                bt_workbench::tool_face::CardAnswerForm::Choices(choices),
            ) if choice < choices.len() => CardAnswer::Chosen(choice),
            (CardAnswer::Typed(text), bt_workbench::tool_face::CardAnswerForm::Text) => {
                CardAnswer::Typed(text)
            }
            // An answer of the other form is not this card's: the question waits on.
            _ => {
                self.asks.insert(at, ask);
                return false;
            }
        };
        self.answers.push((operation, answer));
        true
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
