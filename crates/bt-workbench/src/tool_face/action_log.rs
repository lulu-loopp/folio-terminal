//! **One action-log line per call** (L2; MCN §3, "one log line per action", and "when the log
//! cannot be written"; RS §4.4): the face's half — what a record holds and the one order it is
//! written in. The store itself (the file under the data folder, its byte budget, oldest-first
//! eviction, `--purge`) is `bt-app`'s `action_log_file`, which mints each [`LogSlot`].
//!
//! **The order** (the owner's packet Q11, *assumed*: its recommendation is the tickets' default,
//! written into MCN §3 as such): **before a call reaches the face its line is reserved** — the
//! transport asks the store for a [`LogSlot`] and hands it in with the call, so the face cannot
//! take a call without one; when the store refuses — the disk full, the file held, the bound
//! reached with nothing evictable, the writer stalled — the call is refused `log_unavailable`
//! ([`super::ToolFace::call`], given no slot) and nothing runs. The slot is **completed once**, with
//! the outcome the call came to: `ok`, `tool_error`, `server_error`, `refused:<reason>`, or
//! `outcome_unknown:<cause>` for a call admitted and then timed out, cancelled, disconnected or
//! abandoned. A refusal before admission — the caller unknown, the session gone — completes its
//! slot too; one before the caller is authenticated names no identity. "Logged" means accepted
//! into the log file, not durable across a power loss; a line the store could not complete after
//! its effect is said by the store at its next write.
//!
//! **Exactly one settlement, whatever unwinds** (the T-05-17 review, item 1): from the moment the
//! face takes a slot it is held by a [`ReservedAction`], the only owner of its [`LogSlot`].
//! Settling consumes the guard; a guard dropped unsettled — a host callback that panicked, an
//! arrival abandoned, the face dropped with calls waiting — settles itself on drop:
//! `refused:cancelled_before_admission` when the call was never admitted (nothing ran), and
//! `outcome_unknown:abandoned` once it was (the effect may have happened). The slot's completion
//! is the store's own sink: the guard is the one reservation's one settlement, never a second
//! reservation of its own.
//!
//! **What a record holds** is built only from typed, authoritative fields: the time; the boot; the
//! session, its child and the agent run the call was admitted under; the agent program as the
//! run's hook line named it, never as the caller says; the operation id Folio minted; the
//! registered tool name — a hosted tool's under its exported `<server>__<tool>` name, never a
//! spelling the caller sent that names no tool; the class Folio gives the tool; the outcome from a
//! closed list; and, for a call the grant door admitted, what admitted it (`grant=`: a row, the
//! master switch, an Allow held for the run or the pane, or a card answered for it) — so every
//! answer and every use of a grant is on a line (C5), the person's Deny as `refused:denied`. The store adds how long the call took. Never an argument, a result, a
//! request object or a secret, on refusal paths too: the types here have no field that could carry
//! one.

use std::fmt;

use super::grant_door::AdmittedBy;
use super::{CallRefusal, CancelCause, OperationId, ToolClass};
use crate::grant::ProgramName;
use crate::session::{AgentEpoch, Boot, Incarnation, SessionId};

/// **The longest line a record writes, with the store's duration after it**, in bytes: every field
/// is a number, an id, a word from a closed list or a registered name of bounded length, so no
/// record reaches it; the store may rely on it.
pub const ACTION_RECORD_BOUND: usize = 384;

/// **The longest agent program a line names**, in characters; a longer one, or one spelled with
/// anything but lowercase ASCII letters, digits and hyphens, is written `other`.
pub const PROGRAM_WORD_LIMIT: usize = 32;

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
    /// Seconds since 1970, the host's clock; `None` for a call whose clock was never read (the
    /// host's clock callback unwound before it answered).
    pub when: Option<u64>,
    pub boot: Boot,
    /// `None` for a call refused before its caller was authenticated.
    pub who: Option<ActionWho>,
    /// The agent program the run's hook line named; `None` for a program in the pane, or a run
    /// whose program is not established.
    pub program: Option<ProgramName>,
    pub operation: OperationId,
    /// The registered name of the tool called — a hosted tool's exported name; `None` when the
    /// call named no registered tool.
    pub tool: Option<String>,
    /// The class Folio gives that tool; `None` with it.
    pub class: Option<ToolClass>,
    /// What admitted it at the grant door; `None` for a call that needed no grant, or was not
    /// admitted.
    pub grant: Option<AdmittedBy>,
}

