//! **The adapters, and they are data.**
//!
//! `docs/plans/attention/plan.md` §11.10.3 is the ruling this file is the execution of: eight agent
//! CLIs surveyed, three shapes found, and the largest of the three — an upstream event reaching us
//! over the pane's own pipe — needs **no code per family**. What a family costs is a block of rows
//! below and a configuration template beside it. There is no `match` on a family name anywhere in
//! this crate, and the test at the bottom that adds a family and asserts nothing else changed is
//! the pin on that.
//!
//! # The four declared columns (§12.1 R1)
//!
//! Every row states its `kind`, whether the family gives it a stable **identifier**, and — for a
//! wait — which **tier** it belongs to, or — for a clear — which **class** it is. Three of those
//! four keep being got wrong by inference rather than by declaration, and each has a written
//! consequence:
//!
//! * **`id`** is `None` unless the upstream document has been quoted verbatim. Today that is every
//!   row (§12.1.6), so every kind runs on the level path, where sameness is decided by the ledger's
//!   own watermark rather than by a key we hoped was stable. `None` is not a gap — it is the answer
//!   that carries a written-down behaviour.
//! * **`tier`** is why the catalogue below is a *menu* rather than a configuration. The zero-delay
//!   event and the six-second notification describe the **same** request; installing both is how
//!   one request becomes two credentials. [`installed_rows`] picks one per kind, and which one is a
//!   question for the program itself rather than for a version number we guessed at.
//! * **`clear-class`** is [`ClearClass`], and its three values are the answer to "how badly could
//!   this remove the wrong thing" rather than to "is it a receipt".
//!
//! # The other lane (§11.6)
//!
//! [`OSC_ROWS`] is the second table, and it is about the programs that need no adapter at all: a
//! build script, a shell function, anything holding its own tty writes a few bytes and is heard.
//! Its rows declare two columns rather than four, because the questions the other two answer cannot
//! be asked of a wire that carries no identity — and the one thing they do declare is the level,
//! which is the only genuine decision on that lane. `bt-term` reads the bytes and stops; **what a
//! sequence is worth is data here, not a branch there.**
//!
//! # What is not here, and why
//!
//! **The end of a turn.** `Stop`, codex's `agent-turn-complete`, pi's `agent_settled` — none of
//! them is a wait, and the plan spent four recordings proving that a turn ending is not the same
//! sentence as *it is standing there waiting for you*. They are in [`TURN_END`], a second and
//! deliberately separate table, because the moment they share a table with the waits somebody will
//! one day give one of them a `kind` and the whole block will have regressed to what it was.
//! `Stop` and `StopFailure` appear in **both** tables and that is not a contradiction: as clears
//! they end every wait this pane was holding, and as announcements they reach the desktop. Neither
//! of those is "the pane is waiting for you".
//!
//! **pi has no wait rows at all**, and that is a finding rather than an omission (§12.3). The one
//! event its survey turned up fires "only once a run fully settles", which is the end of a turn.
//!
//! **copilot CLI's account is closed, and closing it cost a block of rows.**
//! `docs/plans/attention/evidence-copilot-cli-2026-08-26.md` took the quotation §10.4 asks for:
//! thirteen hook events out of upstream's own reference, then every one of them checked against the
//! unminified `app.js` GitHub publishes. Two of its six `notification` subtypes are waits, its
//! `userPromptSubmitted` / `agentStop` / `sessionEnd` are the clears, and `agentStop` is also a
//! turn's end — the same double filing `Stop` has, for the same reason. Nothing else in this crate
//! changed to support it, which is the claim [`a_family_is_rows_and_nothing_else`] exists to keep
//! honest.
//!
//! **What that evidence kept out, and why** (§4.5, written down so that none of the six is
//! proposed a second time):
//!
//! * **`permissionRequest` as a wait.** It "fires before the permission service runs—before rule
//!   checks, session approvals, auto-allow/auto-deny, **and user prompting**", so a request a rule
//!   waves through lights it while nobody is ever asked anything. It is also a *synchronous
//!   decision gate* whose exit code `2` is a deny — a signal hooked onto it could refuse somebody's
//!   tool call by crashing. copilot's primary wait layer is therefore `notification`, which is the
//!   opposite of Claude Code's arrangement and is upstream's own doing: this family's
//!   `notification` "never blocks the session" and its `permissionRequest` does.
//! * **`Notification.agent_idle` as a wait.** "A background agent finishes a turn and enters idle
//!   state (waiting for `write_agent`)" — and `write_agent` is the parent session's tool, not
//!   anybody's keyboard. §12.3 withdrew this one by analogy with Claude Code's `idle_prompt`; the
//!   quotation closes it outright.
//! * **`Notification.agent_completed` / `shell_completed` / `shell_detached_completed` as waits.**
//!   All three read as completions, verbatim, and a thing that has finished is not a thing waiting.
//! * **`errorOccurred` as a clear.** "An error occurs during execution." does not say which wait,
//!   if any, that error ended. `StopFailure` is the near miss and it is a different sentence: that
//!   one says the *turn* ended.
//! * **Title sniffing.** `Action Required` has zero hits in the whole bundle; the title reads
//!   `<intent> - <session> - GitHub Copilot`, which carries neither busy nor waiting.
//! * **The desktop toast's seven `activityLabel` values.** Upstream separates *needs you* from
//!   *finished* internally and names seven flavours of the first — but they go to an OS toast and
//!   reach neither a tty nor a hook. Two of the seven have a hook door, and those two are the rows
//!   below. The other five are on the plan's upstream-asks ledger.
//!
//! **copilot contributes no [`OSC_ROWS`], on three quotations rather than on a shrug.** Its bare
//! `0x07` is written by one `beep()` that a settled turn and six approval queues both reach, with
//! no distinguishing byte between them — upstream's own maintainer: "Setting `beep` to `false`
//! disables all terminal bell notifications, including permission prompts, plan approvals, and
//! agent completion". Its `OSC 9;4` is gated on a closed set of twelve terminal names that Folio is
//! not one of, so today it writes none. And `OSC 777`, `OSC 1337`, `OSC 99`, `OSC 133` and the text
//! arm of `OSC 9` have zero hits apiece.

use bt_term::{AttentionRequest, BellSource, NotificationSource, TerminalNotification};

use crate::attention::{
    ClearClass, ClearReason, ClearScope, ClearSelector, Credential, Event, IdSource, MappedAction,
    MappingRow, Mode, Tier, Transport, Via, WaitKind, WaitOwner, WaitSlot, kind_mode,
};

/// Anthropic's Claude Code.
pub(crate) const CLAUDE_CODE: &str = "claude-code";
/// OpenAI's codex CLI.
pub(crate) const CODEX: &str = "codex";
/// pi, which reaches us as an announcement and never as a wait.
pub(crate) const PI: &str = "pi";
/// GitHub's copilot CLI — the standalone `copilot`, and never `gh copilot`.
pub(crate) const COPILOT: &str = "copilot";

