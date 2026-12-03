# Session identity: the five facts, their owners, and the registry A3 and A4 build

Design note, 2026-12-03. Docs only; no product code changes with it. It writes the
plan's contract **C1** (`docs/plans/roadmap-0.5-2026-09-27.md` §2.C, revision (k))
and is the note **A3** (the session registry) and **A4** (a `Site` names a session)
implement; A15, T2, C6 and L2 cut from it. It changes owners, so it is a CONVENTIONS
rule 11 note, Codex-reviewed before A3 is built.

**Revision (b), 2026-12-03, after Codex's first review** (verdict REWORK, nine
must-fix items; the review is in the coordinator's records,
`trace/tickets-05/reviews/CODEX-REVIEW-C1-NOTE-2026-12-03.md`). Every item is
adopted; §9 says where each landed. The largest changes: today's code already
tells runs apart by shell command, and the note now builds `agent_epoch` on that
instead of on a process id (§2.6); `folio mcp`'s `initialize` no longer
recognises an agent (§2.6); the registry has a full state machine with
reservations, aborts and generation-checked exits (§2.3); `AgentAccount` moves
whole, in one step (§2.7, §4 A3c); counters stay boot-scoped, and nothing keyed
by them can repeat within a boot (§2.5, §3.2).

Field lists and the lifecycle table are the remote-seam note's
(`docs/plans/design/remote-seam-2026-09-27.md`, "RS"): §4.1 and §4.2 are cited,
not restated; this note pins what RS §10 left to "the C1 brief". Other short
names are the plan's §0.1 (OC, SD, AR, TF, WB); MCN is
`docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`, BMI
`docs/plans/design/browser-multi-instance-2026-11-30.md`. Line numbers are from
`20e522be8`.

**What C1 says, and the four invariants this note is accepted against** (Q37,
ruled 2026-11-30): a move changes the view binding, not the session; a
replacement invalidates credentials and stale operations; a resume never
resurrects grants. (I1) A move keeps identity. (I2) A replacement invalidates
capabilities. (I3) A pending card cannot authorise a replacement session. (I4) An
agent's exit ends its run's access while its shell lives on. §5 names the tests.

## 1. The five facts, today and after

| fact | today (`20e522be8`) | after A3/A4 |
|---|---|---|
| **`session`** | **none.** `LeafId { tab, seat }` (`main.rs:1761`) and the pane value in `TabState::sessions` (`main.rs:8678`) stand in for it; a restart replaces the value (`take_the_seat`, `runtime/terminal.rs:2799`), and a pane made in birth is built a second time when its rows land (`land_pane_birth`, `runtime/panes.rs:236`, its `create_leaf_session` call at `:284`) | **the registry** (§2.1). Writers: `create`, `restore`, `end` (§2.3, §2.5). Readers: the pane's handle (`TerminalPane` holds a `SessionId`), the attention routing, the layout writer, C6's resolution. Never invalidated; it **ends** (RS §4.2) and is then a tombstone for the rest of the boot (§2.5) |
| **`incarnation`** (child-process generation) | `ShellSession::incarnation` (`main.rs:7730`): a `u64` from the process-wide `next_incarnation` (`main.rs:1337`, `Relaxed` `fetch_add` from 1, no exhaustion rule), set once when the struct is built (`main.rs:34107`), never written after (SD D-54, J3). Readers: `PasteTarget` (`main.rs:1365`) and its users in `runtime/clipboard.rs`, the delayed formula menu, `foreground_program` (`foreground_program.rs:110`, `:137`), `test_support`. A restart and an agent's hand-back build a new pane (`bear_successor` → `create_leaf_session`), so they get a new number; a pane made in birth gets a second number at its landing (`runtime/panes.rs:284`); **the birth-death fallback starts a second child in the same struct and keeps its number** (`runtime/tabs.rs:3823`, landed by `land_birth_death_fallback`, `:178`) | **the registry**, per session (§2.2–§2.4). Writers: `reserve_child`, `commit_child`, `abort_child`, `child_exited` (§2.3). `next_incarnation` is deleted in the commit that adds them (§4 A3b), and every reader names `{session, incarnation}` |
| **`agent_epoch`** (one agent run inside a child) | **No number, but runs are already told apart.** `agent_resume::AgentAccount` (`agent_resume.rs:1116`) keys its record to a *run scope*: the pane's own child for an agent pane, or the marked shell command (`CommandMarkId`) the agent was heard in for an agent typed into a shell (`take`, `:1334`). It keeps the session starts whose end is unheard (`OpenStart`, `:1133`; `started`, `:1316`, coalesces repeated starts of one conversation), so a late end of an older run of the same conversation does not clear a newer one (`ended`, `:1375`); a command's end clears its record (`settle_command`, `:1431`, called by the reaper at `runtime/tabs.rs:3677`); a hook of another vendor in an agent pane is refused (`take`). It has no notion of two concurrent agents in one scope: a second start of the same vendor in the same command overwrites the conversation id (`take`, the `kept` branch) | **the registry**, per incarnation, as the run state `AgentAccount` becomes (§2.6, §2.7). Writers: the run transitions of §2.6 only, called from five named ingress adapters (§2.6). Readers: C5, C6, the L2 line, V6a's frozen asker, the layout writer, later L1 |
| **`view`** `{window, tab, seat}` | the view side: `TabState::sessions`, the tab's place in `WindowRuntime::tabs`, the window; writers are pane creation, `take_the_seat`, `move_seat_content` and `pane_into_new_tab` (`runtime/tabs.rs:4404`, `:4244`), `FolioApp::transfer_tab` (`main.rs:47565`), the close roads. `bt_workbench::attention::Site { tab, seat }` (`crates/bt-workbench/src/attention.rs:103`) names a pane by **its tab's position** (built from the loop index, `main.rs:23543`) | **unchanged owner: the view side**, which binds a seat to a `SessionId`. A restart no longer rebinds. `Site` names `{session, incarnation}` (A4, §3.2). "Which view shows session S" is asked of the binding when needed (§3.3); no reverse index is stored. Never on a wire, in a grant or in the registry |
| **`vendor_session`** `{vendor, id}` | inside `AgentAccount::record` (`Option<AgentRecordV1>`: vendor, resume id, folder, home, launch words; `crates/bt-persist/src/layout.rs:168`). **Writers**: restore seeds the whole record before any hook (`AgentAccount::born`, `agent_resume.rs:1180`, called at `main.rs:33926`); the attention routing's `started`, `hear`, `ended` (`main.rs:23590`, `:23592`, `:23601`); the reaper's `settle_command` (`runtime/tabs.rs:3677`) and `child_ended` (`agent_resume.rs:1447`, called at `runtime/tabs.rs:3749`); `take_not_started` (`:1254`, `runtime/tabs.rs:3683`); `finish_leaf_birth` resets the account when a stand-in shell ran in a resume's place (`main.rs:34317`). **Reader**: the layout writer (`main.rs:15113`) into `TermLeafV1::agent` (`layout.rs:165`, schema v16–17) | **the registry's run state** (§2.7): the whole `AgentAccount` moves in one step (§4 A3c), its writers become registry transitions, and the layout writer is its one persistence composition path. Observed resume metadata, **never an address and never authority** (RS §10.7) |

