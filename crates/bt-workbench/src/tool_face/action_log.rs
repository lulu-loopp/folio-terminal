//! **One action-log line per call** (L2; MCN §3, "one log line per action", and "when the log
//! cannot be written"; RS §4.4): the face's half — what a record holds and the one order it is
//! written in. The store itself (the file, its byte budget, oldest-first eviction, `--purge`) is
//! the log's own owner (T-05-ROUTE-ENVELOPE-LOG), behind [`ActionLog`].
//!
//! **Exactly one settlement, whatever unwinds** (the T-05-17 review, item 1): a reserved line is
//! held by a [`ReservedAction`] from the moment it is reserved, and the guard is the only owner of
//! its [`LogSlot`]. Settling consumes the guard; a guard dropped unsettled — a host callback that
//! panicked, an arrival abandoned, the face dropped with calls waiting — settles itself on drop:
//! `refused:cancelled_before_admission` when the call was never admitted (nothing ran), and
//! `outcome_unknown:abandoned` once it was (the effect may have happened). No line stays reserved.
//!
//! **The order** (the owner's packet Q11, *assumed*: its recommendation is the tickets' default):
//! before a call is admitted the face **reserves** its record; when the reservation fails — the
//! disk full, the file held, the bound reached with nothing evictable — the call is refused with
//! that reason and nothing runs. The record is completed with the outcome once the call has one:
//! `ok`, `tool_error`, `refused:<reason>`, or `outcome_unknown:<cause>` for a call admitted and then
//! timed out, cancelled or disconnected. A refusal before admission — the caller unknown, the
//! session gone — is a line too, reserved and completed in one step; one before the caller is
//! authenticated names no identity.
//!
//! **What a record holds** is built only from typed, authoritative fields: the time; the boot; the
//! session, its child and the agent run the call was admitted under; the operation id Folio minted;
//! the registered tool name — never a spelling the caller sent that names no tool; and the outcome
//! from a closed list. Never an argument, a result, a request object or a secret, on refusal paths
//! too: the types here have no field that could carry one.

use std::fmt;

use super::{CallRefusal, CancelCause, OperationId};
use crate::session::{AgentEpoch, Boot, Incarnation, SessionId};

/// **The longest line a record writes**, in bytes: every field is a number, an id or a registered
/// name of bounded length, so no record reaches it; the store may rely on it.
pub const ACTION_RECORD_BOUND: usize = 320;

/// **Who a call came from**, as the face authenticated it: the session, its child, and the agent
/// run it was admitted under (`None`: a program in the pane, no run recognised).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionWho {
    pub session: SessionId,
    pub incarnation: Incarnation,
    pub run: Option<AgentEpoch>,
}

/// **One call's record, before its outcome.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionRecord {
    /// Seconds since 1970, the host's clock.
    pub when: u64,
    pub boot: Boot,
    /// `None` for a call refused before its caller was authenticated.
    pub who: Option<ActionWho>,
    pub operation: OperationId,
    /// The registered name of the tool called; `None` when the call named no registered tool.
    pub tool: Option<&'static str>,
}

/// **How a call ended**, from a closed list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionOutcome {
    /// Admitted and completed.
    Ok,
    /// Admitted, and the tool answered with an error.
    ToolError,
    /// Not executed: refused before admission, or at it.
    Refused(CallRefusal),
    /// Admitted, then timed out, cancelled or disconnected: the effect may have happened.
    OutcomeUnknown(CancelCause),
}

impl fmt::Display for ActionOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => formatter.write_str("ok"),
            Self::ToolError => formatter.write_str("tool_error"),
            Self::Refused(reason) => write!(formatter, "refused:{}", reason.word()),
            Self::OutcomeUnknown(cause) => write!(formatter, "outcome_unknown:{}", cause.word()),
        }
    }
}

impl ActionRecord {
    /// **The record's line, with its outcome**: space-separated `key=value` fields after the time,
    /// `-` for a field the call has none of.
    #[must_use]
    pub fn line(&self, outcome: ActionOutcome) -> String {
        let (session, incarnation, run) = self.who.map_or_else(
            || ("-".to_owned(), "-".to_owned(), "-".to_owned()),
            |who| {
                (
                    who.session.to_string(),
                    who.incarnation.to_string(),
                    who.run
                        .map_or_else(|| "-".to_owned(), |run| run.to_string()),
                )
            },
        );
        format!(
            "{} boot={} session={session} child={incarnation} run={run} op={} tool={} outcome={outcome}",
            self.when,
            self.boot,
            self.operation,
            self.tool.unwrap_or("-"),
        )
    }
}

/// **A reserved line**: the store's number for it and the store's own way to complete it, spent
/// by exactly one completion. Neither `Clone` nor `Copy`; the store mints it.
#[must_use = "a reserved line is completed with the call's outcome"]
pub struct LogSlot {
    number: u64,
    complete: Box<dyn FnOnce(String) + Send>,
}

impl LogSlot {
    /// **The store's slot number `number`**, completed by `complete` with the record's line (at
    /// most [`ACTION_RECORD_BOUND`] bytes). `complete` may run while a panic unwinds, so it must
    /// not panic itself.
    pub fn new(number: u64, complete: impl FnOnce(String) + Send + 'static) -> Self {
        Self {
            number,
            complete: Box::new(complete),
        }
    }

    /// The store's number for it.
    #[must_use]
    pub const fn number(&self) -> u64 {
        self.number
    }

    fn complete(self, line: String) {
        (self.complete)(line);
    }
}

impl fmt::Debug for LogSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LogSlot")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

/// **The log could not take a record**: the call it was for is refused and nothing runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogUnavailable;

/// **The action log's store, as the face writes to it** (the store is T-05-ROUTE-ENVELOPE-LOG's).
pub trait ActionLog {
    /// **Reserve room for `record`'s line**, or refuse. The slot answered completes the line.
    fn reserve_action(&mut self, record: &ActionRecord) -> Result<LogSlot, LogUnavailable>;
}

/// **A call's reserved line, from its reservation to its one settlement**: the record, its slot,
/// and whether the call was admitted. [`Self::settle`] completes it with the call's outcome; a
/// guard dropped unsettled completes it with the outcome its stage allows (the module's note).
#[derive(Debug)]
pub(super) struct ReservedAction {
    record: ActionRecord,
    slot: Option<LogSlot>,
    admitted: bool,
}

impl ReservedAction {
    pub(super) const fn new(record: ActionRecord, slot: LogSlot) -> Self {
        Self {
            record,
            slot: Some(slot),
            admitted: false,
        }
    }

    /// The record reserved.
    pub(super) const fn record(&self) -> &ActionRecord {
        &self.record
    }

    /// **The call is admitted**: from here its effect may run, so an unsettled end is
    /// `outcome_unknown`, never `not_executed`.
    pub(super) const fn admit(&mut self) {
        self.admitted = true;
    }

    /// **Complete the line with `outcome`**: the one settlement.
    pub(super) fn settle(mut self, outcome: ActionOutcome) {
        self.complete(outcome);
    }

    fn complete(&mut self, outcome: ActionOutcome) {
        if let Some(slot) = self.slot.take() {
            slot.complete(self.record.line(outcome));
        }
    }
}

impl Drop for ReservedAction {
    fn drop(&mut self) {
        let outcome = if self.admitted {
            ActionOutcome::OutcomeUnknown(CancelCause::Abandoned)
        } else {
            ActionOutcome::Refused(CallRefusal::CancelledBeforeAdmission)
        };
        self.complete(outcome);
    }
}