/// **The catalogue.** Every row every supported family could contribute, tier included.
///
/// A menu and not a configuration: see [`installed_rows`] for the difference, which is the whole of
/// R2 and the reason one request cannot arrive as two credentials.
pub(crate) const ROWS: &[MappingRow] = &[
    // -- Claude Code, waits (plan §10.4.1's first list) ----------------------
    //
    // Official: "Runs when Claude Code is about to ask you for permission." The document also says
    // why this tier exists at all — the Notification fallback "reaches you only after the prompt
    // has waited about six seconds".
    MappingRow {
        family: CLAUDE_CODE,
        event: "PermissionRequest",
        kind: WaitKind::Permission,
        // The `PermissionRequest` payload's request identifier and `PostToolUse`'s tool identifier
        // have not both been quoted verbatim, so this kind stays on the level path (§12.1.5's
        // verification item, whose three landings are already written down).
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    // "Claude needs you to approve a tool use and the prompt has waited about six seconds."
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.permission_prompt",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Fallback,
        },
    },
    // "Runs when an MCP server requests user input mid-task."
    MappingRow {
        family: CLAUDE_CODE,
        event: "Elicitation",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    // "An MCP server opens an elicitation form and you haven't typed for about six seconds."
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.elicitation_dialog",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Fallback,
        },
    },
    // "An MCP server asks you to open a browser URL and you haven't typed for about six seconds."
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.elicitation_url_dialog",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Fallback,
        },
    },
    // "A background session starts waiting on your input." One layer only, so it is `Primary` by
    // being the only thing there rather than by beating a fallback.
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.agent_needs_input",
        kind: WaitKind::Agent,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    // "…Claude Code waits for you to press `Enter` instead of continuing." Literally a wait for one
    // keystroke, and structurally single: a session has one quota.
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.quota_auto_resume_stale",
        kind: WaitKind::Quota,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    // -- Claude Code, clears (plan §11.4.2's pairing table) ------------------
    //
    // "Runs when the user submits a prompt, before Claude processes it." You have replied, so
    // nothing in this pane is waiting on you — and this is the one event that re-arms the
    // announcement of a turn's end, because it *is* the start of the next one.
    MappingRow {
        family: CLAUDE_CODE,
        event: "UserPromptSubmit",
        // Unread: an `All` scope selects every kind. The column is filled because a row declares
        // four things or none, and leaving one blank invites a reader to believe it means
        // something.
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: true,
        },
    },
    // "Runs when the main Claude Code agent has finished responding." A boundary, never a wait —
    // this is the exact mapping four recordings were made to refuse.
    MappingRow {
        family: CLAUDE_CODE,
        event: "Stop",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // "Runs instead of Stop when the turn ends due to an API error."
    MappingRow {
        family: CLAUDE_CODE,
        event: "StopFailure",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    MappingRow {
        family: CLAUDE_CODE,
        event: "SessionEnd",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::SessionEnd,
            begins_turn: false,
        },
    },
    // The receipt for "you approved it, and the tool has now run". A receipt that can only name a
    // kind, so it may retire only credentials the user has already answered: a late echo of the
    // last tool call must not erase the request standing right now.
    MappingRow {
        family: CLAUDE_CODE,
        event: "PostToolUse",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Receipt,
            scope: ClearScope::ThisKind,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // "Runs after a user responds to an MCP elicitation."
    MappingRow {
        family: CLAUDE_CODE,
        event: "ElicitationResult",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Receipt,
            scope: ClearScope::ThisKind,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // "An MCP elicitation form is submitted or dismissed."
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.elicitation_complete",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Receipt,
            scope: ClearScope::ThisKind,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // "An MCP elicitation response is sent back to the server."
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.elicitation_response",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Receipt,
            scope: ClearScope::ThisKind,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // "A background session finishes or fails." It means what a boundary means — *this one is not
    // waiting on you any more* — but background sessions run several at a time, so "clear the kind"
    // and "clear that one" are **not** the same act and it cannot be a `BoundaryKind`. The cost is
    // written down in the plan: an agent that ends by itself while you never answered leaves a
    // level for the TTL to sweep. That is a stale entry, not a swallowed request.
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.agent_completed",
        kind: WaitKind::Agent,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Receipt,
            scope: ClearScope::ThisKind,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // **The one pair that qualifies as a `BoundaryKind`** (§13.1.3). Both conditions hold: the
    // event *is* the exit ("the wait for this kind is over", not "the last thing finished"), and a
    // session has exactly one quota, so there is no concurrent quota wait it could retire by
    // mistake. Without this class these two would be gated by the watermark and could never fire —
    // they arrive precisely when nobody answered.
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.quota_auto_resume_fired",
        kind: WaitKind::Quota,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::BoundaryKind,
            scope: ClearScope::ThisKind,
            reason: ClearReason::AutoResume,
            begins_turn: false,
        },
    },
    MappingRow {
        family: CLAUDE_CODE,
        event: "Notification.quota_auto_resume_disabled",
        kind: WaitKind::Quota,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::BoundaryKind,
            scope: ClearScope::ThisKind,
            reason: ClearReason::AutoResume,
            begins_turn: false,
        },
    },
    // -- codex: the second family, and it is rows and a template ------------
    //
    // The one event of its ten whose meaning is the same as Claude Code's `PermissionRequest`: a
    // synchronous decision gate with a `decision.behavior` in its output schema. Which is also why
    // the hook must be fire-and-forget — a signal hook that blocked would hold up **every** approval
    // this CLI ever asks for.
    //
    // **Born without an identifier and it will stay that way**: the survey's verbatim input schema
    // carries `session_id`, `turn_id`, `tool_name` and `tool_input` and nothing else. `turn_id` is
    // explicitly not usable as one — a turn can contain several approvals, so keying on it would
    // read the second real request as a restatement of the first and swallow it.
    MappingRow {
        family: CODEX,
        event: "permission-request",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    MappingRow {
        family: CODEX,
        event: "user-prompt-submit",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: true,
        },
    },
    MappingRow {
        family: CODEX,
        event: "stop",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // -- copilot CLI: the third family, and it is rows and a template --------
    //
    // Every row below is quoted in `evidence-copilot-cli-2026-08-26.md` §4.1–§4.3, and the six
    // candidates that evidence refused are in the module header rather than here, because a row
    // that is not written leaves nothing to read.
    //
    // **Both waits arrive on the one `notification` hook, told apart by a matcher on
    // `notification_type`** — §1.4's table, whose six subtypes this build wants exactly two of.
    // "`permission_prompt` | The agent requests permission to execute a tool", and the source has
    // it fired from the step that puts the box in front of somebody:
    // `L=j=>(this.fireNotificationHook(…,"permission_prompt","Permission needed")…,
    // this.requestPermissionWithHooks(j))`.
    //
    // **`Tier::Primary` by being the only layer there**, not by beating a fallback: this family
    // publishes no second, slower announcement of the same request, so there is nothing for it to
    // displace. `Notification.agent_needs_input` above is the same shape.
    //
    // **`IdSource::None`, and that is the answer rather than a gap** (§12.1.6). The `notification`
    // payload is quoted whole — `{sessionId, timestamp, cwd, hook_event_name, message, title?,
    // notification_type}` — and carries no request identifier; `permissionRequest`, which might
    // have carried one, has no payload section in the reference at all. `title` is documented by
    // example rather than by enumeration and is not a routing field.
    MappingRow {
        family: COPILOT,
        event: "notification.permission_prompt",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    // "`elicitation_dialog` | The agent requests additional information from the user", fired
    // beside `this.pendingRequests.requestElicitation(Ge)` — the moment the question is asked, not
    // a report that one was.
    MappingRow {
        family: COPILOT,
        event: "notification.elicitation_dialog",
        kind: WaitKind::Elicitation,
        id: IdSource::None,
        action: MappedAction::Wait {
            tier: Tier::Primary,
        },
    },
    // "The user submits a prompt." You have replied, so nothing here is waiting on you — and this
    // is the one copilot event that re-arms the announcement of a turn's end.
    MappingRow {
        family: COPILOT,
        event: "userPromptSubmitted",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: true,
        },
    },
    // "The main agent finishes a turn." A boundary, never a wait.
    MappingRow {
        family: COPILOT,
        event: "agentStop",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::Hook,
            begins_turn: false,
        },
    },
    // "The session terminates."
    //
    // **`ClearReason::SessionEnd` and not the `Hook` the evidence's own column suggested**, which
    // is the one place these rows depart from that table and is a departure about *this* build
    // rather than about upstream. The reason is a word in the trace, `SessionEnd` is the word Claude
    // Code's identical event already writes, and two families spelling one sentence two ways would
    // make the trace harder to read for no gain.
    MappingRow {
        family: COPILOT,
        event: "sessionEnd",
        kind: WaitKind::Permission,
        id: IdSource::None,
        action: MappedAction::Clear {
            class: ClearClass::Boundary,
            scope: ClearScope::All,
            reason: ClearReason::SessionEnd,
            begins_turn: false,
        },
    },
];

/// **The other lane**: events that say a turn ended.
///
/// They mint no episode, take no place in the queue and never raise `grounds` — red line 14 — so
/// they are a table of their own rather than a third variant of [`MappedAction`]. What they get is
/// the event door of §11.7: one decision per turn, re-armed by your next prompt.
///
/// `Via` is the field that keeps this table worth having. Four sources say the same sentence, and
/// telling them apart in the trace is how "did the adapter actually install?" becomes a question
/// with an answer.
pub(crate) const TURN_END: &[TurnEnd] = &[
    // **The one row that can quote.** `Stop`'s payload carries `transcript_path`, and the file it
    // names ends with what the agent just said — which is the only place in this family's whole
    // interface that sentence exists. See [`Words::Transcript`].
    TurnEnd {
        family: CLAUDE_CODE,
        event: "Stop",
        via: Via::Stop,
        words: Words::Transcript("transcript_path"),
        // The same payload names the session the turn ended in and the folder it is filed under
        // (row 195): `claude --resume <session_id>` in `cwd` brings it back.
        resume: Resume::Fields {
            id: "session_id",
            cwd: "cwd",
            // Claude Code's payload names no client: a nested headless `claude -p` is not told
            // apart from the pane's own agent (a named limit, `docs/DESIGN.md` 2026-11-02).
            only_client: None,
        },
        nowhere: Nowhere::Says,
    },
    // **And this one deliberately cannot**, though its payload names the same file. A turn that
    // ended in failure did not end on the sentence the transcript ends with: that sentence is from
    // before whatever went wrong, and quoting it would put words in an agent's mouth about a turn
    // it never finished. `Turn finished` is the honest thing to say about a turn that did not.
    TurnEnd {
        family: CLAUDE_CODE,
        event: "StopFailure",
        via: Via::StopFailure,
        words: Words::None,
        // Its hook is spawned without the payload (`args_for`): a turn that failed is followed by
        // the next `Stop`, which names the same session.
        resume: Resume::None,
        nowhere: Nowhere::Says,
    },
    // **codex's `Stop` hook**, which since 0.4.10 (plan row 69) is the entry Folio installs for
    // codex 0.148 and later. Its request is quoted from upstream at `rust-v0.166.0`
    // (`codex-rs/hooks/src/events/stop.rs`, `stop.command.input.schema.json`): `session_id`,
    // `turn_id`, `transcript_path`, `cwd`, `hook_event_name`, `model`, `permission_mode`,
    // `stop_hook_active` and `last_assistant_message`, the last being the sentence itself.
    TurnEnd {
        family: CODEX,
        event: "stop",
        via: Via::Stop,
        words: Words::Field("last_assistant_message"),
        // `codex resume <session_id>` in `cwd` brings the session back.
        resume: Resume::Fields {
            id: "session_id",
            cwd: "cwd",
            // The hook's request names no client, unlike `notify`'s: a nested `codex exec` the
            // pane's codex started is not told apart from the pane's own session, the limit
            // Claude Code's `claude -p` already has (`docs/DESIGN.md` 2026-11-04).
            only_client: None,
        },
        // codex runs its hooks in every session, in a Folio pane or not, and shows a hook that
        // exited non-zero as failed: a turn that ended where nobody is watching is not a failure.
        nowhere: Nowhere::Quiet,
    },
    // codex's `notify` program, whose only observed `type` is `agent-turn-complete` — and which the
    // survey found **silent** while a real approval box was on screen. It says "I have finished
    // talking", which is exactly the sentence this block refuses to promote.
    //
    // **It also says what was said**, and that has been in the recording since the day it was made:
    // `evidence-cli-survey-2026-08-25.md` line 214 has the payload verbatim, `last-assistant-message`
    // and all. The installer already ends codex's `notify` array on `--json`, so the payload has
    // been arriving at the verb since that slice shipped with nothing reading it.
    TurnEnd {
        family: CODEX,
        event: "agent-turn-complete",
        via: Via::Notify,
        words: Words::Field("last-assistant-message"),
        // The recording's payload carries `thread-id` and `cwd` (row 195): `codex resume
        // <thread-id>` brings the session back.
        resume: Resume::Fields {
            id: "thread-id",
            cwd: "cwd",
            // The same payload says which client ran the turn (`"client":"codex-tui"` in the
            // recording): a `codex exec` an agent in the pane started is not the pane's session.
            only_client: Some(("client", "codex-tui")),
        },
        nowhere: Nowhere::Says,
    },
    // pi's whole contribution. "Fires only once a run fully settles."
    TurnEnd {
        family: PI,
        event: "agent_settled",
        via: Via::AgentSettled,
        words: Words::None,
        resume: Resume::None,
        nowhere: Nowhere::Says,
    },
    // copilot's, and the only one of its thirteen hook events that says a turn is over: "The main
    // agent finishes a turn." Its payload's `stopReason` is quoted as the single value `"end_turn"`.
    // In both tables for `Stop`'s reason, which the header states.
    //
    // **`Words::None` although its payload has a `transcriptPath`**, and this is the column's own
    // rule rather than an omission: what is at the end of that file has not been quoted from
    // upstream anywhere, and a reader written to Claude Code's shape and pointed at a format nobody
    // has read would either find nothing or find the wrong line. The day the format is quoted, this
    // is one word.
    TurnEnd {
        family: COPILOT,
        event: "agentStop",
        via: Via::Stop,
        words: Words::None,
        // copilot has a resume command (`copilot --resume <id>`) and its payload a `sessionId`; it
        // lands vendor by vendor, from its own verified facts, as a row in `agent_resume::VENDORS`.
        resume: Resume::None,
        nowhere: Nowhere::Says,
    },
];