/// **How a call ended**, from a closed list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionOutcome {
    /// Admitted and completed.
    Ok,
    /// Admitted, and the tool answered with an error.
    ToolError,
    /// Admitted, and the hosted server answered the call with a JSON-RPC error.
    ServerError,
    /// Not executed: refused before admission, or at it.
    Refused(CallRefusal),
    /// Admitted, then timed out, cancelled or disconnected: the effect may have happened.
    OutcomeUnknown(CancelCause),
    /// Not a call: what became of a download an agent's browser began, which Folio's rule cancels
    /// (ticket 20's rule A) — a line of its own ([`DOWNLOAD_TOOL`]).
    Download(DownloadOutcome),
}

/// **The tool name a download's line is written under**: no verb of the face, the browser pane's
/// event (T-05-MCP-PANE-TOOLS, from ticket 20's §7).
pub const DOWNLOAD_TOOL: &str = "browser_download";

/// **What became of a download Folio's rule meant to cancel**, from a closed list: the three
/// endings that are not the rule holding. A download cancelled as the rule says writes no line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadOutcome {
    /// It completed before its cancel took: a file landed (Folio deleted it, or said why not).
    Landed,
    /// No browser context would cancel it, and the browser was closed for it.
    NotCancelled,
    /// Folio's own connection went before the download was answered: its ending is unknown to
    /// Folio.
    OutcomeUnknown,
}

impl DownloadOutcome {
    /// The word a line spells it with.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Landed => "landed",
            Self::NotCancelled => "not_cancelled",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
}

impl fmt::Display for ActionOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => formatter.write_str("ok"),
            Self::ToolError => formatter.write_str("tool_error"),
            Self::ServerError => formatter.write_str("server_error"),
            Self::Refused(reason) => write!(formatter, "refused:{}", reason.word()),
            Self::OutcomeUnknown(cause) => write!(formatter, "outcome_unknown:{}", cause.word()),
            Self::Download(outcome) => write!(formatter, "download:{}", outcome.word()),
        }
    }
}

impl ActionRecord {
    /// **The record's line, with its outcome**: space-separated `key=value` fields after the time,
    /// `-` for a field the call has none of. The store writes its duration after it (` ms=<n>`).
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
            "{} boot={} session={session} child={incarnation} run={run} program={} op={} tool={} \
             class={} outcome={outcome} grant={}",
            self.when
                .map_or_else(|| "-".to_owned(), |when| when.to_string()),
            self.boot,
            self.program.as_ref().map_or("-", program_word),
            self.operation,
            self.tool.as_deref().unwrap_or("-"),
            self.class.map_or("-", ToolClass::word),
            self.grant.map_or("-", AdmittedBy::word),
        )
    }
}

/// **The program as a line names it**: the hook's family when it is a short word of lowercase
/// letters, digits and hyphens — what Folio's hooks send — and `other` for anything else, so no
/// line carries a spelling it cannot bound.
fn program_word(program: &ProgramName) -> &str {
    let name = program.as_str();
    if name.len() <= PROGRAM_WORD_LIMIT
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        name
    } else {
        "other"
    }
}

/// **A reserved line**: the store's number for it and the store's own way to complete it, spent
/// by exactly one completion. Neither `Clone` nor `Copy`; the store mints it, and the transport
/// hands it to the face with its call.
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

    /// **Complete the line with `line`**, consuming the slot: the store's sink. In the product
    /// its one caller is the face's [`ReservedAction`]; the store's own tests complete a slot
    /// directly.
    pub fn complete(self, line: String) {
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

/// **A call's reserved line, from the face taking its slot to its one settlement**: the record,
/// its slot, and whether the call was admitted. [`Self::settle`] completes it with the call's
/// outcome; a guard dropped unsettled completes it with the outcome its stage allows (the
/// module's note).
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

    /// **The record, as the face fills it in** while the call is read: who called, the program,
    /// the tool and its class — before the one settlement writes it.
    pub(super) const fn record_mut(&mut self) -> &mut ActionRecord {
        &mut self.record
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
