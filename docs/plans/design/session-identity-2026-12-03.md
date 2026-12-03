# Session identity: the five facts, their owners, and the registry A3 and A4 build

Design note, 2026-12-03. Docs only; no product code changes with it. It writes the
plan's contract **C1** (`docs/plans/roadmap-0.5-2026-09-27.md` §2.C, revision (k))
and is the note **A3** (the session registry) and **A4** (a `Site` names a session)
implement; A15, T2, C6 and L2 cut from it. It changes owners, so it is a CONVENTIONS
rule 11 note: **a Codex review is owed** before A3 is built, under
`docs/plans/review/`.

Field lists and the lifecycle table are the remote-seam note's
(`docs/plans/design/remote-seam-2026-09-27.md`, "RS"): §4.1 and §4.2 are cited,
not restated; this note pins what RS §10 left to "the C1 brief" and says who owns
each fact today and after A3/A4. Other short names are the plan's §0.1 (OC, SD,
AR, TF, WB); MCN is `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`,
BMI `docs/plans/design/browser-multi-instance-2026-11-30.md`. Line numbers are
from `20e522be8`.

**What C1 says, and the four invariants this note is accepted against** (Q37,
ruled 2026-11-30): a move changes the view binding, not the session; a
replacement invalidates credentials and stale operations; a resume never
resurrects grants. (I1) A move keeps identity. (I2) A replacement invalidates
capabilities. (I3) A pending card cannot authorise a replacement session. (I4) An
agent's exit ends its run's access while its shell lives on. §5 names the test
that proves each.

## 1. The five facts, today and after

"Today" is the code at `20e522be8`. A3 and A4 change the owner of every fact
below except `view`, which is the view's by definition and stays there; none of
the other four is owned by a window, a tab or a `TabState` after A4.