**What stays with the window after A4.** The session's mechanics — the PTY,
`DualPlaneSession`, the launch facts, the resize set, the wake, the turn account
(`agent_turns::TurnAccount`, L1's turn phase) — stay in `ShellSession` inside
`TabState::sessions` until A15 (bounded in 0.5.0, Q37, before the 0.5.0 tool
surface). That is D-1's remaining part (§6). "One owner per C1 fact" does not
mean the façade exists.

**How a hook names its agent today** (`attention_wire.rs:360`–`392`, `:777`).
The verb reads its parent's command line; for Codex's Windows `Stop` hook, which
runs through a shell, `agent_line` steps one generation up. It returns argument
words only; the ancestor's identity is dropped, and the wire's `Message`
(`:107`) carries no process identity. **This note does not add one**: runs are
scoped by child and command (§2.6), which needs nothing new on the wire.

## 2. The pins

### 2.1 Where the registry lives, and the configuration boundary

**`bt-workbench`, module `session`**, beside `attention` (TF §5; OC §5). Pure
data: no window, clock, file or random source. The adapter in `bt-app` hands it
fresh bits (`bt_platform::attention_pipe::unguessable_bits`, as `mint_capability`
does, `attention_wire.rs:667`) and every fact it judges by. One registry per
process, on `App` (`main.rs:9113`), because panes move between windows. After A4
the crate names no crate (the `bt-layout` exception goes with `Site.seat`); it
never names `bt-pty`, `bt-term` or `bt-persist`, so the run state uses its own
plain types (§2.7), converted in `bt-app`. No new crate: the registry, the ledger
and C5's grants are one domain.

**The view-owned configuration boundary** (A3's row title; AR §4.1's "the entry
that replaces `create_leaf_session` accepts these narrower objects"). A3 splits
`create_leaf_session`'s inputs into two values: **the session's launch** —
profile, program, place, carried environment, `settings.json`'s default
profile, the programs table, the agent seed — sampled by the adapter **at
reservation**, once per child; and **the view's configuration** — the rung,
metrics, formula switches, scrollback quota, line wrapping — sampled when the view
is built or rebuilt. The registry reads neither: it holds identity and run state.
Which of the view's switches are really the terminal model's (scrollback,
formulas) is A15's question; A3 only stops the constructor from taking the whole
window.

### 2.2 Keys, counters, `host` and `boot` (RS §10 items 1, 2)

- **`boot`**: 128 random bits, minted by the adapter when the registry is built
  at the process's start, held by the registry. **`host`** is not minted in
  0.5.0: nothing in 0.5.0 crosses a machine, and its first reader is L3b's
  `welcome` (0.5.3). In-memory keys leave both out; a record that outlives the
  process names `boot` (§3.2).
- **Keys.** A child: `{boot, session, incarnation}`. A run: `{boot, session,
  incarnation, agent_epoch}`. Within a boot **no complete key repeats**: session
  ids are never reissued (tombstones, §2.5) and counters only rise.
- **Scope by `boot`, not durable** (RS §10 item 2 leaves the choice to C1).
  Nothing keyed by a counter outlives the process except log and trace lines,
  which carry `boot`. RS §4.2's "restore: incarnation +1" reads as "a fresh
  incarnation": a restored session's first child is 1 under a new `boot`.
- **Types.** `Incarnation(NonZeroU32)` per session, first child = 1;
  `AgentEpoch(NonZeroU32)` per incarnation, first run = 1; absent until there is
  one (RS §4's rule: absent is absent). A session in birth before its child is
  asked for, a probe pane and a banner pane have no incarnation.
- **Exhaustion.** `checked_add`, never wraps: a session at `u32::MAX` refuses
  `reserve_child`, and the spawn that asked fails as a refused spawn does today
  (the pane stays as it was); an incarnation whose runs reach `u32::MAX` opens no
  run (its callers are a program in the pane, §2.6).

### 2.3 The registry's state machine (RS §10 items 3, 5)

**A session record**: `Live { current: Option<Incarnation>, reservation:
Option<Reserved>, exits: last exit record }` → `Ended` (a tombstone, §2.5).
**An incarnation**: `Reserved` → `Current` → `Exited { code }` or `Superseded`;
or `Reserved` → `Aborted`. One reservation per session at a time (today's
`restart_in_flight`, `main.rs:34547`, kept by the registry itself, not only by
the pane's `successor` field).

Every transition takes a **checked token**: `reserve_child` returns a
`Reservation { session, incarnation }` (not `Clone`, not `Copy`), consumed by
exactly one of `commit_child` or `abort_child`; `child_exited` and every
asynchronous result name `{session, incarnation}`. A transition that names an
incarnation in the wrong state changes nothing and answers `Stale`.

| transition | when | effect |
|---|---|---|
| `reserve_child(session, launch)` | the construction that composes a spawn command (§2.4) | the next number, burnt for good; the incarnation's attention capability and (T2) tool credential minted, resolvable **as reserved**: lines naming them are parked (below), calls are answered `starting` and admit nothing |
| `commit_child(token, alive)` | the landing, after the adapter probes the new child once through `PtySession::try_wait` (the existing and only exit probe) | the reservation becomes `Current`; the previous incarnation becomes `Superseded` — its run ends, its credentials and grants are refused, its cards read *No longer asked*; then the parked lines are replayed in order. **If the probe found the child dead**, the incarnation is committed **and exited in the same transition** (`alive = false`): no parked line can open a run, and the reaper's birth-death reading proceeds as today |
| `abort_child(token, why)` | the spawn is refused; the landing errors; the pane or session ends while the reservation stands; the successor is abandoned (today's `take_successor` with a refusal, `runtime/panes.rs:7429`) | the reservation goes, its credentials are unmapped, its parked lines dropped and counted; the number stays burnt; a new `reserve_child` is allowed (retry) |
| `child_exited(session, incarnation, code)` | the reaper sees an exit (`runtime/tabs.rs:3706`) | only for the `Current` incarnation: it becomes `Exited`, its run ends, credentials and grants refused. For a `Superseded` one — **a late predecessor exit** — `Stale`, nothing changes |
| `end(session)` | the road that ends the pane (`runtime::panes::end_leaves_of`, `main.rs`'s close roads) | aborts any reservation, ends the current incarnation, leaves a tombstone |

**Parked lines.** An attention line whose capability names a `Reserved`
incarnation (a child that spoke before its landing was handled) is held in that
reservation's queue, bounded (`attention_wire`'s `INBOX_BOUND`), oldest dropped
and counted, and replayed at commit. **An abandoned completion** — a birth result
arriving for an aborted reservation — fails `commit_child` with `Stale`, and the
adapter retires the child it carries through the existing retirement door
(`retire_session`, SD D-81); it is never installed.

**Ordering at a commit**, in one window-thread turn: (1) the probe; (2)
`commit_child`; (3) the pane takes the seat (`take_the_seat`); (4) the
predecessor's PTY is retired through its door; (5) the layout is marked dirty.
Nothing observes the registry between (2) and (3), because both run in the same
turn; the order fixes which state a test sees.

### 2.4 Constructions, and the fallback's credentials

`create_leaf_session` is entered more than once per child today, so the adapter
passes a **construction purpose**, and the reservation travels with the pane:

| purpose | registry | today's call |
|---|---|---|
| `New` | `create` a session; `reserve_child` only if this call composes a spawn (not when it is made in birth to wait for rows or the locale) | a tab's first shell, a split |
| `Rebuild { session, reservation }` | no new session; reserves if it now composes a spawn and none is held, else carries the one it has | `land_pane_birth` (`runtime/panes.rs:284`), for a pane and for a successor |
| `Successor { session }` | `reserve_child` on the existing session; the pane holds the token beside its `successor` | `bear_successor` for *Restart shell* and an agent's hand-back (`runtime/terminal.rs:688`, `:811`) |
| `Restore { persisted }` | `restore` (§2.5), then as `New` | a restored pane, a resumed agent pane |

A pane moved or closed during its birth keeps or aborts its reservation by the
ordinary rules (a move changes no identity; a close calls `end`).

**The fallback needs a new seam.** `bt_pty::BirthFallback` keeps the original
`PtyCommand` and `spawn_last_resort(columns, rows, wake, why)` starts it as kept
(`crates/bt-pty/src/lib.rs:1952`, `:1982`, `:2035`): the last-resort shell would
inherit the dead child's credentials. A3b changes `spawn_last_resort` to take the
replacement values of the three pane variables (`attention_wire::pane_environment`,
`attention_wire.rs:634`) and set them on the kept command before the spawn; the
reaper (`runtime/tabs.rs:3814`) reserves first and passes them. The fallback is
then a `Successor`-like reservation committed at `land_birth_death_fallback`.
`bt-pty`'s own spawn-time stand-in (`take_shell_fallback`) is the same child,
not a new one, and keeps its incarnation.

### 2.5 Creation, restore and tombstones (RS §4.1, §10 item 6)

The registry keeps every session id issued in the boot — live and ended — as a
set (16 bytes per session the process ever created). `create(fresh)` and
`restore(persisted, fresh)` refuse an id in that set. `restore` is one step: if
`persisted` was never issued in this boot, it is used; otherwise — a live
collision (a copied data directory, the same document restored twice) **or a
session that ended earlier in this boot** (a window reopened from the session
file after its pane closed) — the session is created under `fresh` and the answer
says `Reminted { from, to }`; the adapter logs one `diagnostics.log` line naming
neither value in full, and the layout writer writes the new id at the next save.
If `fresh` is itself in the set (2⁻¹²⁸), the call is refused and the pane is
built without a restored id, as a `New` one; there is no retry loop.

### 2.6 Agent runs (RS §10 items 4, 5; L4; MCN §3)

**The run scope** is today's discriminator, kept: the child itself for an agent
pane (a pane whose program is the agent); the marked shell command the event was
heard in for an agent typed into a shell (`OSC 133` marks; `running_command`,
`agent_resume.rs:1484`). An event with no attributable scope — a typed agent in a
shell without integration, or a hook line that arrives while the shell is
between commands — opens no run and is pane-level attention only, as today.

**What recognises** (L4, the recognition floor: a hook credential or an OSC row,
nothing else): a hook line the mapping table maps to a session start, or to a
turn that names its conversation; or an agent's OSC attention row on the pane's
tty (`deliver_osc_attention`, `runtime/attention.rs:1554`). **`folio mcp`'s
`initialize` recognises nothing**: holding the child's tool credential proves no
agent program. A connection is bound, not recognised (below).

**Coalescing, both orders.** One run per scope. A hook-opened run absorbs a
later anonymous OSC row in its scope. An OSC-opened run is anonymous (no vendor,
no program); the first hook in its scope naming a conversation **adopts** it,
giving it vendor and conversation, and opens no second run. OSC rows are in-band
with the shell's marks, so their scope is exact; hook lines arrive on their own
pipe and can lag (below).

**Two agents in one scope.** The run's conversation is the first one started in
it. A start of another conversation while the run's own is open and not
`Moved` — a nested agent started from inside another's tool shell, or a second
same-program agent — is **foreign**: delivered to the pane's attention ledger as
pane-level attention (as every line is today), but it writes neither the run's
vendor record nor its state and cannot end it. A `Moved` end of the run's
conversation (`/clear`, `/resume`; `SessionEnded::Moved`,
`attention_map.rs:938`) keeps the run and adopts the next start of the same
vendor in the scope, including one that arrived just before the `Moved` line.
Folio cannot tell apart processes that share one credential inside one scope;
what it guarantees is run-scoped (I4).

**Which end wins** — the first of: a `Left` or unsaid end (`SessionStep::Ended`,
`EndedUnsaid`) **of the run's own conversation**; the scope's end (the command's
mark finishing — the reaper's `settle_command` road — or, for an agent pane, the
child's exit); the child's exit; the next commit. The foreground-program
reading is **not** an end source: it names an image, not a process, at a
five-second cadence, and an answer about run A could end run B in the same child
(`crates/bt-platform/src/foreground_program.rs:3`; `foreground_program.rs:132`
checks only the incarnation).

**No reopening.** Each incarnation keeps its retired scopes and retired
conversations (`{vendor, id}` ended `Left`, unsaid or `Moved`). A line whose scope
or conversation is retired never recognises; a late hook line of an ended run
that lands after the next command started is dropped for run state by its
retired conversation. A hook line that names no conversation never opens a run.

**The ingress adapters** — the only callers of the run transitions: (1) the
attention routing (hook lines); (2) `deliver_osc_attention` (OSC rows); (3) the
reaper's command settle (`runtime/tabs.rs:3677`); (4) the reaper's child exit
(`runtime/tabs.rs:3706`, `:3749`); (5) `commit_child`. `folio mcp` is not one.

**Connections and principals** (for C6 and MC1). A tool connection is the
`folio mcp` process's session with Folio, named by an id the host issues at
`initialize`. It resolves its credential to `{session, incarnation}`. While a run
is open in that incarnation, a connection is **bound** to it — at `initialize`,
or when a run opens after the connection did (the usual order: an agent starts its
MCP servers before its first hook). A bound connection is refused `gone` once its
run ends and **never rebinds**. A connection with no run is **a program in the
pane** (MCN §3): it uses what needs no card, and a card it raises offers Allow and
Deny but not *Always allow*, since there is no program to record it against.
A connection made after a run ended, with no new run, is such a program — a
stale reconnect gets nothing of the ended run.

### 2.7 The run state and the vendor record: one aggregate

`AgentAccount` moves **whole** into the registry as the incarnation's
`AgentState` (§4 A3c): run scope, open and retired conversations, the record
(vendor family, resume id, folder, home, launch words, in plain types of
`bt-workbench`'s own), the resume's state (heard, not started, hand-back profile
and folder, title), the hand-back flag. Its methods become transitions keyed by
`{session, incarnation}`: `born` → the seed given to `reserve_child` for a
`Restore`; `started`, `hear`, `ended` → adapter (1); `settle_command` →
adapter (3); `child_ended`, `take_not_started` → adapter (4); the stand-in reset
at `finish_leaf_birth` (`main.rs:34317`) → `commit_child` with a `stood_in`
fact. The vendor tables (`agent_resume::vendor`, titles, launch tables) stay in
`bt-app`; the adapter passes the family and the scope as facts. **One persistence
composition path**: the layout writer (`main.rs:15113`) builds `AgentRecordV1`
from the registry's record, and nowhere else reads or writes it.

**Persistence and the schema** (through `SessionStore`'s door: `record` and
`flush_if_due`, `persist.rs:2559`, `:2604`; the registry writes no file).
`TermLeafV1` gains an optional `session` key, 32 lowercase hex digits; the
`agent` record keeps its v16–17 format. Schema 17 → 18:
`SESSION_SCHEMA_VERSION` (`crates/bt-persist/src/session.rs:62`) becomes 18, and
`SESSION_MIGRATIONS` (`crates/bt-persist/src/migrate.rs:998`, last row `16` at
`:1014`) gains `(17, migrate_session_v17_to_v18)`, which only takes the number
and invents no id (the v16 → v17 step's shape, `migrate.rs:1369`).
`LayoutNodeV1::degrade_in_place` (`layout.rs:347`) drops a `session` that is not
32 hex digits and keeps the pane. A pane read without an id, or with a dropped
one, is restored as `New`; a reminted id (§2.5) is written by the next save.
`DOCUMENT-KEYS.tsv` gains the key at 18.

**A resume never resurrects grants.** No grant is persisted except C5's *Always
allow*, keyed by agent program, configuration root, resource and class (MCN §5),
never by session or incarnation; it applies to a resumed run as a standing rule.

### 2.8 What each transition invalidates (RS §10 item 8)

| consumer | commit (restart, hand-back, fallback) | child exit | run end | session end | abort |
|---|---|---|---|---|---|
| attention capability, tool credential | refused | refused | — | refused | unmapped |
| grants keyed to the run or the incarnation | end | end | the run's end | end | — |
| C5 *Always allow* | stands | stands | stands | stands | stands |
| pending cards (V6a), frozen asker `{session, incarnation, agent_epoch}` | *No longer asked* | *No longer asked* | the run's | *No longer asked* | — |
| calls in flight; bound connections | `gone` | `gone` | `gone` | `gone` | `starting` calls refused |
| parked lines | replayed | — | — | dropped | dropped |
| the attention ledger (per incarnation, §3.2) | a fresh one | as today | the run's waits end | gone | — |
| C2's queue, command dedupe, seen watermark, subscriptions, push retractions | 0.5.1 and later (C2, L1, L3a, §5 of RS): each keys to the incarnation or the run and ends on the same columns | | | | |

## 3. Credentials, history, the view and the browser

### 3.1 `FOLIO_ATTENTION` stays attention-only (TF review item 1)

The attention capability (`AttentionAccount::capability`, `main.rs:8217`, minted
at `main.rs:33777`, injected at `:33851`–`33863`) is minted per incarnation by
`reserve_child` and injected into that child's command (and the fallback's,
§2.4). The tool credential `FOLIO_TOOL_CAP` (T2, RS §3.7, §4.7) gets its own slot
in the same reservation, held as a verifier only. Two types (`AttentionCap`,
`ToolCap`) and two lookups: the attention routing asks only the first, the tool
endpoint only the second. `FOLIO_PANE` stays diagnostic (`attention_wire.rs:9`)
and is never looked up.

### 3.2 Attention history across ledger resets and boots

The ledger's episode and generation counters are its own and restart with each
fresh ledger (`crates/bt-workbench/src/attention.rs:918`, the mint at `:1509`),
and a ledger is per incarnation, so `{session, episode}` could repeat after a
restart. Therefore **`Site` is `{session, incarnation}`**, and every trace line
names both; the attention trace file is appended across launches
(`attention_trace.rs:10`–`14`), so each process writes one `boot=` line before
its first line, and a reader qualifies what follows by it. Delayed in-process
references (`PasteTarget`, the formula menu's origin, `foreground_program`'s
request) name `{session, incarnation}`; they never outlive the boot.

### 3.3 Routing, and "own tab" at authorisation (RS §4.7)

`Registry::by_attention(cap)` answers `{session, incarnation}` with its state
(current, reserved, or nothing); the delivery then asks the binding where the
session is shown and charges that pane's frame allowance there. A grant's target
is `{session, incarnation}`, the run, or a resource, never a tab. When a call
needs "the caller's tab", C6 asks the binding at the call's admission.

### 3.4 What crosses a wire

`session`, `incarnation` and `agent_epoch` may (RS §4.1); `view` never — not in a
tool's answer (an agent sees a pane's `SessionId`), `Site`, an L2 line or a grant.
An L2 line names `{boot, session, incarnation, agent_epoch}`.

### 3.5 Panes that are not terminals: a new contract, owned by the browser note

A C1 session is a terminal session (RS §4.2). MC1's browser tools need a pane id
and "the caller's browser panes" (BMI §5), and BMI §9 does not define either.
**This note proposes, as a new decision**: a browser pane's id is 128 random bits
minted when it opens, never reissued in the boot; its opener is recorded as
`{session, incarnation, agent_epoch}`; a caller's browser panes are those whose
opener is the caller's current run; the pane outlives its opener's run (the
person closes it), but the opener's access ends with the run. **Its owner is the
browser note and its tickets** (BMI §9's `WebSeat`; tickets 10, 20 and 25), which
fold or replace it; nothing here builds it.

### 3.6 A4's WebView2 obligation

A4's row includes WebView2 generations (SD D-54's fact 20). Accounted, not
changed: each web seat's `WebMachine` (`webhost.rs:160`) owns a `generation`,
and every engine callback is admitted only against it — `on_environment`
(`:325`), `on_controller` (`:338`, which closes an orphan controller whose
generation is stale), `on_events_installed` (`:355`), `on_navigation_completed`
(`:371`). That already meets AR §4.2's class rule (the lifecycle owner issues the
epoch), and AR §4.2 names it as one of the two that work. It needs no session
identity, and A4 leaves it as it is; C4's one environment per profile adds an
environment-level generation, which is BMI §3's.

### 3.7 The last view, in 0.5.0 and later in 0.5

"A session ends when its last view is unbound" holds in **0.5.0**. RS §4.2 already
excepts a session sent to the background (roadmap S5, later in 0.5), which lives
with no view until Folio quits, and 0.6's tray generalises that. The registry
does not tie `end` to the view: `end` is called by the road that ends the pane,
and S5 adds a road that unbinds without calling it.

## 4. The migration, and its authority at each step

Every step is one commit with its tests; in no commit do two owners mint, inject,
hold or look up the same fact.

| step | what moves | authority after the commit |
|---|---|---|
| **A3a** | `bt_workbench::session`: the ids, counters, tokens, the record and its state machine (§2.3), tombstones (§2.5), the two credential maps, the run state with its transitions (§2.6, §2.7, unused); pure tests. No caller | unchanged |
| **A3b** | `App` holds the registry and `boot`; `TerminalPane` holds a `SessionId` and its reservation; the construction purposes (§2.4) and the launch/view split (§2.1); every road reserves, commits, aborts and reports exits (§2.3); **the attention capability is minted by `reserve_child`, injected from the reservation, held only in the registry and looked up only through `by_attention` — `AttentionAccount::capability` and `mint_capability`'s call in `create_leaf_session` go**; parked lines; the fallback seam in `bt-pty` (§2.4); `next_incarnation` and `ShellSession::incarnation` deleted, and `PasteTarget`, the formula menu's origin and `foreground_program`'s request name `{session, incarnation}` | the registry: `session`, `incarnation`, the attention capability |
| **A3c** | `AgentAccount` moves whole into the registry's run state (§2.7) with `agent_epoch` numbering; the five ingress adapters (§2.6) call its transitions; the layout writer composes `AgentRecordV1` from it | the registry: `agent_epoch`, `vendor_session` and the rest of the run state |
| **A3d** | `TermLeafV1.session`, schema 18, the migration step and degradation (§2.7); restore through `Registry::restore` with tombstones (§2.5) | the registry supplies; `SessionStore` stays the transaction owner |
| **A4** | `Site { session, incarnation }`; the attention ledger and its `WaitClock` leave `AttentionAccount` for the incarnation's record; every reader and mutator moves in the same commit — `deliver_attention` (`main.rs:23514`), `attention_delivery` (`:23472`), `settle_attention`, `deliver_osc_attention`, `answer_attention_in` (`runtime/attention.rs:1365`, `:1554`, `:1731`), `expire_leaf_attention` (`:1500`), the transfer's place surrender (`main.rs:47746`), and the readers in `runtime/frame.rs` and `runtime/palette.rs` (on `20e522be8`: 8 sites in `main.rs`, 7 in `runtime/attention.rs`, one each in the other two; the census is the authority). `Places` stays the window's. `bt-workbench` drops `bt-layout`; trace lines name `{session, incarnation}`, with the `boot=` line | the registry's record: the ledger |

The first revision's A4b (`vendor_session` alone) is folded into A3c: a partial
move would have left two owners of one record. T2 fills the tool-credential slot;
C6 adds the endpoint's resolution and the connection binding; V6a and C5 freeze
the asker on the card; A15 moves the mechanics.

## 5. The four invariants, and the interleavings

| invariant | test (crate · name) | ticket |
|---|---|---|
| I1 a move keeps identity | `bt-app` · `a_moved_pane_keeps_its_session_its_incarnation_and_its_capability` (`transfer_tab`, `pane_into_new_tab`, `move_seat_content`; an attention line from the moved pane reaches it in its new place) | A3b; T2 extends it to the tool credential |
| I2 a replacement invalidates capabilities | `bt-workbench` · `a_committed_child_refuses_the_previous_credentials`; `bt-app` · `a_restarted_shell_answers_nothing_to_its_predecessors_capability` (restart, hand-back, fallback) | A3a, A3b; T2 |
| I3 a pending card cannot authorise a replacement | `bt-app` · `a_card_pending_across_a_restart_authorises_nothing` | V6a, C5 (tickets 15, 22), on A3b's commit |
| I4 an agent's exit ends its run's access, the shell lives on | `bt-workbench` · `an_ended_run_resolves_to_no_agent_and_the_incarnation_stands`; `bt-app` · `after_an_agents_end_its_bound_connection_is_refused_and_the_shells_capability_still_answers` | A3c; C6 and MC1 (tickets 19, 23) |

**Acceptance cases the registry's tests carry** (A3a's pure tests unless marked
`bt-app`; each states what is refused, not only what passes):

1. **Reservation failure and retry**: a refused spawn aborts; the number is
   burnt; a second restart reserves the next number and commits.
2. **Close before landing** (`bt-app`): a pane closed while its child is being
   born aborts the reservation; the late birth result is `Stale` and its child is
   retired through the door, never installed.
3. **Exit before commit**: a successor that dies before its landing commits as
   exited; a `SessionStart` it parked opens no run.
4. **Late predecessor exit**: after a commit, the old incarnation's exit is
   `Stale` and the new one stays current.
5. **Predecessor exit while a successor is pending**: the old incarnation
   exits; the reservation stands and commits later.
6. **Hook then OSC, and OSC then hook**, in one scope: one run each time; the OSC
   run is adopted by the hook's conversation.
7. **Concurrent same-program agents in one scope**: the second start is foreign;
   its end does not end the run; its id never reaches the resume record.
8. **`/clear`**: `Moved` then the new start, and the new start then `Moved`: one
   run, its conversation the new one.
9. **Stale lines**: a late turn of a conversation ended `Left` lands in the next
   command's scope and opens nothing.
10. **Stale reconnect**: a connection bound to an ended run is refused; a new
    `initialize` with no open run is a program in the pane; with a new run open,
    it binds to that run and has none of the old run's grants.
11. **Same-boot restore after retirement** (`bt-app`): a session ends, its window
    is restored from the session file in the same process — the id is reminted,
    logged, and written at the next save.
12. **The fallback's credentials** (`bt-app`): the last-resort shell's
    environment holds the new incarnation's capability, not the dead child's.
13. **Exhaustion**: a session at the limit refuses a child; an incarnation at
    the limit opens no run.
14. **Credential types**: an attention capability presented to the tool lookup,
    and the reverse, resolve to nothing.

"One writer of `incarnation`" is checked by the ownership census's proven-writer
count (OC (b)2) at A3b, and by the absence of `next_incarnation`; a count alone
does not prove an old path is gone, so the A3b brief lists the deleted items.

## 6. Ledger rows, and the documents that change at implementation

- **D-1**: **narrowed** by A3 and A4 — the five C1 facts leave the window; the
  mechanics remain until A15.
- **D-54**: **narrowed** — the registry issues the class's epochs (reservations,
  incarnations, runs). Fact 14 (`LeafWake`) is untouched (`LeafWake::rebind`
  works; the wake moves with A15). Fact 20 (WebView2) is accounted in §3.6 and
  unchanged. Facts 2 and 3 are not session identity.
- **D-57**: **narrowed** — `Site` names a session, the `bt-layout` exception
  goes, the capability lookup moves into the crate.
- At A3/A4: AR §3.1's graph and §12.1; OC §5.4's guard entry and
  `bt-workbench/Cargo.toml`'s comment; `scripts/ci/check-crate-edges.ps1`'s
  expectations; `DOCUMENT-KEYS.tsv`; RS §4.1's "minted by the ledger" for
  `agent_epoch` and §4.2's restore row, which this note supersedes for 0.5. No
  door is added: the probe at a commit is `PtySession::try_wait`, the retirement
  of an abandoned child is `retire_session`, persistence is the store's door.

## 7. Decisions this note made that the plan did not settle

1. The registry is in `bt-workbench`, one per process on `App` (§2.1).
2. The configuration boundary: launch sampled at reservation, view
   configuration at view construction (§2.1).
3. `boot` minted per process; `host` not minted in 0.5.0 (§2.2).
4. Counters scoped by `boot`; `NonZeroU32`, checked; tombstones make every
   complete key unique in a boot (§2.2, §2.5).
5. The state machine: reserve, commit with a liveness probe, abort, checked
   tokens, generation-checked exits, parked lines (§2.3).
6. Construction purposes, and a `bt-pty` seam for the fallback's credentials
   (§2.4); the fallback is a new incarnation.
7. `agent_epoch` is the registry's, scoped by today's run scope (child or
   command); recognition per L4 only; adoption of an anonymous run; foreign
   agents; ends; no reopening (§2.6).
8. Connections bind to a run and never rebind; `initialize` recognises nothing
   (§2.6).
9. `AgentAccount` moves whole; one persistence path; schema 18 (§2.7).
10. `Site` is `{session, incarnation}`; a `boot=` line in the trace (§3.2).
11. The browser pane id and opener contract, proposed here, owned by the browser
    note (§3.5).
12. No stored reverse index from session to view (§1, §3.3).

## 8. Architecture impact

- **Facts touched**: the five of §1; `AgentAccount` whole; the attention ledger's
  holder (A4); `PasteTarget` and the other incarnation readers (new key);
  `TermLeafV1` (one key).
- **Doors**: none added; `PtySession::try_wait`, `retire_session` and
  `SessionStore::record` / `flush_if_due` are used as they are; `bt-pty`'s
  `spawn_last_resort` gains an argument, not a door.
- **Debt**: D-1, D-54 and D-57 narrowed (§6); none added.

## 9. Codex's first review: where each item went

1. **Inventory corrected**: run discrimination by command (§1, the `agent_epoch`
   row), every writer of the vendor record (§1, the `vendor_session` row), hook
   ancestry (§1, the closing paragraph). Adopted.
2. **Abort, generation-checked exits, early lines, dead-on-arrival children,
   abandoned completions**: §2.3. Adopted.
3. **Construction through deferred birth; the fallback's credentials**: §2.4.
   Adopted, with a `bt-pty` seam.
4. **Recognition against L4 and C6**: `initialize` recognises nothing; adoption
   of anonymous runs; foreign agents; run-qualified ends without the foreground
   reading; no reopening; the program-in-the-pane card path (§2.6). Adopted;
   the process-identity scheme of the first revision is withdrawn.
5. **No same-boot reuse; history qualified**: tombstones (§2.5); `Site`
   `{session, incarnation}` and the `boot=` line (§3.2). Adopted.
6. **A3b/A3c sequencing**: the capability's minting, injection, holding and lookup
   move together in A3b; runs and `AgentAccount` together in A3c (§4). Adopted.
7. **The vendor record's complete transfer**: one aggregate, one composition
   path, the 17 → 18 step spelled out (§2.7). Adopted; A4b folded into A3c.
8. **WebView2, the background exception, the browser contract**: §3.6, §3.7, and
   §3.5 marks the browser id and opener as new and names their owner. Adopted.
9. **Acceptance cases**: §5's fourteen. Adopted.