/// One row of [`TURN_END`]: an event that says a turn is over, and where its last sentence is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TurnEnd {
    pub(crate) family: &'static str,
    pub(crate) event: &'static str,
    /// Which of the two doors this arrival knocks on, and what the trace records it as.
    pub(crate) via: Via,
    /// Where the words are, when there are any.
    pub(crate) words: Words,
    /// Where the session this turn ended in is named, when the family names one this build can
    /// resume (0.4.9 plan row 195).
    pub(crate) resume: Resume,
    /// What the verb's exit says when there is nowhere to say it: no Folio pane, or no window
    /// behind it any more.
    pub(crate) nowhere: Nowhere,
}

/// **The verb's exit when a turn ended where no Folio window can hear it** (0.4.10 plan row 69).
///
/// The verb exits 1 there, and for a hook only Folio installs, run only from Folio's panes, that is
/// a fact worth a status line. A program that runs its hooks in every session it ever starts, in a
/// pane or not, and shows a non-zero exit as a failed hook, reads the same 1 as something gone
/// wrong in every session started outside Folio — which nothing did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Nowhere {
    /// Exit 1: the hook says it reached nobody.
    Says,
    /// Exit 0: a turn that ended where nobody is watching is not a failure.
    Quiet,
}

/// **Where a turn-end payload names its session and its folder** — the third declared field the
/// attention wire may carry (`crate::agent_resume`).
///
/// Declared per row for [`Words`]'s reason: the families spell the same two facts differently
/// (`session_id` beside `thread-id`), and a build that went looking for an id in whatever arrived
/// would one day hand a vendor's resume command somebody else's string.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Resume {
    /// The row names no session.
    None,
    /// The payload's top-level `id` field is the vendor's session id and `cwd` its folder.
    /// `only_client`, when declared, is a field naming the client that ran the turn and the value
    /// the vendor's interactive client gives it: a payload whose field says any other client names
    /// no session this pane can resume (row 195, review F1). Nor does a payload without the field
    /// (re-review RN1): the survey's recording of the interactive client carries it.
    Fields {
        id: &'static str,
        cwd: &'static str,
        only_client: Option<(&'static str, &'static str)>,
    },
}