| fact | today: owner · writers · readers · invalidated · retired | after A3/A4: owner · writers · readers · invalidated · retired |
|---|---|---|
| **`session`** | **none.** Nothing names a session apart from its place: `LeafId { tab, seat }` (`main.rs:1761`) and the pane's `ShellSession` value in `TabState::sessions` (`main.rs:8678`) stand in for it, and a restart replaces the value (`take_the_seat`, `runtime/terminal.rs:2799`) | **the registry** (§2.1). Writer: `Registry::create` and `Registry::restore` (one id per session, §2.4). Readers: every handle (`TerminalPane` holds a `SessionId`), the attention routing, the layout writer (persistence, §2.6), the tool face's resolution (C6). Invalidated: never; a session **ends** (RS §4.2: last view unbound in 0.5, explicit close, quit). Retired: `Registry::end`, called by the road that ends the pane (`runtime::panes::end_leaves_of`), after which the id resolves to *gone* |
| **`incarnation`** (the child-process generation) | `ShellSession::incarnation` (`main.rs:7730`), a `u64` from the process-wide `next_incarnation` (`main.rs:1337`, `Relaxed` `fetch_add` from 1, no exhaustion rule), minted once when the struct is built (`main.rs:34107`) and never written again (SD D-54, J3). Readers: `PasteTarget` (`main.rs:1365`) and its users in `runtime/clipboard.rs`, the delayed formula menu, `foreground_program`'s answers (`foreground_program.rs:110`, `:137`), `test_support`. A restart and an agent's hand-back build a whole new pane (`bear_successor` → `create_leaf_session`), so they get a new number; **the birth-death fallback starts a second child in the same struct and keeps the number** (`runtime/tabs.rs:3823`) | **the registry**, per session (§2.2). Writer: `Registry::reserve_child` takes the number, `Registry::commit_child` makes it current (§2.3); nothing else. `next_incarnation` is deleted in the same commit. Readers: as today, but every reader that named a shell by `{tab, seat, incarnation}` names it by `{session, incarnation}` (§4 step A3b). Invalidated: by the next `commit_child` and by the child's exit (RS §4.2). Retired with the session |
| **`agent_epoch`** (one agent run inside a child) | **none.** Pieces of it exist with no number: `agent_resume::AgentAccount` (`agent_resume.rs:1116`) hears a vendor session start and end, `agent_turns::TurnAccount` hears turns, the attention ledger counts waits; nothing tells one run from the next in the same child | **the registry**, per incarnation (§2.2, §2.5). Writer: `Registry::recognise` opens a run, `Registry::end_run` ends it (§2.5); the attention routing and `folio mcp`'s `initialize` (MC1) are its only callers. Readers: the grant door (C5), the tool face's resolution (C6), the L2 line, the card's frozen asker (V6a), later L1. Invalidated: the run's end, the child's exit, the next incarnation. RS §4.1 has the ledger mint it; in 0.5.0 L1 is not built, so the registry mints and L1 will read it |
| **`view`** `{window, tab, seat}` | the view side: `TabState::sessions` (seat → pane), the tab's place in `WindowRuntime::tabs`, the window. Writers: pane creation, `take_the_seat`, `move_seat_content` and `pane_into_new_tab` (`runtime/tabs.rs:4404`, `:4244`), `FolioApp::transfer_tab` (`main.rs:47565`, the one door that moves a tab between windows), the close roads. `bt_workbench::attention::Site { tab, seat }` (`crates/bt-workbench/src/attention.rs:103`) names a pane by **its tab's position** (`deliver_attention` builds it from the loop index, `main.rs:23543`) | **unchanged owner: the view side**; it binds a seat to a `SessionId` instead of holding the session's identity. Writers as today; a restart no longer rebinds (the seat keeps the same `SessionId`). `Site` names a session (A4) and carries no view. Readers of "which view shows session S" ask the binding at the moment they need it (§3.3); no reverse index is stored, so the binding has one writer. **Never on any wire, never in a grant, never in the registry** |
| **`vendor_session`** `{vendor, id}` | `agent_resume::AgentAccount` on `ShellSession::agent`, written from `deliver_attention` (`hear`, `started`, `ended`, `main.rs:23590`–`23601`); read by the layout writer into `TermLeafV1::agent` (`crates/bt-persist/src/layout.rs:165`, schema v16–17) and by restore's resume | **the registry's record** (A4), written only by the attention routing on a hook that names it; observed resume metadata, **never an address and never authority** (RS §10.7). The resume command's other inputs (the folder the vendor files it under, its home, the launch words, whether a resume ran) stay `AgentAccount`'s, as launch facts of the incarnation, not C1 facts |

**What stays on the window after A4, said plainly.** The session's mechanics —
the PTY, `DualPlaneSession`, the launch facts, the resize set, the wake — stay in
`ShellSession` inside `TabState::sessions` until A15 moves them behind the façade
(bounded in 0.5.0, Q37). That is D-1's remaining part (§6), not a C1 fact.

## 2. The pins

### 2.1 Where the registry lives