impl Resume {
    /// Whether this row names a session — which, like [`Words::are_somewhere`], is also whether
    /// its hook needs a payload at all.
    #[must_use]
    pub(crate) fn is_declared(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// **Where a turn's last sentence is to be found**, declared per row (§12.1 R1's fifth column).
///
/// Declared and never inferred, for the reason every other column here is: two families put the
/// same thing in differently-named fields, and a build that went looking for `message` in whatever
/// arrived would one day quote a tool name, a file path or a prompt into somebody's desktop. A row
/// that has not had its source quoted from upstream says [`Words::None`] and the toast says what it
/// always said.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Words {
    /// Nowhere. The event reports that a turn ended and says nothing about what was said in it.
    None,
    /// **The payload's own field holds the sentence.** codex's `last-assistant-message`.
    Field(&'static str),
    /// **The payload's field names a JSONL transcript**, and the sentence is the lede of the last
    /// message in it that the main agent wrote — see [`crate::attention_words::transcript_lede`].
    ///
    /// The shape read is Claude Code's own (`type`, `isSidechain`, `message.content`). A family
    /// whose transcript is written differently gets a variant of its own, at compile time, rather
    /// than this one and a hope.
    Transcript(&'static str),
}

impl Words {
    /// Whether this row has anywhere to look — which is also whether its hook needs a payload at
    /// all, and therefore what the installer's command line says (`attention_hooks::command_for_on`).
    #[must_use]
    pub(crate) fn are_somewhere(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// The row a `<family>:<event>` names, if this build knows one.
#[must_use]
pub(crate) fn row(
    rows: &'static [MappingRow],
    family: &str,
    event: &str,
) -> Option<&'static MappingRow> {
    rows.iter()
        .find(|row| row.family == family && row.event == event)
}

/// Whether a `<family>:<event>` is one of the turn-end announcements.
#[must_use]
pub(crate) fn turn_end(family: &str, event: &str) -> Option<Via> {
    turn_end_row(family, event).map(|row| row.via)
}

/// The same lookup, whole — for the one caller that needs the row's other columns.
///
/// A wrapper rather than a second scan, so that "is this a turn end" and "where are its words"
/// can never come to disagree about which row they are reading.
#[must_use]
pub(crate) fn turn_end_row(family: &str, event: &str) -> Option<&'static TurnEnd> {
    TURN_END
        .iter()
        .find(|row| row.family == family && row.event == event)
}

/// **The third table: events that only happen while a turn is running** (0.4.10 plan row 75).
///
/// The tab's blue dot says *finished, and you have not looked* (DESIGN §7.1.5b). For a pane whose
/// program is an agent, "finished" is the end of a turn ([`TURN_END`]), and a turn that has started
/// again since is work in flight, which outranks a finished claim (D35). The start of a turn is
/// already declared — a clear whose `begins_turn` is true. What is declared here is the rest of the
/// evidence that a turn is under way: an arrival that cannot happen between turns, because it is
/// the agent's own work reporting in. Claude Code's hooks reference says `UserPromptSubmit` also
/// fires on turns Claude Code starts on its own (a `/loop` iteration, a background subagent
/// reporting back) and is silent about others; these rows are what is heard of a turn whose start
/// no hook announced.
///
/// **A separate table, for [`TURN_END`]'s reason.** These rows are clears on the queue lane as
/// well, and what they mean there — a receipt, a kind's own boundary — is a different sentence
/// from "the agent is working". A column on [`ROWS`] would ask every row the question, including
/// the waits, and a wait is not evidence of a running turn: `Notification.agent_needs_input` is a
/// *background* session asking, and a quota wait is an agent standing still. Every row here names
/// an event [`ROWS`] carries, so it is installed wherever the clears are — pinned below.
///
/// **What is not here.** `SessionEnd` / `sessionEnd` (a session ending is not a turn running),
/// `Notification.agent_completed` (a background session finished, not this pane's turn) and
/// `Notification.quota_auto_resume_disabled` (the agent stays stopped). codex and pi contribute
/// nothing: neither has an installed row that is heard inside a turn or says one began, so their
/// panes are read by their turns' ends alone — codex's `Stop` hook (`stop`) or `notify`'s
/// `agent-turn-complete`, pi's `agent_settled` — and a dot one of them earned while the user was
/// away stays through its next turn, until that turn ends or the pane is looked at (a named limit,
/// `docs/DESIGN.md` 2026-11-06).
pub(crate) const TURN_WITHIN: &[TurnWithin] = &[
    // "Runs immediately after a tool completes successfully."
    TurnWithin {
        family: CLAUDE_CODE,
        event: "PostToolUse",
    },
    // "Runs after a user responds to an MCP elicitation."
    TurnWithin {
        family: CLAUDE_CODE,
        event: "ElicitationResult",
    },
    TurnWithin {
        family: CLAUDE_CODE,
        event: "Notification.elicitation_complete",
    },
    TurnWithin {
        family: CLAUDE_CODE,
        event: "Notification.elicitation_response",
    },
    // The quota reset and the agent carried on by itself: a turn is running.
    TurnWithin {
        family: CLAUDE_CODE,
        event: "Notification.quota_auto_resume_fired",
    },
];

/// One row of [`TURN_WITHIN`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TurnWithin {
    pub(crate) family: &'static str,
    pub(crate) event: &'static str,
}

/// **What one arrival says about the pane's turn** — read off the three tables and nothing else
/// (0.4.10 plan row 75). [`crate::agent_turns`] is what the pane does with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TurnStep {
    /// A turn ended ([`TURN_END`]).
    Ended,
    /// A turn began: a clear that declares `begins_turn`.
    Began,
    /// The agent's own work reported in from inside a turn ([`TURN_WITHIN`]).
    Within,
}

/// The [`TurnStep`] a `<family>:<event>` is, if it is one.
///
/// The end is asked first, and the order is the declaration rather than a preference: `Stop` is a
/// clear in [`ROWS`] and a turn's end in [`TURN_END`], and of those two sentences only the second is
/// about the turn.
#[must_use]
pub(crate) fn turn_step(family: &str, event: &str) -> Option<TurnStep> {
    if turn_end_row(family, event).is_some() {
        return Some(TurnStep::Ended);
    }
    if let Some(MappedAction::Clear {
        begins_turn: true, ..
    }) = row(ROWS, family, event).map(|row| row.action)
    {
        return Some(TurnStep::Began);
    }
    TURN_WITHIN
        .iter()
        .any(|row| row.family == family && row.event == event)
        .then_some(TurnStep::Within)
}

/// **The fourth table: where an agent's session begins and ends** (0.4.11 plan row 19).
///
/// A pane learned its agent's session only from a turn's end ([`TURN_END`]'s `resume`), so an
/// agent started by hand, or moved to another conversation with `/resume`, had no record until its
/// first turn ended, and a restart before then brought back a plain shell. Claude Code says both
/// edges as hook events, measured on 2.1.332 (the row's investigation report §3): `SessionStart`
/// at a start, a `--resume` and an in-session `/resume`, a `/clear` and a compaction, each naming
/// the session it is now in; `SessionEnd` when the session ends, saying why. A resume of an id
/// Claude Code does not know fires no `SessionStart`, and only `SessionEnd` with `other`.
///
/// **A table of its own, for [`TURN_END`]'s reason.** These say what session the agent is in,
/// which is neither a wait nor a turn: a start is no turn's beginning (nobody has said anything
/// yet), and an end is no turn's end. `SessionEnd` is also a clear in [`ROWS`], the same double
/// filing `Stop` has: as a clear it ends every wait the pane held, and here it says whose act the
/// end was.
pub(crate) const SESSION_EDGES: &[SessionEdge] = &[
    // "Runs when Claude Code starts a new session or resumes an existing session", with `source`
    // `startup`, `resume` (`--resume`, `--continue`, `/resume`), `clear`, `compact` or `fork`, and
    // the common fields `session_id` and `cwd` (code.claude.com/docs/en/hooks, SessionStart). Every
    // source names the session the agent is in from now on, so each is read the one way: a new id
    // (`/clear`, `/resume`, a fork) replaces the pane's, and the same id (a compaction) changes
    // nothing. A start whose payload carries the common `agent_id` ("Unique identifier for the
    // subagent or in-process teammate the hook fires in") is a subagent's or a teammate's, not
    // the pane's agent's, and names no session of the pane's.
    SessionEdge {
        family: CLAUDE_CODE,
        event: "SessionStart",
        edge: Edge::Start {
            resume: Resume::Fields {
                id: "session_id",
                cwd: "cwd",
                only_client: None,
            },
            nested: Some("agent_id"),
        },
        nowhere: Nowhere::Says,
    },
    // "Runs when a Claude Code session ends", its `reason` one of `clear` ("Session cleared with
    // `/clear` command"), `resume` ("Session switched via interactive `/resume`"), `logout`,
    // `prompt_input_exit` ("User exited while prompt input was visible") and `other`. Measured: a
    // typed `/exit` says `prompt_input_exit`, a `/resume` says `resume` and is followed by the
    // picked session's `SessionStart`, and a refused resume says `other`. `logout` was not
    // measured, and `other` is also what an end nobody chose says: neither is declared.
    SessionEdge {
        family: CLAUDE_CODE,
        event: "SessionEnd",
        edge: Edge::End {
            id: "session_id",
            reason: "reason",
            left: &["prompt_input_exit"],
            moved: &["clear", "resume"],
        },
        nowhere: Nowhere::Says,
    },
    // **codex's `SessionStart` hook**, quoted from upstream at `rust-v0.166.0`
    // (`codex-rs/hooks/schema/generated/session-start.command.input.schema.json`): `session_id`,
    // `cwd`, `source` (`startup`, `resume`, `clear`, `compact`, `fork`), `model`,
    // `permission_mode`, `transcript_path` and `hook_event_name`, all required. At `rust-v0.148.0`,
    // the first codex Folio installs a hook on, the schema has the same fields and its `source`
    // has no `fork` yet; `source` is not read. `session_id` is the thread `codex resume <id>`
    // takes, as its `Stop` hook's is. A subagent's start carries its parent's session id (codex's
    // hooks page: "Subagent hooks use the parent session id"), so it names the pane's own session
    // and needs no guard.
    SessionEdge {
        family: CODEX,
        event: "session-start",
        edge: Edge::Start {
            resume: Resume::Fields {
                id: "session_id",
                cwd: "cwd",
                only_client: None,
            },
            nested: None,
        },
        // codex runs its hooks in every session and shows a non-zero exit as a failed hook, as it
        // does for its `Stop`.
        nowhere: Nowhere::Quiet,
    },
];

/// One row of [`SESSION_EDGES`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SessionEdge {
    pub(crate) family: &'static str,
    pub(crate) event: &'static str,
    pub(crate) edge: Edge,
    /// What the verb's exit says when there is nowhere to say it ([`Nowhere`]).
    pub(crate) nowhere: Nowhere,
}

/// **Which edge of a session one row is, and where its payload says what.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Edge {
    /// The session begins, and the payload names it as a turn end's does (`resume`). `nested`
    /// names the payload field whose presence says the start is a subagent's or a teammate's
    /// inside the pane's agent, which names no session of the pane's.
    Start {
        resume: Resume,
        nested: Option<&'static str>,
    },
    /// The session ends: `id` names it, and `reason` says why, in the vendor's words. `left` are
    /// the reasons that are the person leaving the agent, which then exits; `moved` the reasons
    /// that are the person moving the agent to another session, which runs on. Any other reason
    /// is said by nobody this build knows of — the system's end among them — and ends nothing.
    End {
        id: &'static str,
        reason: &'static str,
        left: &'static [&'static str],
        moved: &'static [&'static str],
    },
}

/// **Whose act a session's end was**, as the verb read it off the payload's declared reason, and
/// as it crosses the wire (`attention_wire::Message::ended`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SessionEnded {
    /// The person left the agent (`/exit`): it is exiting.
    Left,
    /// The person moved the agent to another session (`/clear`, `/resume`): it runs on, and the
    /// next session's start names where.
    Moved,
}

impl SessionEnded {
    /// The word it crosses the wire as.
    #[must_use]
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Moved => "moved",
        }
    }

    /// The value a wire word names, or `None` for a word this build does not write.
    #[must_use]
    pub(crate) fn of_word(word: &str) -> Option<Self> {
        [Self::Left, Self::Moved]
            .into_iter()
            .find(|ended| ended.word() == word)
    }
}

/// **What one arrival says about the pane's agent's session** — read off [`SESSION_EDGES`] and
/// what the verb sent, and nothing else. [`crate::agent_resume::hook_line`] is what the registry
/// hears of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SessionStep {
    /// The session began.
    Started,
    /// The person ended it ([`SessionEnded`]).
    Ended(SessionEnded),
    /// It ended, and nothing declared said by whom: the system's end, a resume the vendor refused,
    /// or a hook written before its payload was read.
    EndedUnsaid,
}

/// The [`SESSION_EDGES`] row a `<family>:<event>` names, if this build knows one.
#[must_use]
pub(crate) fn session_edge(family: &str, event: &str) -> Option<&'static SessionEdge> {
    SESSION_EDGES
        .iter()
        .find(|row| row.family == family && row.event == event)
}

/// **Where a `<family>:<event>`'s payload names the session the agent is in** — a turn end's
/// declared [`Resume`], or a session start's — and `Resume::None` for every other event.
#[must_use]
pub(crate) fn names_a_session(family: &str, event: &str) -> Resume {
    match (turn_end_row(family, event), session_edge(family, event)) {
        (Some(end), _) if end.resume.is_declared() => end.resume,
        (
            _,
            Some(SessionEdge {
                edge: Edge::Start { resume, .. },
                ..
            }),
        ) => *resume,
        _ => Resume::None,
    }
}

/// **Whether a `<family>:<event>`'s hook needs its payload at all**: a turn end with words or a
/// session to read, or either edge of a session. What the installer's command line says
/// (`attention_hooks::args_for`).
#[must_use]
pub(crate) fn reads_a_payload(family: &str, event: &str) -> bool {
    turn_end_row(family, event).is_some_and(|row| row.words.are_somewhere())
        || names_a_session(family, event).is_declared()
        || session_edge(family, event).is_some()
}

/// **The verb's exit when there is nowhere to say it**, as the event's turn-end or session-edge
/// row declares; `None` for an event neither table holds.
#[must_use]
pub(crate) fn nowhere_of(family: &str, event: &str) -> Option<Nowhere> {
    turn_end_row(family, event)
        .map(|row| row.nowhere)
        .or_else(|| session_edge(family, event).map(|row| row.nowhere))
}

/// **R2, made a function**: the rows one machine actually has installed.
///
/// A kind that has a primary row keeps only its primary; a kind that has none keeps its fallbacks.
/// The catalogue holds both because *this build* supports both, and the machine in front of us
/// supports one — which is a question for the program itself, not for a version number. The
/// installer answers it by asking (see `attention_hooks`), and hands the answer here.
///
/// `has_primary` is the caller's answer for one `(family, kind)`. Answering `false` for a family
/// whose upstream does have the event is not a correctness failure, only a six-second one.
pub(crate) fn installed_rows(
    rows: &'static [MappingRow],
    family: &str,
    has_primary: impl Fn(WaitKind) -> bool,
) -> Vec<MappingRow> {
    rows.iter()
        .filter(|row| row.family == family)
        .filter(|row| match row.action {
            MappedAction::Wait { tier } => match tier {
                Tier::Primary => has_primary(row.kind),
                Tier::Fallback => !has_primary(row.kind),
            },
            MappedAction::Clear { .. } => true,
        })
        .copied()
        .collect()
}

/// What one arrived message does to the ledger.
///
/// The whole of the per-family logic, and there is none: a row declares its verb, its kind, its
/// class and where its identifier lives, and this reads the declaration. `id` is whatever the
/// payload gave for the row's declared path — `None` when the row declares none, which today is
/// every row. `owner` is whose the line is, as the registry placed it (A4; the session-identity
/// note's §2.9): the wait it raises is that owner's, and the clear it makes reaches only that
/// owner's waits — a `ClearScope::All` is all of *that owner's*.
#[must_use]
pub(crate) fn event_for(
    installed: &[MappingRow],
    row: &MappingRow,
    id: Option<&str>,
    owner: WaitOwner,
) -> Event {
    let mode = kind_mode(installed, row.family, row.kind);
    match row.action {
        MappedAction::Wait { .. } => Event::StrongWait {
            owner,
            slot: row.slot(mode, id),
        },
        MappedAction::Clear {
            class,
            scope,
            reason,
            begins_turn,
        } => Event::StrongClear {
            owner,
            selector: selector(row, mode, scope, id),
            class,
            reason,
            begins_turn,
        },
    }
}

fn selector(row: &MappingRow, mode: Mode, scope: ClearScope, id: Option<&str>) -> ClearSelector {
    match scope {
        ClearScope::All => ClearSelector::All,
        ClearScope::ThisKind => match row.slot(mode, id) {
            WaitSlot::Keyed { kind, key } => ClearSelector::Key { kind, key },
            WaitSlot::Level(kind) => ClearSelector::Kind(kind),
        },
    }
}

/// The transport every row of [`ROWS`] and [`TURN_END`] arrives over.
///
/// A constant rather than a column, because it is a property of *those* tables: they are hook
/// events and a hook event reaches us one way. The other lane is [`OSC_ROWS`] below, and it is a
/// second table rather than a column here for exactly the reason this comment predicted before it
/// existed — a sequence a program writes down its own tty and a message an upstream hook posts
/// through a pipe have no field in common but the level they are worth.
pub(crate) const PIPE_TRANSPORT: Transport = Transport::Pipe;

// ---------------------------------------------------------------------------
// The other lane: what a program writes down its own tty
// ---------------------------------------------------------------------------

/// **One arrival on the OSC lane, spelled the way `bt-term` reports it.**
///
/// Deliberately the two upstream types themselves rather than a third spelling of them: this is
/// the seam where *the bytes* meet *the ledger*, and a private copy of "which sequence was it"
/// would be a copy that could fall behind the parser without anything failing to compile.
///
/// **The parser has no opinion about any of this.** `bt-term` says `Yes`, or `Osc777`, and stops
/// there; what a `Yes` is *worth* is the row below, which is data — so a family whose level is
/// argued over is a row somebody edits, not a `match` somebody adds a branch to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OscArrival {
    /// `OSC 1337;RequestAttention=`, iTerm2's sequence and its spelling.
    Request(AttentionRequest),
    /// A desktop notification: `OSC 9`, `OSC 777;notify`, or kitty's `OSC 99`.
    Notification(NotificationSource),
}

/// One row of the OSC lane: an arrival, and the level it is worth.
///
/// Two columns and not four. The pipe lane's other two — an identifier and a tier — answer
/// questions this lane cannot ask: nothing on the wire says *which* request a sequence is about
/// (§11.4's association key is an endpoint's, and red line 13 keeps it there), and there is no
/// second layer of the same event to displace. A row here declares the one thing that is genuinely
/// a decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct OscRow {
    pub arrival: OscArrival,
    pub credential: Credential,
}

/// **Every arrival this lane can carry, and what each is worth** (`attention` plan §11.6).
///
/// The table is total over both upstream enums and the pin below says so: an arrival with no row
/// is a sequence the ledger has no level for, and *silently having no level* is how `OSC 9` spent
/// this plan's first three drafts — recognised by the parser, raising a toast, and absent from
/// every discussion of what counts as evidence because it had no name in the table.
///
/// **No row here is [`Credential::Strong`], and none ever can be.** "A program is blocked on your
/// input" is a sentence no OSC sequence in existence can say — iTerm2's `RequestAttention` says a
/// program *wants* you, which is a weaker thing, and promoting it would be the exact substitution
/// this whole block was opened to undo (the bell, read as "it is waiting for you"). The strong tier
/// has one producer and it is the pane's own endpoint.
pub(crate) const OSC_ROWS: &[OscRow] = &[
    // The weak tier, and the only two members it will ever have: a standing request, and the
    // program taking it back. `yes`/`no` being a *pair* is the whole reason this sequence was
    // chosen over the four alternatives — a sentence that can be unsaid.
    OscRow {
        arrival: OscArrival::Request(AttentionRequest::Yes),
        credential: Credential::Weak,
    },
    OscRow {
        arrival: OscArrival::Request(AttentionRequest::No),
        credential: Credential::Weak,
    },
    // iTerm2's own third value, and by its own definition a one-shot. It takes the bell's path
    // inside `bt-term` and never reaches the ledger; the row exists so that "it is an event" is
    // written where the other two are, rather than inferred from an absence.
    OscRow {
        arrival: OscArrival::Request(AttentionRequest::Once),
        credential: Credential::Announced,
    },
    // The three notification sequences. Each is a *message* — it has words and no "off" — which is
    // what the event level means, and it is why a survey found codex reaching us over `OSC 9` and
    // pi over `OSC 777` without either of them ever being able to say "I am waiting".
    OscRow {
        arrival: OscArrival::Notification(NotificationSource::Osc9),
        credential: Credential::Announced,
    },
    OscRow {
        arrival: OscArrival::Notification(NotificationSource::Osc777),
        credential: Credential::Announced,
    },
    OscRow {
        arrival: OscArrival::Notification(NotificationSource::Osc99),
        credential: Credential::Announced,
    },
];

/// **Which sequence said it** (`attention` plan §13.2.2).
///
/// A function of the parser's own answer rather than a column on [`OSC_ROWS`], because it is not a
/// decision: `Via` is the *name* of the sequence and `NotificationSource` is the parser's name for
/// the same sequence. What §13.2.2 buys with it is that a turn end reported over `OSC 777` stops
/// being recorded as a bare bell — and "did the adapter actually install?" becomes a question the
/// trace answers, which is the whole reason the survey wanted the field.
#[must_use]
pub(crate) fn osc_via(source: NotificationSource) -> Via {
    match source {
        NotificationSource::Osc9 => Via::Osc9,
        NotificationSource::Osc777 => Via::Osc777,
        NotificationSource::Osc99 => Via::Osc99,
    }
}

/// **How a latched bell got here** (`attention` plan §13.2.2).
///
/// One latch, two producers, and this is the row that keeps them apart in the trace. A literal
/// `0x07` is the only thing that may be recorded as `bel` — `RequestAttention=once` takes the
/// bell's *path* by an explicit ruling (§10.8.4: one sentence, one implementation), and taking a
/// path is not the same as being the thing that made it.
#[must_use]
pub(crate) fn bell_provenance(rang: BellSource) -> (Transport, Via) {
    match rang {
        BellSource::Bel => (Transport::Bel, Via::Bel),
        BellSource::AttentionOnce => (OSC_TRANSPORT, Via::Osc1337),
    }
}

/// The transport every row of [`OSC_ROWS`] arrives over — the pipe lane's [`PIPE_TRANSPORT`], for
/// its reason exactly.
///
/// **`bel` is deliberately not reachable from here.** Only a literal `0x07` is a bell (§13.2.2),
/// and a sequence recorded as one would make the one fact the survey needs — whether a family is
/// reaching us over OSC or has been downgraded to a bare bell — unanswerable.
pub(crate) const OSC_TRANSPORT: Transport = Transport::Osc;

/// What one arrival on the OSC lane is worth, or `None` for one this build has no level for.
#[must_use]
pub(crate) fn osc_credential(arrival: OscArrival) -> Option<Credential> {
    OSC_ROWS
        .iter()
        .find(|row| row.arrival == arrival)
        .map(|row| row.credential)
}