**`bt-workbench`, module `session`**, beside `attention` (TF §5: the
capability-to-session registry is the workbench's; OC §5). It is pure data, like
the ledger: no window, no clock, no file, no random source. The adapter in
`bt-app` hands it the bits it needs (fresh ids from
`bt_platform::attention_pipe::unguessable_bits`, as `mint_capability` does at
`attention_wire.rs:667`). One registry per process, held on `App`
(`main.rs:9113`), because panes move between windows (`next_incarnation`'s own
reason, `main.rs:1332`–`1336`). Its crate keeps OC §5.4's guard: after A4 it
names **no** crate (the `bt-layout` exception goes with `Site.seat`), and it never
names `bt-pty`, `bt-term` or `bt-persist` — which is why the PTY and the
persisted document stay in `bt-app`.

No new crate: the registry, the ledger and (with C5) the grant records are one
domain, and a crate per table would split it.

### 2.2 Keys and counters (RS §10 items 1 and 2)

- **Keys.** A child: `{host, boot, session, incarnation}`. An agent run:
  `{host, boot, session, incarnation, agent_epoch}`. `host` and `boot` are RS
  §4.1's; inside one process both are constant and are left out of in-memory keys.
- **Scope: by `boot`, not durable.** `incarnation` and `agent_epoch` restart with
  the process. Nothing keyed by them outlives the process except log lines, so a
  durable counter (written through the store on every spawn, and still reusable
  after a crash between the spawn and the landed write) buys nothing; a record
  that does outlive the process and names an incarnation carries `boot` too (the
  L2 line, §3.4). This reads RS §4.2's "restore: incarnation +1" as "a fresh
  incarnation": a restored session's first child is incarnation 1 under a new
  `boot`.
- **Types and start.** `Incarnation(NonZeroU32)`, per session, starting at 1;
  `AgentEpoch(NonZeroU32)`, per incarnation, starting at 1; absent until a run
  opens (RS §4's rule: absent is absent). Not process-wide any more: uniqueness comes
  from `session`, which every reader now names with it.
- **Exhaustion.** `checked_add`; never wraps. A session at `u32::MAX` refuses
  `reserve_child`, and the restart that asked fails the way a refused spawn fails
  today (the old pane stays as it was, `restart_shell`'s rule). An incarnation whose runs reach
  `u32::MAX` refuses `recognise`, and its calls are a program's in the pane
  (§2.5). Neither is reachable in practice; the rule exists so the type has one.

### 2.3 Which commit increments `incarnation` (RS §10 item 3)

A child is **reserved** when a spawn is asked for and **committed** when it takes
the session. `reserve_child` takes the next number (burnt if the spawn fails: a
number is never reused, gaps are allowed) and mints that incarnation's
credentials, inert until the commit; `commit_child` makes it current and, in the
same call, ends the previous incarnation (its run, its credentials, its grants).
At most one reservation per session at a time (today's `restart_in_flight`).

| road (today's function) | reserve | commit |
|---|---|---|
| create (`create_leaf_session`, `main.rs:33645`), a pane made in birth included | at create | at create: the session's incarnation 1 is current while its child is being born (RS §4.2: create = 1); a birth that starts nothing ends it with `exit` "not started" |
| restart (`restart_shell`, `runtime/terminal.rs:688`) | at `bear_successor` | at `replace_restarted_shell` (`:773`): the old child stays current, and typed into, until the successor lands; a successor that fails commits nothing |
| an ended agent's hand-back (`hand_back_shell`, `:811`) | as restart | as restart |
| the birth-death fallback (`runtime/tabs.rs:3823`) | at the fallback's ask | at its landing (`land_birth_death_fallback`, `:178`). **A change from today**: the last-resort shell is a new child, so it is a new incarnation with fresh credentials |
| restore | at the restored pane's create | as create, under the persisted `session` (§2.4) |
| vendor resume (restore of an agent pane, or a resume) | as restore | as create; `vendor_session` is observed again when the hook names it; nothing else carries over (§2.6) |

### 2.4 Session creation and restore's collision (RS §4.1, §10 item 6)

`create` takes fresh bits and the registry holds uniqueness as an invariant of its
live set. `restore(persisted, fresh)` is **one step**: if `persisted` names no live
session it is reused; if it does (a copied data directory, the same document
restored twice), the session is created under `fresh`, the result says
`Reminted { from, to }`, and the adapter logs it as one `diagnostics.log` line
naming neither value in full. No second step can observe the collision half-done.
Since counters are scoped by `boot` (§2.2), there is no persisted next-incarnation
to restore.

### 2.5 Agent runs (RS §10 items 4 and 5)

- **What opens one.** The first *recognition event* in an incarnation with no
  open run: a hook line the mapping table maps to a session start or a turn
  (routed by its attention capability), an agent's OSC mark (L4's floor), or
  `folio mcp`'s `initialize` on the tool endpoint (MC1). Each carries, where it
  can, the **agent process's identity** — its process id and start time, read
  from the hook verb's parent process as the verb already reads that process's
  command line (`attention_wire.rs:29`–`41`); `folio mcp`'s parent is the same
  agent. OSC marks carry none.
- **Coalescing.** An event with the same identity as the open run, or with none
  while an OSC-opened run is open, belongs to that run. A vendor's `/clear` or
  `/resume` changes `vendor_session` and **does not** end the run: the agent's
  process and its MCP connection live on.
- **One run per incarnation.** An event from a *different* agent process while a
  run is open (an agent started from inside another's tool shell) neither ends
  the open run nor opens a second; that process is *a program in the pane*
  (MCN §3): what needs no card, no *Always allow*.
- **Which end wins: the first of** the run's own declared session end other
  than a clear or a resume (`SessionStep::Ended`); the shell's `OSC 133;D` closing
  the command line during which the run opened; the foreground program reading
  (`foreground_program`) no longer naming the agent's program, where neither of
  the first two exists — an observation, which may end access early and never
  extends it (AR §4.2's class rule); the child's exit; the next commit.
- **A child's exit** keeps its last incarnation and RS §4.1's `exit` record,
  invalidates every grant and credential of that incarnation, and ends its run.

### 2.6 Persistence through `SessionStore`'s door, and resume (RS §10 item 7)

The registry writes no file. The layout writer, which already composes
`TermLeafV1` for the store's door (`SessionStore::record`, handed to the writer
by `flush_if_due`, `persist.rs:2559`, `:2604`), reads the pane's `SessionId` from
its handle and writes it as a new optional key `session` (32 lowercase hex
digits) in `TermLeafV1`, a session schema step from 17 to 18
(`crates/bt-persist/src/session.rs:62`), additive and absent for a pane without
one, so every older document reads. "Stored" means the store's landed receipt
(AR §4.2). `vendor_session` keeps its v16 key. A restore reads both; a resumed
conversation gets a fresh incarnation and, at its first recognition, a fresh run;
**no grant is persisted except C5's *Always allow***, which is keyed by agent
program, configuration root, resource and class (MCN §5), never by session or
incarnation — so it applies to a resumed run as a standing rule, not as a
resurrected grant.

### 2.7 What each transition invalidates (RS §10 item 8)

| consumer | a new commit (restart, hand-back, fallback) | the child's exit | the run's end | the session's end |
|---|---|---|---|---|
| attention capability, tool credential | refused | refused | — (they are the child's) | refused |
| grants (T3a, T3b, C5 *Allow*), keyed `{session, incarnation, agent_epoch}` or `{session, incarnation}` | end | end | the run's end | end |
| C5 *Always allow* | stands | stands | stands | stands |
| pending cards (V6a) and their frozen asker | *No longer asked* | *No longer asked* | the run's: *No longer asked* | *No longer asked* |
| calls in flight, MCP connections bound at `initialize` | refused `gone` | refused `gone` | refused `gone` | refused `gone` |
| the attention ledger's waits and its place | a fresh ledger (today's restart behaviour) | as today | the run's waits end | gone |
| C2's queue entries, command dedupe, seen watermark, subscriptions, push retractions | belong to 0.5.1 and later (C2, L1, L3a, §5): each keys to `{session, incarnation}` or the run and ends on the same columns | | | |

## 3. Credentials, routing and the view

### 3.1 `FOLIO_ATTENTION` stays attention-only (TF review item 1)

The attention capability (`AttentionAccount::capability`, `main.rs:8217`, minted
at `main.rs:33777`) moves into the registry's record **per incarnation**: minted
by `reserve_child`, resolvable from `commit_child`, refused after. Today's restart
already gets a new one; the fallback now does too (§2.3). The tool credential
`FOLIO_TOOL_CAP` (T2, RS §3.7, §4.7) gets its own slot, also per tool-enabled
incarnation, held as a verifier only. They are **two types** (`AttentionCap`,
`ToolCap`) and **two lookups**: the attention routing asks only the first, the
tool endpoint only the second, so one cannot be presented as the other.
`FOLIO_PANE` stays diagnostic (`attention_wire.rs:9`) and is never looked up.

### 3.2 Routing

A3 moves `deliver_attention`'s lookup (`main.rs:23514`, a scan of every leaf for
`names_this_pane`) beside the registry: `Registry::by_attention(cap)` answers
`{session, incarnation}` or nothing; the delivery then finds where the session is
shown by asking the binding (§3.3) and charges the pane's frame allowance there.
`settle_attention`, `deliver_osc_attention` and `answer_attention_in`
(`runtime/attention.rs:1365`, `:1554`, `:1731`) and `attention_delivery`
(`main.rs:23472`) follow in A4, when `Site` names a session. The window's
place queue (`Places`) stays per window; a move still surrenders the place
(`main.rs:47746`).

### 3.3 "Own tab" is resolved at authorisation, never stored (RS §4.7)

A grant's target is `{session, incarnation}` or a resource, never a tab. When a
call needs "the caller's tab" (`pane_list`, `pane_read`, `browser_open`), C6 asks
the binding at the call's admission: which seat shows the caller's session, and
which sessions the same tab shows now. A pane moved between the ask and the
answer is judged by where it is when the call runs.

### 3.4 What crosses a wire

`session`, `incarnation` and `agent_epoch` may (RS §4.1); `view` never: not in a
tool's answer (a pane's id an agent sees is its `SessionId`), not in `Site`, not
in an L2 line, not in a grant. An L2 line names `{boot, session, incarnation,
agent_epoch}` (§2.2).

### 3.5 Panes that are not terminals

A C1 session is a terminal session (RS §4.2: a pane opens a shell or agent).
A browser pane is named by its web pane's own 128-bit id, minted when it opens
and owned by BMI §9's `WebSeat` record; the run that opened it is recorded with it
as `{session, incarnation, agent_epoch}`, and "the caller's browser panes" are
those whose opener is the caller's current run. WebView2's generations (SD D-54's
fact 20) are the web host's (`WebMachine::on_controller`, AR §4.2's anchor) and
need no session identity.

## 4. The migration, and its authority at each step

Every step is one commit with its tests; at no commit do two writers of a fact
exist.

| step | what moves | the authority after the commit |
|---|---|---|
| **A3a** | `bt_workbench::session`: `SessionId`, `Incarnation`, `AgentEpoch`, the record, `create`, `restore`, `reserve_child`, `commit_child`, `end`, the two credential lookups, `recognise`, `end_run`; its pure tests. No caller | unchanged: today's owners |
| **A3b** | `App` holds the registry; `TerminalPane` gains a `SessionId`; every road of §2.3 reserves and commits; `next_incarnation` and `ShellSession::incarnation` are deleted, and `PasteTarget`, the delayed formula menu's origin and `foreground_program`'s request name `{session, incarnation}` (with `tab` and `seat` only where a reader also needs the place) | the registry, for `session` and `incarnation` |
| **A3c** | the attention capability moves into the record per incarnation (§3.1); `deliver_attention` resolves by `Registry::by_attention`; runs open and end through `recognise` / `end_run` from the routing | the registry, for the capability and `agent_epoch` |
| **A3d** | `TermLeafV1.session`, schema 18; restore through `Registry::restore` (§2.4, §2.6) | the registry supplies; `SessionStore` stays the transaction owner |
| **A4a** | `Site { session }`; the attention ledger and its `WaitClock` leave `AttentionAccount` for the record; the other four routing functions take sessions; `bt-workbench` drops `bt-layout`; trace lines name the session (`attention_trace`'s tests updated in the same commit) | the registry's record, for the ledger |
| **A4b** | `vendor_session` moves from `AgentAccount` into the record (§1) | the registry |

A15 then moves the mechanics; T2 fills the tool-credential slot; C6 adds the tool
endpoint's resolution; V6a and C5 freeze the asker on the card.

## 5. The four invariants, each with its test

| invariant | test (crate · name) | ticket |
|---|---|---|
| I1 a move keeps identity | `bt-app` · `a_moved_pane_keeps_its_session_its_incarnation_and_its_capability`: for `transfer_tab`, `pane_into_new_tab` and `move_seat_content`, the same `SessionId`, incarnation and run before and after, and an attention line from the moved pane's capability reaches it in its new place | A3 (A3c), extended to the tool credential by T2 |
| I2 a replacement invalidates capabilities | `bt-workbench` · `a_committed_child_refuses_the_previous_credentials`; `bt-app` · `a_restarted_shell_answers_nothing_to_its_predecessors_capability` (restart, hand-back, fallback) | A3 (A3a, A3c); T2 for `FOLIO_TOOL_CAP` |
| I3 a pending card cannot authorise a replacement | `bt-app` · `a_card_pending_across_a_restart_authorises_nothing`: a door card raised by run R, the shell restarted, Allow pressed — the call is refused `gone`, the card reads *No longer asked*, nothing runs | V6a and C5 (tickets 15, 22), on A3's `commit_child` |
| I4 an agent's exit ends its run's access, the shell lives on | `bt-workbench` · `an_ended_run_resolves_to_no_agent_and_the_incarnation_stands`; `bt-app` · `after_an_agents_end_its_mcp_calls_are_refused_and_the_shells_capability_still_answers` | A3 (A3c) for the run; C6 and MC1 (tickets 19, 23) for the calls |

And three that guard this note's own pins: `a_restored_session_that_collides_is_reminted_in_one_step`
(§2.4), `an_incarnation_at_its_limit_refuses_a_child` (§2.2),
`an_attention_capability_is_not_a_tool_credential` (§3.1). "One writer of
`incarnation`" is not a test but the ownership census's proven-writer count
(OC (b)2), which must read 1 for the registry's field at A3b.

## 6. Ledger rows, and the documents that change at implementation

- **D-1** (session state has no owner independent of the window): **narrowed** by
  A3 and A4 — the five C1 facts leave the window; the mechanics remain until A15.
- **D-54** (identity, admission and lifecycle): **narrowed** — the registry issues
  the epochs the class rule asks for (`incarnation`, `agent_epoch`, reserve and
  commit). Fact 14 (`LeafWake`) is not touched: `LeafWake::rebind` already works
  (AR §4.2's anchor) and the wake moves with A15. Facts 2, 3 and 20 are not
  session identity; A4's row names WebView2 generations, and this note finds they
  need no change (§3.5).
- **D-57** (`bt-workbench` is born): **narrowed** — `Site` names a session, the
  `bt-layout` exception goes, and the capability-to-session lookup moves into the
  crate.
- At A3/A4: AR §3.1's graph and §12.1, the guard entry in OC §5.4 and
  `bt-workbench/Cargo.toml`'s comment, `scripts/ci/check-crate-edges.ps1`'s
  expectations, `DOCUMENT-KEYS.tsv` for schema 18. No door is added: the registry
  is in memory on the window thread, and persistence uses the store's door.

## 7. Decisions this note made that the plan did not settle

1. The registry lives in `bt-workbench` (§2.1), one per process on `App`.
2. Counters are scoped by `boot`, not durable; keys gain `boot` (§2.2).
3. `NonZeroU32` counters, checked, refused at the limit (§2.2).
4. Reserve-then-commit, with burnt numbers; the commit ends the old incarnation (§2.3).
5. The birth-death fallback becomes a new incarnation (§2.3).
6. `agent_epoch` is minted by the registry in 0.5.0, not by the ledger (§1).
7. A run is one agent process; `/clear` and `/resume` do not end it; a nested
   agent is a program in the pane; the end-source order (§2.5).
8. `folio mcp`'s `initialize` is a recognition event and binds its connection
   to the run (§2.5, §2.7).
9. The attention capability is per incarnation and moves into the record; two
   credential types and two lookups (§3.1).
10. `vendor_session` is `{vendor, id}` only; the resume's other inputs stay
    `AgentAccount`'s (§1).
11. Persistence is a new `TermLeafV1.session` key at schema 18 (§2.6).
12. A browser pane is not a C1 session; its id and opener are BMI's (§3.5).
13. No stored reverse index from session to view (§1, §3.3).

## 8. Architecture impact

- **Facts touched**: the five of §1, each with its owner after A3/A4; the
  attention ledger's holder (A4); `PasteTarget` and the other incarnation
  readers (new key).
- **Doors**: none added; `SessionStore::record` / `flush_if_due` carry the new
  key; `PtyBirth` is minted where it is today.
- **Debt**: D-1, D-54 and D-57 narrowed (§6); none added.