/// **The program's own words**, for the one place they may be borrowed (§11.6 rule 2).
///
/// The body, unless the whole message was the title: `OSC 777;notify;<title>` with no body is a
/// message and its words are that title. Nothing is composed here and nothing can be — a
/// notification carrying neither field is never built, because `bt-term` refuses to call one a
/// message, so this answers `None` only for the empty-bodied `OSC 9` that cannot exist.
#[must_use]
pub(crate) fn announced_words(notification: &TerminalNotification) -> Option<&str> {
    if notification.body.is_empty() {
        notification.title.as_deref()
    } else {
        Some(&notification.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::duplicated_tier;

    fn claude_installed(primary: bool) -> Vec<MappingRow> {
        installed_rows(ROWS, CLAUDE_CODE, |_| primary)
    }

    /// PIN (`attention` plan §13.2.2, gate ⑱②) — **only a literal `0x07` is recorded as a bell,
    /// and every sequence names itself.**
    ///
    /// The whole reason `src=` and `via=` were split into two fields. The survey's second ask
    /// upstream is "stop letting codex fall back to a bare bell", and the way anybody finds out
    /// whether that landed on a given machine is by reading this pair out of the trace. A build
    /// that wrote `src=bel` for a fact that arrived as `OSC 777` would make the answer say the
    /// opposite of the truth on exactly the machines where the adapter *is* working.
    ///
    /// MUTATIONS: answer `Transport::Bel` for the `once` arm and gate ⑱② goes red on the one
    /// sequence that shares the bell's *path*; answer one `Via` for all three notification
    /// sequences and four upstream families become indistinguishable in the file whose job is
    /// telling them apart.
    #[test]
    fn every_arrival_names_its_own_transport_and_only_a_bare_bell_is_a_bell() {
        assert_eq!(
            bell_provenance(BellSource::Bel),
            (Transport::Bel, Via::Bel),
            "the one thing that is a bell"
        );
        assert_eq!(
            bell_provenance(BellSource::AttentionOnce),
            (Transport::Osc, Via::Osc1337),
            "it takes the bell's path by a ruling about implementations, and that is not the \
             same as being one"
        );
        let named = [
            (NotificationSource::Osc9, Via::Osc9),
            (NotificationSource::Osc777, Via::Osc777),
            (NotificationSource::Osc99, Via::Osc99),
        ];
        for (source, via) in named {
            assert_eq!(osc_via(source), via);
            assert_eq!(
                OSC_TRANSPORT,
                Transport::Osc,
                "no sequence on this lane may be recorded as a bell"
            );
        }
        // Four values, four names: `via=` is what tells one upstream family from another when they
        // all say the same sentence.
        let mut spelled: Vec<String> = named
            .iter()
            .map(|(_, via)| via.to_string())
            .chain([Via::Osc1337.to_string(), Via::Bel.to_string()])
            .collect();
        spelled.sort_unstable();
        let count = spelled.len();
        spelled.dedup();
        assert_eq!(
            spelled.len(),
            count,
            "two arrivals spelled the same: {spelled:?}"
        );
    }

    /// **R2's red form.** Installing both layers of one kind is the defect, and the catalogue is
    /// deliberately capable of it — so the assertion that matters is that the *installed* set never
    /// is, and that the checker would have caught it if it were.
    #[test]
    fn one_kind_gets_one_tier_and_the_catalogue_alone_would_not() {
        let both = ROWS
            .iter()
            .filter(|row| row.family == CLAUDE_CODE)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(
            duplicated_tier(&both),
            Some((CLAUDE_CODE, WaitKind::Permission)),
            "the catalogue holds both layers of `permission`, and a checker that could not see \
             that is a checker that would pass the configuration this rule exists to forbid"
        );
        for primary in [true, false] {
            assert_eq!(
                duplicated_tier(&claude_installed(primary)),
                None,
                "an installed configuration must never carry two layers of one kind"
            );
        }
    }

    /// A machine with the zero-delay events installs those and not the six-second ones.
    #[test]
    fn the_primary_layer_displaces_the_fallback_and_nothing_else() {
        let modern = claude_installed(true);
        let older = claude_installed(false);
        let names = |rows: &[MappingRow]| {
            rows.iter()
                .filter(|row| row.is_wait())
                .map(|row| row.event)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&modern),
            [
                "PermissionRequest",
                "Elicitation",
                "Notification.agent_needs_input",
                "Notification.quota_auto_resume_stale",
            ]
        );
        assert_eq!(
            names(&older),
            [
                "Notification.permission_prompt",
                "Notification.elicitation_dialog",
                "Notification.elicitation_url_dialog",
            ],
            "a kind whose only layer is primary has no fallback to fall back to, and must simply \
             not be installed on a build that lacks it"
        );
        // The clears are the same either way: they are not tiered, and a machine that gets its
        // waits late still has to get out of them.
        let clears = |rows: &[MappingRow]| {
            rows.iter()
                .filter(|row| !row.is_wait())
                .map(|row| row.event)
                .collect::<Vec<_>>()
        };
        assert_eq!(clears(&modern), clears(&older));
    }

    /// **Every kind runs on the level path today, and the table says so out loud** (§12.1.6).
    #[test]
    fn no_kind_claims_an_identifier_it_has_not_been_shown() {
        for (family, kind) in [
            (CLAUDE_CODE, WaitKind::Permission),
            (CLAUDE_CODE, WaitKind::Elicitation),
            (CLAUDE_CODE, WaitKind::Agent),
            (CLAUDE_CODE, WaitKind::Quota),
            (CODEX, WaitKind::Permission),
            (COPILOT, WaitKind::Permission),
            (COPILOT, WaitKind::Elicitation),
        ] {
            let installed = installed_rows(ROWS, family, |_| true);
            assert_eq!(
                kind_mode(&installed, family, kind),
                Mode::Level,
                "{family}/{kind} claims an identifier; a path may only be written from a verbatim \
                 quotation of the upstream payload"
            );
        }
    }

    /// **Where a sentence may be quoted from is a column, and it is closed.**
    ///
    /// Three rows of two families declare a source today and the other three declare none, and
    /// this walks the whole table rather than the three — because the failure this is about is not
    /// a row that says the wrong thing, it is a row that ends up saying *something* when nobody
    /// decided it should.
    /// A `Words` inherited by a family whose payload was never read would put a tool name, a file
    /// path or a prompt on somebody's desktop.
    #[test]
    fn only_the_rows_that_were_quoted_from_upstream_may_quote() {
        let words = |family: &str, event: &str| turn_end_row(family, event).map(|row| row.words);
        assert_eq!(
            words(CLAUDE_CODE, "Stop"),
            Some(Words::Transcript("transcript_path")),
            "the field Claude Code's `Stop` payload names its transcript with"
        );
        assert_eq!(
            words(CODEX, "agent-turn-complete"),
            Some(Words::Field("last-assistant-message")),
            "the field codex's `notify` payload has carried since the survey recorded it"
        );
        assert_eq!(
            words(CODEX, "stop"),
            Some(Words::Field("last_assistant_message")),
            "the field codex's `Stop` hook request names the sentence with, at rust-v0.166.0"
        );
        // Everything else, named one by one so that adding a source is a line typed on purpose.
        for silent in [
            (CLAUDE_CODE, "StopFailure"),
            (PI, "agent_settled"),
            (COPILOT, "agentStop"),
        ] {
            assert_eq!(
                words(silent.0, silent.1),
                Some(Words::None),
                "{}:{} has had no source quoted from upstream and must quote nothing",
                silent.0,
                silent.1
            );
        }
        assert_eq!(
            TURN_END
                .iter()
                .filter(|row| row.words.are_somewhere())
                .count(),
            3,
            "three rows can quote; a fourth is a decision, not a refactor"
        );
        // **A row that only ever raises a wait has nowhere to declare a source**, because this is
        // the announcement lane's table and it is not on it. That is red line 14 read from the
        // other side: a sentence is lent to an announcement and never to a request.
        // `PermissionRequest` is the row it would be most tempting to give words to, and it cannot
        // be given any — there is no field on it to write them in.
        assert_eq!(words(CLAUDE_CODE, "PermissionRequest"), None);
        assert!(
            row(ROWS, CLAUDE_CODE, "Stop").is_some_and(|row| !row.is_wait()),
            "`Stop` is on both tables, and its queue-lane half is a clear — a wait that also \
             announced would be the promotion this block exists to refuse"
        );
    }

    /// **The turn's end is never a wait**, in either table, for any family.
    #[test]
    fn nothing_that_ends_a_turn_is_mapped_to_a_wait() {
        for end in TURN_END {
            let mapped = row(ROWS, end.family, end.event);
            assert!(
                mapped.is_none_or(|row| !row.is_wait()),
                "{}:{} ends a turn and must not also raise a wait",
                end.family,
                end.event
            );
        }
        // And the two spellings a survey would be tempted by are absent entirely.
        for tempting in [
            "Notification.idle_prompt",
            "Notification.auth_success",
            "SubagentStop",
            "PreToolUse",
        ] {
            assert!(
                row(ROWS, CLAUDE_CODE, tempting).is_none(),
                "{tempting} is on the closed list of things that never map to a wait"
            );
        }
    }

    /// The quota pair is the only `BoundaryKind`, and it must be one.
    #[test]
    fn only_a_wait_that_the_program_itself_ends_gets_past_the_watermark() {
        let boundary_kinds = ROWS
            .iter()
            .filter(|row| {
                matches!(
                    row.action,
                    MappedAction::Clear {
                        class: ClearClass::BoundaryKind,
                        ..
                    }
                )
            })
            .map(|row| row.event)
            .collect::<Vec<_>>();
        assert_eq!(
            boundary_kinds,
            [
                "Notification.quota_auto_resume_fired",
                "Notification.quota_auto_resume_disabled",
            ],
            "a source qualifies only if it *is* the exit and the kind cannot run two at once; \
             `agent_completed` is the near miss and it is a `Receipt`"
        );
    }

    /// A clear that can only name a kind selects a kind; one that can name a key selects the key.
    #[test]
    fn a_receipt_aims_as_narrowly_as_its_evidence_allows() {
        let installed = claude_installed(true);
        let post_tool_use = row(ROWS, CLAUDE_CODE, "PostToolUse").expect("row");
        assert_eq!(
            event_for(&installed, post_tool_use, Some("toolu_01"), WaitOwner::Pane),
            Event::StrongClear {
                owner: WaitOwner::Pane,
                selector: ClearSelector::Kind(WaitKind::Permission),
                class: ClearClass::Receipt,
                reason: ClearReason::Hook,
                begins_turn: false,
            },
            "an identifier offered by a payload must not be used by a kind that has not declared \
             one: half a kind on keys is the mixture that produces both failure directions at once"
        );
        // The same row with a declared path aims at the key — the upgrade §12.1.5 writes down,
        // exercised here so that taking the quotation is a data change and not a code change.
        let keyed = MappingRow {
            id: IdSource::Path("tool_use_id"),
            ..*post_tool_use
        };
        let keyed_wait = MappingRow {
            id: IdSource::Path("tool_use_id"),
            ..*row(ROWS, CLAUDE_CODE, "PermissionRequest").expect("row")
        };
        let upgraded = vec![keyed, keyed_wait];
        assert_eq!(
            event_for(&upgraded, &keyed, Some("toolu_01"), WaitOwner::Pane),
            Event::StrongClear {
                owner: WaitOwner::Pane,
                selector: ClearSelector::Key {
                    kind: WaitKind::Permission,
                    key: "toolu_01".to_owned(),
                },
                class: ClearClass::Receipt,
                reason: ClearReason::Hook,
                begins_turn: false,
            }
        );
    }

    /// Only a reply re-arms the announcement of a turn's end. `Stop` is the turn's end, not the
    /// start of the next one.
    #[test]
    fn the_only_event_that_begins_a_turn_is_the_one_where_you_speak() {
        let begins = ROWS
            .iter()
            .filter(|row| {
                matches!(
                    row.action,
                    MappedAction::Clear {
                        begins_turn: true,
                        ..
                    }
                )
            })
            .map(|row| (row.family, row.event))
            .collect::<Vec<_>>();
        assert_eq!(
            begins,
            [
                (CLAUDE_CODE, "UserPromptSubmit"),
                (CODEX, "user-prompt-submit"),
                (COPILOT, "userPromptSubmitted"),
            ]
        );
    }

    /// **The six candidates copilot's evidence refused, kept refused** (§4.5).
    ///
    /// Each of them is a name somebody reading the family's thirteen hook events would reach for,
    /// and each was taken out for a quoted reason the module header carries. A list is the only
    /// form the rule has — there is no value to check, only an absence to keep — and without it the
    /// absence is indistinguishable from an oversight, which is how `agent_idle` came back once
    /// already after §12.3 had withdrawn it.
    ///
    /// MUTATIONS: map `permissionRequest` to a wait and a signal hook sits on a synchronous deny
    /// gate; map `agent_idle` and a background subagent waiting for its *parent's* tool call reads
    /// as a person being waited on.
    #[test]
    fn the_candidates_copilots_own_evidence_refused_are_still_refused() {
        for refused in [
            "permissionRequest",
            "PermissionRequest",
            "notification.agent_idle",
            "notification.agent_completed",
            "notification.shell_completed",
            "notification.shell_detached_completed",
            "errorOccurred",
        ] {
            assert!(
                row(ROWS, COPILOT, refused).is_none(),
                "{refused} was kept out of the table by a quotation, and the quotation has not \
                 changed"
            );
            assert!(turn_end(COPILOT, refused).is_none(), "{refused}");
        }
        // And the two that *are* here are the two the `notification` hook can be narrowed to.
        let waits = ROWS
            .iter()
            .filter(|row| row.family == COPILOT && row.is_wait())
            .map(|row| row.event)
            .collect::<Vec<_>>();
        assert_eq!(
            waits,
            [
                "notification.permission_prompt",
                "notification.elicitation_dialog",
            ],
            "six subtypes arrive on one hook and exactly two of them are somebody being waited on"
        );
    }

    /// **copilot writes nothing on the OSC lane, and the table says so by holding no row for it.**
    ///
    /// The lane is keyed by sequence rather than by family, so "copilot has no rows here" cannot be
    /// asserted directly — what can be asserted is the shape of the finding that produced it: the
    /// only thing this family puts on a tty that the ledger hears is a bare `0x07`, and a bare
    /// `0x07` is [`Via::Bel`] for everybody. Reading that bell as a wait is the substitution this
    /// whole block exists to undo, and here it would be wrong twice over — upstream's own
    /// maintainer says the same byte carries permission prompts, plan approvals *and* agent
    /// completion.
    #[test]
    fn the_one_byte_copilot_puts_on_a_tty_is_a_bell_and_stays_one() {
        assert_eq!(
            bell_provenance(BellSource::Bel),
            (Transport::Bel, Via::Bel),
            "one beep(), two meanings, and no bit on the wire telling them apart"
        );
        // `OSC 9;4` is the one sequence this family would otherwise reach us with, and it is the
        // progress ring rather than a message — which is also the level it would be worth if the
        // terminal allowlist upstream keeps ever let Folio receive one.
        assert_eq!(
            osc_credential(OscArrival::Notification(NotificationSource::Osc9)),
            Some(Credential::Announced),
            "no sequence on this lane is the strong level, this family's least of all"
        );
    }

    /// **A family is rows and nothing else.**
    ///
    /// codex is the claim's first witness: it arrives through the same verb, the same endpoint and
    /// the same ledger as Claude Code, and the only thing this crate learned in order to support it
    /// is the block of rows above. The assertion is on the *shape* of that support — a wait, a
    /// boundary that ends a turn, a boundary that begins one — which is what a new family would
    /// have to be expressible as.
    #[test]
    fn a_family_is_rows_and_nothing_else() {
        let installed = installed_rows(ROWS, CODEX, |_| true);
        assert_eq!(installed.len(), 3, "codex is three rows");
        let request = row(ROWS, CODEX, "permission-request").expect("row");
        assert_eq!(
            event_for(&installed, request, None, WaitOwner::Pane),
            Event::StrongWait {
                owner: WaitOwner::Pane,
                slot: WaitSlot::Level(WaitKind::Permission),
            },
            "codex is born without an identifier and rides the watermark"
        );
        assert_eq!(turn_end(CODEX, "stop"), Some(Via::Stop));
        assert_eq!(turn_end(CODEX, "agent-turn-complete"), Some(Via::Notify));
        assert_eq!(
            row(ROWS, CODEX, "agent-turn-complete"),
            None,
            "the announcement lane and the queue lane do not share rows"
        );
        // pi is the other end of the same claim: a family with no wait rows at all is a legal
        // answer, not an unfinished one.
        assert_eq!(installed_rows(ROWS, PI, |_| true), Vec::new());
        assert_eq!(turn_end(PI, "agent_settled"), Some(Via::AgentSettled));
        // **copilot is the claim's third witness, and the widest of the three**: two waits of
        // different kinds, three clears, and a turn's end — the whole shape the block supports —
        // and still nothing but rows. The one thing this crate learned in order to carry it is the
        // block above; the file that installs it is `attention_copilot`, which knows about a JSON
        // document and nothing about the ledger.
        let copilot = installed_rows(ROWS, COPILOT, |_| true);
        assert_eq!(copilot.len(), 5, "copilot is five rows");
        assert_eq!(
            copilot.iter().map(|row| row.event).collect::<Vec<_>>(),
            [
                "notification.permission_prompt",
                "notification.elicitation_dialog",
                "userPromptSubmitted",
                "agentStop",
                "sessionEnd",
            ]
        );
        let prompt = row(ROWS, COPILOT, "notification.permission_prompt").expect("row");
        assert_eq!(
            event_for(&copilot, prompt, Some("ignored"), WaitOwner::Pane),
            Event::StrongWait {
                owner: WaitOwner::Pane,
                slot: WaitSlot::Level(WaitKind::Permission),
            },
            "the `notification` payload carries no request identifier, so an identifier offered \
             from anywhere else must not be taken"
        );
        let elicitation = row(ROWS, COPILOT, "notification.elicitation_dialog").expect("row");
        assert_eq!(
            event_for(&copilot, elicitation, None, WaitOwner::Pane),
            Event::StrongWait {
                owner: WaitOwner::Pane,
                slot: WaitSlot::Level(WaitKind::Elicitation),
            },
            "two kinds on one hook, and each keeps its own slot"
        );
        // `agentStop` is in both tables, and the two say different sentences about one instant.
        assert_eq!(turn_end(COPILOT, "agentStop"), Some(Via::Stop));
        assert_eq!(
            event_for(
                &copilot,
                row(ROWS, COPILOT, "agentStop").expect("row"),
                None,
                WaitOwner::Pane
            ),
            Event::StrongClear {
                owner: WaitOwner::Pane,
                selector: ClearSelector::All,
                class: ClearClass::Boundary,
                reason: ClearReason::Hook,
                begins_turn: false,
            }
        );
        assert_eq!(
            turn_end(COPILOT, "userPromptSubmitted"),
            None,
            "the announcement lane and the queue lane do not share rows"
        );
    }

    // -- the OSC lane (§11.6) ------------------------------------------------

    /// Every value `bt-term` can report for `OSC 1337;RequestAttention=`.
    ///
    /// The `match` is the point of the function: adding a fourth value upstream stops this
    /// compiling, which is the only way "the table is total" stays true without anybody rereading
    /// it. A list alone would go quietly out of date, and the failure it hides — a sequence with no
    /// level — is exactly how `OSC 9` spent three drafts outside the vocabulary.
    fn every_request() -> [AttentionRequest; 3] {
        let all = [
            AttentionRequest::Yes,
            AttentionRequest::No,
            AttentionRequest::Once,
        ];
        for value in all {
            match value {
                AttentionRequest::Yes | AttentionRequest::No | AttentionRequest::Once => {}
            }
        }
        all
    }

    /// Every sequence a [`TerminalNotification`] can arrive over. See [`every_request`].
    fn every_source() -> [NotificationSource; 3] {
        let all = [
            NotificationSource::Osc9,
            NotificationSource::Osc777,
            NotificationSource::Osc99,
        ];
        for value in all {
            match value {
                NotificationSource::Osc9
                | NotificationSource::Osc777
                | NotificationSource::Osc99 => {}
            }
        }
        all
    }

    fn every_arrival() -> Vec<OscArrival> {
        every_request()
            .into_iter()
            .map(OscArrival::Request)
            .chain(every_source().into_iter().map(OscArrival::Notification))
            .collect()
    }

    /// **The OSC table is total, and no arrival is named twice.**
    #[test]
    fn every_arrival_the_wire_can_carry_names_exactly_one_row() {
        for arrival in every_arrival() {
            let named = OSC_ROWS.iter().filter(|row| row.arrival == arrival).count();
            assert_eq!(
                named, 1,
                "{arrival:?} is named {named} times; a sequence with no level is one that gets \
                 argued about from scratch every time it comes up, and one with two is a lookup \
                 whose answer depends on typing order"
            );
        }
        assert_eq!(OSC_ROWS.len(), every_arrival().len(), "and nothing else");
    }

    /// **No sequence a program writes down its own tty can say "I am blocked on you"** (red line
    /// 14's other half, and §11.6's three-level table).
    ///
    /// iTerm2's `RequestAttention=yes` says a program *wants* you. Reading that as *waiting for
    /// you* is the same substitution this whole block was opened to undo — it is what the bell was
    /// read as — and the fact that this one arrives over a documented sequence rather than as a
    /// `0x07` makes the substitution more tempting, not less wrong. The strong level has one
    /// producer and it is the pane's own endpoint.
    #[test]
    fn nothing_on_the_wire_is_the_strong_level() {
        let weak = OSC_ROWS
            .iter()
            .filter(|row| row.credential == Credential::Weak)
            .map(|row| row.arrival)
            .collect::<Vec<_>>();
        assert_eq!(
            weak,
            [
                OscArrival::Request(AttentionRequest::Yes),
                OscArrival::Request(AttentionRequest::No),
            ],
            "the weak level is the pair that can be unsaid, and only that pair"
        );
        for arrival in every_arrival() {
            assert_ne!(
                osc_credential(arrival),
                Some(Credential::Strong),
                "{arrival:?}"
            );
        }
    }

    /// **A notification is worth its words and nothing else** — the bytes, end to end.
    ///
    /// Fed the way a child writes them, read back the way the ledger will ask. Both sequences and
    /// both of `OSC 777`'s shapes, because the one that carries only a title is the case where the
    /// message is not in the field called `body`, and answering `None` there would drop the whole
    /// of what a program said.
    #[test]
    fn the_two_old_world_sequences_arrive_as_words_at_the_event_level() {
        for (bytes, source, words) in [
            (
                &b"\x1b]9;the build finished\x07"[..],
                NotificationSource::Osc9,
                "the build finished",
            ),
            (
                &b"\x1b]777;notify;Build;finished in 4s\x07"[..],
                NotificationSource::Osc777,
                "finished in 4s",
            ),
            (
                &b"\x1b]777;notify;the build finished\x07"[..],
                NotificationSource::Osc777,
                "the build finished",
            ),
        ] {
            let mut session = bt_term::DualPlaneSession::new(
                std::num::NonZeroU32::new(80).expect("a width"),
                std::num::NonZeroU32::new(8).expect("a height"),
            );
            session.feed(bytes).expect("the session accepts bytes");
            let arrived = session.take_notifications();
            let [notification] = arrived.as_slice() else {
                panic!("one message, not {}: {bytes:?}", arrived.len());
            };
            assert_eq!(notification.source, source, "{bytes:?}");
            assert_eq!(
                osc_credential(OscArrival::Notification(notification.source)),
                Some(Credential::Announced),
                "{bytes:?}"
            );
            assert_eq!(announced_words(notification), Some(words), "{bytes:?}");
        }
    }

    /// PIN (`attention` plan §11.6 rule 3) — **`OSC 9;4` is the progress ring, not an
    /// announcement.**
    ///
    /// ConEmu hung a numbered subcommand slot on `OSC 9` and iTerm2 hung a free-text notification
    /// on the same number, so one sequence carries two protocols and this build reads both. The
    /// failure this pin forbids is the cheap one: reading `9;4;3` as a message would put the text
    /// `4;3` in front of a person as something a program said, on every keep-alive tick of every
    /// progress bar.
    #[test]
    fn the_progress_arm_of_osc_nine_is_not_a_message() {
        let mut session = bt_term::DualPlaneSession::new(
            std::num::NonZeroU32::new(80).expect("a width"),
            std::num::NonZeroU32::new(8).expect("a height"),
        );
        session
            .feed(b"\x1b]9;4;3\x07")
            .expect("the session accepts bytes");
        assert_eq!(
            session.take_notifications(),
            Vec::new(),
            "the ring is not a sentence"
        );
        assert_eq!(
            session.status().progress,
            Some(bt_term::ProgressState::Indeterminate),
            "and it is still the ring"
        );
    }

    /// No `<family>:<event>` names two rows — a lookup that could answer twice is a lookup whose
    /// answer depends on the order somebody typed the table in.
    #[test]
    fn every_event_names_at_most_one_row() {
        for (index, row) in ROWS.iter().enumerate() {
            assert!(
                !ROWS[..index]
                    .iter()
                    .any(|earlier| earlier.family == row.family && earlier.event == row.event),
                "{}:{} appears twice",
                row.family,
                row.event
            );
        }
    }

    /// **Every row of [`TURN_WITHIN`] is a clear [`ROWS`] carries, and none is a turn's end**
    /// (0.4.10 plan row 75): a row here is only heard if the installer installs its event, which
    /// it does for every row of [`ROWS`] — and a row that were also in [`TURN_END`] would be read
    /// as the end, so writing it here would be a sentence nobody can hear.
    #[test]
    fn every_turn_within_row_is_an_installed_clear_and_not_an_end() {
        for within in TURN_WITHIN {
            let clear = row(ROWS, within.family, within.event).unwrap_or_else(|| {
                panic!("{}:{} has no row to install", within.family, within.event)
            });
            assert!(
                matches!(
                    clear.action,
                    MappedAction::Clear {
                        begins_turn: false,
                        ..
                    }
                ),
                "{}:{} is a clear that begins no turn",
                within.family,
                within.event
            );
            assert_eq!(turn_end(within.family, within.event), None);
            assert_eq!(
                turn_step(within.family, within.event),
                Some(TurnStep::Within)
            );
        }
    }

    /// **What each family's arrivals say about a turn, from the tables alone** (row 75). A turn's
    /// end wins over the clear the same event also is; a clear that begins a turn says so; a wait,
    /// a session's end and a background session's news say nothing about this pane's turn.
    #[test]
    fn each_familys_turn_steps_come_from_its_rows() {
        for (family, event, step) in [
            (CLAUDE_CODE, "Stop", Some(TurnStep::Ended)),
            (CLAUDE_CODE, "StopFailure", Some(TurnStep::Ended)),
            (CLAUDE_CODE, "UserPromptSubmit", Some(TurnStep::Began)),
            (CLAUDE_CODE, "PostToolUse", Some(TurnStep::Within)),
            (CLAUDE_CODE, "PermissionRequest", None),
            (CLAUDE_CODE, "Notification.agent_needs_input", None),
            (CLAUDE_CODE, "Notification.agent_completed", None),
            (CLAUDE_CODE, "SessionEnd", None),
            (CODEX, "stop", Some(TurnStep::Ended)),
            (CODEX, "agent-turn-complete", Some(TurnStep::Ended)),
            (CODEX, "user-prompt-submit", Some(TurnStep::Began)),
            (COPILOT, "agentStop", Some(TurnStep::Ended)),
            (COPILOT, "userPromptSubmitted", Some(TurnStep::Began)),
            (COPILOT, "notification.permission_prompt", None),
            (COPILOT, "sessionEnd", None),
            (PI, "agent_settled", Some(TurnStep::Ended)),
        ] {
            assert_eq!(turn_step(family, event), step, "{family}:{event}");
        }
    }
}
