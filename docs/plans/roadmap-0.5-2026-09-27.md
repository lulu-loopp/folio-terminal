# The 0.5 plan: every increment, where it comes from, what it needs, and a proposed slicing

Plan note, 2026-09-27. Docs only; it rules nothing. It gathers every feature
increment that has been ruled or asked for 0.5, gives each one row with its
source, its state, what it depends on and its size, draws the dependency graph,
and proposes a slicing into 0.5.0 and 0.5.x for the owner's ruling and a Codex
review.

**Revision (b), 2026-09-27, after the Codex review** (verdict *adopt with
changes*, 15 findings). New: §2.C (contracts that must precede their consumers),
§2.I (inherited release gates, which are not 0.5 increments), §9 (source
coverage), §10 (the revision record, finding by finding). Rows were corrected in
place and keep their ids; rows that the review asked to split carry a letter
(V9a/V9b …). §3 gained rows; §4, §5 and §6 were rewritten. Where this header and
the text below disagree with revision (a), revision (b) rules.

**Revision (c), 2026-09-27, after Codex's scoped check of (b)** (*one more
pass*: 11 findings closed, 4 partly; six new findings, all adopted). C2 gains
two modes; C3a gains the shared web read boundary and T4 the comment read
endpoint; I3, I4, I5 and I7 were reconciled; 0.5.8 promises P2's design only;
§9's locators were finished. No slice moved. §10 records it.

**Revision (d), 2026-09-27, the owner's rulings.** The owner's sentence of
2026-09-27: *"go with your recommendations throughout; but if the browser can
get several tabs early, do that; and agent conversation recovery is in 0.5,
right?"* Q1, Q5 and Q10 are ruled (Q10 in direction); the browser's several
pages are pulled forward as a new row **B1a** (0.5.1), and B1's design note
moves to 0.5.0; S1 and S2 are confirmed as 0.5 scope where (c) put them; the
D-41 cells (A10, I7) are aligned to the ledger's own words; §3 gains rows 22
and 23. §10 records it cell by cell.

**Revision (e), 2026-09-27, after Codex's scoped check of (d)** (*merge with
edits*; findings 1–4 adopted, 5 and 6 pass, 7 is the ledger's and goes to main
separately). B1a keeps 0.5.1, but its prerequisite is now a page-set lifecycle
contract in B1's 0.5.0 note, which C3a consumes too; B1a is M, provisional, and
states its lifetime and link promises; §3 gains row 24 (DESIGN §7.12, and the
§7.9 ① and ⑧ assumptions, extended rather than repealed). §10 records it.

**Revision (f), 2026-09-27: the session domain façade and the reply ruling.**
A new row **A15**, the session domain façade (the remote-seam note's "SD",
`docs/plans/design/remote-seam-2026-09-27.md` at commit 7fd826f9), lands
after A3 and A4 and before L1, L3a, C2, T1, T2, S1, V10 and A9, first in
0.5.0's engineering line. The owner's ruling of 2026-09-27 on the reply
supersedes §3 row 21's paste-only: the reply follows its view: the conversation view sends to the agent; a terminal view sends keystrokes as typed, Enter included; no paste-without-Enter mode (C2, S2, V11, Q31). C1 names
the child-process generation and the agent epoch separately. §10 records it.

**Revision (g), 2026-09-28: background services.** The owner asked for a way
to start background services (dev servers, watchers, tunnels) without a
terminal pane standing in the foreground, and a panel to start and stop them;
he ruled the coordinator's proposal on 2026-09-28 (*"可以,照此做,UI 到时候要设计"*).
Two new rows in §2.S: **S5**, the primitives — a service **is** a session with
no bound view, sent to the background and brought forward by binding a view
(0.5.7, the version after V10's, where T5's tiers exist for its two tool verbs)
— and **S6**, the services panel and the declared list per project folder
(version unassigned, after S5). §3 gains row 25 (a session may
now outlive its last view in 0.5, for a service only); §4.2 gains the "no
second process model" contract. §10 records it.

**Revision (h), 2026-11-30: the owner's reprioritisation.** The owner's words
of 2026-11-30, relayed by the coordinator: the task board *"feels useless
now"*; what would be useful is **(1) browser multi-instance** — each browser
pane its own isolated browser environment, so several agents' Playwright skills
do not collide; **(2) Folio's own MCP server** — agents drive Folio's panes,
browser panes and cards through MCP; **(3) outside services at Folio's level**,
e-mail first, for every agent. The same day he ruled the shape of (3): **Folio's
own MCP server is the one door every agent gets** (one entry per agent
configuration, Folio's), and behind it Folio provides the services itself —
**built-in connectors** it implements (e-mail and calendar first), whose tokens
only Folio holds, in the system's own secret store, and **hosted third-party MCP
servers** that Folio starts and re-exposes through its own server. Writes go
through the "needs you" card, with *always allow* per agent and account; every
call is logged; an account is switched once, in Folio's Settings. Two more
rulings the same day: **the appearance work moves to a later slice** — the
D-rows (tokens, icons, overlay translucency, whole-window drafts), the O-rows
(pane menu, where × what panel, Recent view, merging, groups) and the V-rows
(agent rail, rows, cards, badges, float) are not in 0.5.0–0.5.2, because
*the current look is fine*; the one view that stays early is **S2, the
conversation view**; and **quota is Glance's AI module, ported** — the
owner's other program, Glance, already reads what AI tools spent and their
accounts' windows, so Folio ports its readers (Q1, Q2) once Glance shows every
signed-in account side by side, not before, and builds only the UI (Q3–Q6),
which 0.5.1 builds against a fixture of the port's schema; Folio may now read a
vendor CLI's own sign-in to ask that vendor for its usage, read-only (§3 row 33,
reversing 2026-09-15). New rows **B1b** (browser multi-instance), **MC1** (Folio's MCP
server) and **MC2** (Folio's connectors behind its MCP); new contracts
**C4** (web environments), **C5** (the grant door) and **C6** (Folio's tool
namespace and routing); V6 splits into **V6a** (the card, in today's look) and
**V6b**; the agent list's rows (V1–V4, V8) and a new row **V14** (the task
board) are parked, kept and not deleted. §1.1 records what 0.4.6–0.4.10
already shipped. §5 is re-sliced in the owner's order: 0.5.0 the browser, the
MCP server and the connectors; 0.5.1 the conversation view and the quota UI (the port when Glance is ready); 0.5.2 the
selection and comment rows; the appearance, agent-list and board rows after.
§6 gains Q32–Q37; §3 gains rows 26–33. The design notes
are `docs/plans/design/browser-multi-instance-2026-11-30.md` and
`docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`. §10 records it cell
by cell. The rows M1 and M2 already name the Mac's menu bar and gear (§2.M), so
the new MCP rows take **MC1** and **MC2**.

**Revision (i), 2026-11-30: the owner's rulings on Q32–Q37.** The owner's
instruction the same day: *have Codex review them; if they are fine, go as
recommended*. Codex agreed with Q33, Q36 and Q37, asked for Q32's basis to be
verified, and changed Q34 and Q35; the coordinator adopted both changes and the
verify item. So: the mail preview runs in Google's *Testing* status, with the
restricted-scope assessment question put to Google first (Q32); macOS keeps a
data store per profile and Folio's own browser tools, with Playwright's own
browser hosted per agent (Q33); a raw debugging endpoint opens only for a Blank
profile an agent opened, and a signed-in profile gets none in 0.5.0 (Q34);
*Always allow* keeps its matrix and gains its key, frozen payloads, the
every-route social rule and revocation in flight, and the token broker is said
plainly not to be an OS boundary (Q35); Folio's entry goes into the user scope
of the folder the pane's launch environment names (Q36); I1's rows, C1, A3, A4
and a bounded A15 are 0.5.0, the untrusted-result envelope with them (Q37).
Cells: §6 Q32–Q37; B1b, C4, C5, C6, A15, MC1, MC2, T6, V6a, V9b; §3 row 26;
§1.1; §5.0; §9; §10; the two design notes.

**Revision (j), 2026-12-01: the spikes' facts.** Five spikes ran before the
first tickets (`trace/tickets-05/spikes/SPIKES-2026-12-01.md`, the
coordinator's records): S-1 WebView2's DevTools endpoint, S-2 Playwright over
CDP, S-3 macOS data stores, S-4 Claude Code's MCP registration, S-5 Codex's.
Each is now a fact with its date and its spike as source, and the design
changes where a fact requires it: the endpoint's port is read from
`EBWebView\DevToolsActivePort` after the first controller, and a stale file is
no endpoint; **an agent's pane
closing ends the whole browser**, because windows the agent opened through the
endpoint keep it alive; `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` is removed from
the environment Folio hands to WebView2, and the machine policy is documented;
the CDP road is **the agent's own disposable browser** (recommended: Folio's
gate covers the pane's own view, the agent's own windows end with the pane,
downloads go to a per-pane folder); **Codex's entry carries `env_vars`**, and
`.claude.json` is checked by parsed value, not by bytes, because Claude Code
rewrites it whole. A macOS profile is keyed by a UUID. New spikes S-7 (still owed)
and S-8 (download control). Cells: B1b, C4, C5, MC1, T6; §5.0; §9; §10; the two
design notes.

**Revision (k), 2026-12-01: the connectors take no Google review.** The
owner's ruling of 2026-12-01, relayed by the coordinator. The connectors'
purpose is restated, unchanged: one sign-in in Folio, held by Folio alone,
used by every agent of every account through Folio's one MCP entry, so a
change of account or agent needs no reconnection. What changes is how Folio
connects, so that Google's restricted-scope verification and its annual
security assessment are not needed at all: **mail over IMAP and SMTP with an
app password** (no Gmail API, no OAuth for mail); **calendar reads from the
calendar's private ICS address**, pasted once; **calendar writes through
Folio's own OAuth client in Google's unverified *In production* state**, whose
calendar scopes are *sensitive*, not *restricted*, and whose verification is
submitted only when the preview approaches the user cap. Outlook.com takes no
password over IMAP since 2024, so its road is Microsoft's OAuth, a later point
release. **Q32 is closed** (made moot, not answered), and its verify item goes
with it. Google's pages were read again on 2026-12-01; where they say less
than the ruling's words, the text says what the pages say (§6 Q32, MC2).
Cells: MC2; V9b; §3 row 34; §5.0; §6's intro and Q32; §9 (three rows); §10;
the MCP note.

**Revision (l), 2026-12-03: the contracts after Codex's reviews.** Codex
reviewed C4, C5 and C6 read-only (ticket 2 of the 0.5.0 ticket plan; the
reviews are in `trace/tickets-05/reviews/`, the coordinator's records), and
returned *rework* on all three; none reopened Q33–Q37 or revision (k). Every
finding is adopted into the two design notes. The ones that are product
choices are written as open questions of the owner's packet for 0.5.0
(`trace/tickets-05/00-OWNER-PACKET-0.5.0.md`, the coordinator's records), each
with the recommended answer as the default the tickets assume: Q2 (the grant
card's interaction, D-8's row), Q3 (the CDP road), Q4 (a policy from outside),
Q5 (the cap N, default 4, measured), Q7 (what *Always allow* is keyed on), Q8
(a hosted server's write), Q9 (how long Allow holds), Q10 (revoke after
dispatch), Q11 (when the log cannot be written). C4 gains one owner per
environment, a kept process handle for the delayed kill, cleanup after Folio's
own crash, the complete list of WebView2's overrides from outside, and
narrower safety words; its platform slice may precede A4. C5 gains the
execution record, the precedence order and honest revoke outcomes; C6 the
effect-admission point, the envelope's grammar, a collision-proof namespace
and the outcomes that keep a timeout apart from *not executed*. §10 records
it finding by finding. Cells: C4, C5, C6, B1b, MC1, MC2; §4.2; §6 Q33's
superseded wording; §10; the two design notes.

**Revision (m), 2026-12-04: downloads under a CDP client.** Spike S-8 ran on
2026-12-03 (`trace/tickets-05/spikes/SPIKE-S8-DOWNLOADS-2026-12-03.md`, the
coordinator's records) and answered revision (j)'s question no: the profile's
download folder does not hold against a client's `Browser.setDownloadBehavior`,
and nothing on the host side does. What holds is Folio's own CDP connection,
told of every download and able to cancel it. The coordinator ruled on
2026-12-03 (rule A): **an agent's Blank pane allows no downloads at all in
0.5.0**; every other pane keeps today's handler; the per-pane download folder
becomes a later rule B, open. Whether a page can read `/json/list` is
answered: no. Cells: C4, C5, B1b; §5.0's acceptance; §9; §10; the browser
note §3, §7–§11.

The owner's ask (2026-09-27): *"Shouldn't all the feature increments 0.5 is to
implement be gathered up, with their dependencies worked out, and written into
one plan-and-schedule document?"* His leaning the same day: design once,
implement in small versions; 0.5.0 is the foundations plus the first visible
surfaces.

## 0. How to read this

- **Rows are cited, not invented.** Every row names its source and the date of
  the ruling or ask. Where a feature has no design note yet, the row says so and
  sizes the **design** work, not the feature.
- **States.** *ruled* — the owner decided it (structure or behaviour; the look is
  still decided at birth on a real window, per the workbench note §1).
  *asked* — the owner asked for it and nothing more is decided. *proposed* — the
  coordinator or a review proposed it and the owner has not ruled. *open* — an
  explicit question is pending. *in flight* — a ticket exists.
- **Later wins.** Where two dated sources disagree, the later one is taken and
  §3 lists the conflict, so nobody re-litigates it silently (the owner's rule of
  2026-09-20: rulings follow their premises and change with them).
- **Sizes** are the repository's ticket sizes: S, S–M, M, L. They are estimates
  unless the source gives one (then the source's size is used). An item marked
  *design* is sized as the design note.
- **No dates.** §7.

### 0.1 Sources and their short names

In the repository:

| short | file |
|---|---|
| WB | `docs/plans/design/agent-workbench-0.5-2026-09-20.md` (revisions 1–5; §11–§14 rule over §2–§10) |
| OC | `docs/plans/design/ownership-census-2026-09-25.md` (§5 `bt-workbench`, §6 and (b)8 tickets, (b)3 roles, owner rulings 2026-09-25) |
| SD | `docs/plans/structural-debt.md` (rows D-n) |
| AR | `docs/ARCHITECTURE.md` (§12: what 0.5 and 0.6 require of today's code) |
| TD | `docs/plans/design/thread-door-2026-09-26.md` |
| WTB | `docs/plans/design/window-thread-budget-2026-09-25.md` |
| SURVEY | `docs/plans/agents/agent-coverage-survey-2026-09-22.md` (landed 2026-12-03, G1; it replaced `agent-survey-2026-09-20.md`) |
| MCPSURVEY | `docs/plans/agents/mcp-registration-survey-2026-12-03.md` (T6's pin) |

Outside the repository (the coordinator's records, read-only; named by file,
not by location):

| short | record |
|---|---|
| IDX | the 0.4.4–0.4.7 ticket index (`tickets-044/00-INDEX.md`) |
| PS n | the prototype's status file (`proto/STATUS.md`), owner review item *n* |
| TF | `design-agent-tool-face-2026-09-24.md` (the coordinator's records): the tool-face design note, its folded Codex review and the owner's rulings; the rulings at its end rule over its original §§1–6 |
| mem:*name* | the coordinator memory note whose file is exactly `name.md`, cited with the date of the line used |

`docs/handoff/HANDOFF-2026-08-21.md` was read and holds nothing about 0.5 later
than 2026-09-15. `CHANGELOG.md` *Unreleased* holds 0.4.6 work: the updater's
pieces, the ownership census (*Internal*), and fixes to web-engine recovery,
formula redraw and picture paste (*Fixed*); none of it is a 0.5 increment.
`docs/plans/release/plan.md` is the 0.1 release gate plan and has no 0.5
content. No `docs/plans/roadmap*.md` existed before this file.

## 1. Where 0.5 starts from

These are the preconditions the sources already set; none is a 0.5 increment.
Revision (b) turns them into named gates with closures (§2.I): 0.5.0's
implementation starts after I1–I6 close, and moving any of them into 0.5 needs a
dated owner ruling (§6 Q23). Revision (a)'s fallback ("whatever of A1–A5 0.4.7
did not finish" rides in 0.5.0) is withdrawn.

1. **The architecture ledger reads zero at the end of 0.4.7** (SD header,
   2026-09-23; versions ruled 2026-09-24). 0.4.7 carries the first slices the
   owner wanted before 0.5: D-1, D-9, D-12, D-15, D-17 (SD, "The versions").
   Only D-43, D-44 and D-59 stay deferred — and D-41, whose construction the
   owner deferred pending a measurement-based decision (WTB §R-E; gate I7,
   revision (c)). D-41 is not repaid; it is a conditional exception, not a
   prerequisite.
2. **`docs/design/UI-DEVIATIONS.md` is empty before 0.5 starts** (owner
   2026-09-22/23; IDX §0.4.5 exit criterion). "UI unification is finished in
   0.4; 0.5 only adds new things" (mem:ui-design-05-approach-0922, 2026-09-23).
3. **The 0.5 design is the mock0920 prototype**, not the style-ref sample, which
   is kept for the mobile app (mem:ui-05-design-pick-0926, 2026-09-26).
4. **New 0.5 subsystems are born outside `Runtime`** — the attention ledger, the
   notification model, the agent list, the outward CLI/MCP — as their own module
   or crate with a stated interface; every 0.5 design note carries a "where it
   lives, what its interface is" section (mem:dependency-direction-and-split-0921,
   2026-09-21; AR §12.3).
5. **0.5 is the agent workbench; remote is 0.6** (mem:ui-agent-workbench-scope,
   2026-09-18: *"I can live with RustDesk for remote for now"*); 0.5 leaves room
   for remote. The owner's words on the payoff, also the pitch: *the whole of
   Folio can be driven by an agent* (WB §2; mem:product-philosophy-extensibility,
   2026-09-20).

### 1.1 What 0.4.6–0.4.10 already shipped, and where the gates stand (revision (h))

0.4.9 was not published; 0.4.10 carries its work (`CHANGELOG.md:13`). Read
against `CHANGELOG.md` and `docs/plans/structural-debt.md` on main at
`290bdd9b5`. A row marked here is not listed as pending work below; its cell
says what is left.

| row | what shipped | proof | what is left in 0.5 |
|---|---|---|---|
| S1 | **Shipped in part in 0.4.10.** A pane where Claude Code or Codex ran comes back after a restart with that agent resuming the same conversation in the same folder, on Windows and macOS; a session that cannot resume opens the shell and says so; Settings ▸ Agents ▸ *Resume agents after restart* turns it off; the agent's own start flags come back | `CHANGELOG.md:25`, `:26`, `:28` | the two-layer session lists, a Recent row that resumes on a click (O1b), lazy versus immediate resume (Q13), the empty-session and resume-chain rules |
| S3a | **Shipped in 0.4.7 and 0.4.8.** `[Image #N]` on Claude Code's input line is a link to the pasted picture, with the transcript's hover card; every pasted picture's link opens, not only the last | `CHANGELOG.md:289`, `:228` | nothing; S3b (the thumbnail in the conversation view) stays with S2 |
| L5 | **Shipped before 0.5.** The turn's-end notification has its own switch since 0.1.0 and carries the agent's own sentence since 0.1.1; `turn_end_notification` defaults to true | `CHANGELOG.md:4579`, `:4349`; `crates/bt-persist/src/settings.rs:135` | nothing; the row's migration was conditional and is not needed |
| V5 | **Shipped in part.** A window out of reach raises a system notification carrying the program's own words (0.1.0) | `CHANGELOG.md:4575` | the in-Folio notification as one object across windows, its expansion and its routing (the rest of the row) |
| §3 row 25, S5 | **Shipped in 0.4.10.** Closing the last window keeps Folio running with its shells and agents: the notification area on Windows (its icon shows an agent working, finished or waiting), the Dock on macOS; *Keep running when closed* turns it off | `CHANGELOG.md:34` | quitting still ends every session; a service is still S5's no-view session; the remote-seam note's tray host for a session with no window at all stays 0.6 |
| S1 (pinned tabs) | **Shipped in 0.4.6.** A reboot or logout saves the layout like a quit, and pinned tabs come back with their panes | `CHANGELOG.md:482` | — |

**The gates.** I1–I6 have not closed. On the ledger, D-6 and D-49 (A8) are
repaid (`structural-debt.md:418`, `:461`), and so are D-35, D-36, D-39, D-40,
D-70, D-76 and D-78 (`:447`, `:448`, `:451`, `:452`, `:482`, `:488`, `:490`);
D-1, D-9, D-12, D-17 and D-54 — gate I1's rows A3, A6, A12, A5 and A4 — are
open and now carry **0.5** in their version cells (`:413`, `:421`, `:424`,
`:429`, `:466`; re-versioned on 2026-10-08, J4). So I1 is no longer a gate
before 0.5: its rows are 0.5 work. §5 places them, and §6 Q37 asked the owner to
confirm, which Q23 required; he confirmed it on 2026-11-30 (revision (i)).

## 2. The inventory

Grouped by area. *Depends on* names rows of this table. Open decisions are
numbered into §6 where the owner must answer them.

### 2.I Inherited release gates (not 0.5 increments)

Each gate names the rows it covers and its closure. None is counted as a 0.5
feature.

| id | gate | rows and tickets it covers | source | state | named closure |
|---|---|---|---|---|---|
| I1 | The first slices the owner wanted before 0.5 | A3 (D-1), A4 (D-54), A5 (D-17), A6 (D-9), A12 (D-12, D-15); C1 is their note | SD "The versions" (owner, 2026-09-24) | ruled (0.4.7) | each row repaid on the ledger |
| I2 | `docs/design/UI-DEVIATIONS.md` at zero | 0.4.5 tickets 23–31 | IDX 0.4.5 exit criterion (owner, 2026-09-22/23) | ruled | the file's Totals line reads 0 |
| I3 | The rest of the architecture ledger | A1 (census-4: D-57, D-48), A2 (census-5a/5b: D-8), A8 (the other 0.4.7 rows), D3 (D-65, D-66) | SD header and table | ruled (0.4.6 / 0.4.7) | the ledger reads zero at the end of 0.4.7, except D-43, D-44 and D-59 (deferred with reasons) and D-41 (I7's conditional exception); **D-47's document half** — row 20's preserving save, which WTB §R-F leaves separately designed and which B8 does not repay — closes by its own reviewed design, on the version the ledger gives it |
| I4 | The thread door's remaining families and the lint | A11 = TD A2b–A2e | TD (i)1 | ruled 0.4.6; all four move together to 0.4.7 only if capacity requires, with the pending-lint statement kept | the lint established on both product jobs (A2e), the bare-site list empty and deleted. An empty list proves every listed effect goes through a door; it repays none of the effects the doors record. **The transport-authority residual** — `bt-pty`'s transport waits are fenced by owner and count, not by thread authority (TD (c)6 item 1, (i)5) — is carried as its own debt row, which TD's revision (k) opens, on the version (k) gives it |
| I5 | The window-thread budget's remaining tickets | engineering A4 (the earliest window's allowance) and B4–B9 (the marks record and the stores on the storage lane, PSReadLine observation, the macOS locale, the macOS watcher's lifecycle, device recovery on a worker); B10 (the window thread's file observation), whose brief and allocation TD's revision (k) writes | WTB §R-F; its §C-8 ("the rest of (b)'s §R-F is unchanged"); TD §11 (B4, B7, B9 need A1b's `WorkerCtx`); TD (j)9, (j)10 (revision (k) owns B10's brief and the transport debt row) | ruled (0.4.6) | **Work, not bookkeeping:** A4's `TurnAllowance`, taken from the earliest active window's `FrameClock`, is implemented and the search walk and the idle calls consult it, *and* the aggregate-scheduling row it opens is written; B4–B9 land, repaying D-34, D-35, D-36, D-39, D-40, D-42, D-77 and D-47's store-writes half (its document half is I3's); B10 lands per (k), and every registry row it owes is repaid or carries a written disposition. A written debt row is a record, never a repayment |
| I6 | The lane contract's declared failures | D-70…D-76 (they are declared failures, not closed by the contract's existence) | SD (A5, 2026-09-25) | ruled (0.4.6, with D-33) | `lane::EXPECTED_FAILURES` empty; D-33 repaid |
| I7 | The presentation-lane decision | A10 = D-41 | WTB §R-E ("D-41, the decision restated", which replaces WTB §4's paragraph): the owner deferred construction on 2026-09-24 until the self-inflicted waits were fixed and measured. **This is the newer ruling** (revision (c)). **The ledger's row, as it reads on main** (revision (d)): version "0.4.5 — presenting off the input thread is the typing-stability work"; status "open — since ticket 37 a presented picture is a pair (frame and metrics: `SeatSignature::metrics`, `LeafSession::presented_metrics`), and the lane must carry both". The ledger itself records the deferral elsewhere: its by-version note (2026-09-25, A5) says "the owner deferred the presentation lane, its second client", and its D-42 row reads "independent of D-41 (budget note R8, 2026-09-26)". The 0.4.5 tag exists and the ledger's 0.4.5 line counts two rows open, D-41 one of them (D-64 the other). The version cell is the ledger's to change, not this plan's | open (construction and its version) | the owner's measurement-based decision: a version on the row, or `deferred →` with a reason. The deferral does not repay D-41. A conditional exception to I3's ledger-zero; it does not block 0.5.0 |

### 2.C Contracts that must precede their consumers

New in revision (b) (review findings 1–3). Each is a design contract with its
own note; its consumers may not ship before it.

| id | contract | what it fixes | source | state | depends on | size | dependents |
|---|---|---|---|---|---|---|---|
| C1 | Session identity and lifecycle | Five distinct things: a stable **session id**; its **incarnation**, the **child-process generation** (a new child process, a new incarnation); its **`agent_epoch`**, one recognised agent run inside that child, named separately because an agent typed into a running shell starts and ends without a new child (revision (f); remote-seam note §4.1, §10); the **view address** (tab, seat, window); the **vendor conversation / resume id**. A move changes the view binding, not the session; a replacement invalidates credentials and stale operations; a resume never resurrects grants. The rail's "one live row per pane" stays a presentation rule | OC §5.1 step 3 and (b)6; AR §12.1; SD D-1, D-54; TF review items 1–3 (owner, 2026-09-24); WB §13.2 (the earlier view address) | ruled (direction); note written 2026-12-03 (`docs/plans/design/session-identity-2026-12-03.md`), review owed | — | M (a Codex-reviewed note; implemented by A3/A4) | A3, A4, A15, L1, L3a, T1, T2, S1, S2, V10, R2 |
| C2 | Typed-input admission | One admission mechanism for every text Folio types into a pane for someone, with **two modes each operation declares** (revision (c)): **paste-only** — the text lands on the input line, no Enter, the agent's own draft preserved (WB §13.3.1) — **superseded for every reply by the owner's ruling of 2026-09-27** (revision (f), §3 row 21): the reply follows its view: the conversation view sends to the agent; a terminal view sends keystrokes as typed, Enter included; no paste-without-Enter mode; paste-only remains only where a tool verb declares it (TF's `send --no-enter`); **paste-and-submit** — paste and submission admitted as one ordered operation on the session's transport, Enter outside the bracketed payload, only when that operation asks for it (comment Send, TF R1; TF's `send --no-enter` is the typing verb's paste-only form); readiness is WB §11.7's full predicate (a turn boundary, no permission or quota wait, disarmed by a new event); `Queued` is not consumed; a refused batch stays pending with its reason; a failed send is never a person's answer; the draft is the composer's, the sent batch is immutable and the target session's, with a stated retention; the envelope and read schema (labelled fields, a line saying source fields are untrusted reference data, escaping, bounds). It does not require PTY birth/resize off the window thread, and a person pressing Send grants no agent a typing tier | TF review items 2–6 and the owner's rulings (2026-09-24); WB §11.7.3, §12.4.7, §13.3.1; AR §12.3 | ruled (the adopted review); note owed | C1, A3, A15 | M (note) + M (core) | T9a (paste-and-submit), V11 and S2's reply (sent to the agent, revision (f)), V10's input line (a terminal view: keystrokes as typed, Enter included; revision (f), Q31), T5 and T3b (per verb), V6's terminal-bound input |
| C3 | Web-page ownership and admission | Page identity and navigation revision; the owning pane versus a view; profile and grants (revision (h): the profile half is **C4**, brought forward to 0.5.0, and the grant half's door is **C5**); native thread affinity; rehost, close and crash; what happens to a late callback or DOM result. **C3a** is its narrow half — selection extraction and drawing above the native page, the search float's focus boundary, and (revision (c)) **the shared web read boundary**: page and navigation identity (revision (d), sharpened in (e): C3a consumes the page-set owner, lifetime and navigation-invalidation contract of B1's note, since B1a gives a pane several pages before C3a lands; its DOM-result revision checks stay C3a's own work, because an engine incarnation is not a document-navigation revision), access on the owning thread, and rejection of a stale DOM result — enough for adapters and readers over today's browser; **C3** whole precedes the browser's promotion | OC's census (`WindowRuntime.web`) and (b)3 (the download tool versus four failure states); SD D-54 (WebView2 generations); AR §5.2, §5.3 row 21; `webhost::WebSeat` (generation-checked asynchronous work, rehost, close/rebuild) | proposed by the review; note owed | C1 | S–M (C3a) + M (C3 note) | T8, T10, T11, T4's web readers (C3a); T12, B1, B2, B3 (C3) |
| C4 | Web environments: one per profile (revision (h)) | **C3's profile half, carved out and brought forward.** Today the product makes one WebView2 environment per process over one user data folder (`crates/bt-platform/src/webview.rs:814`–`825`; the folder is `bt_app::webhost::user_data_folder`, `crates/bt-app/src/webhost.rs:695`, `:749`), and macOS uses the application's default `WKWebsiteDataStore` (`crates/bt-platform/src/macos_webview.rs:1531`). C4 fixes: a **profile** as the unit of isolation (a blank profile, which is temporary, or a named profile, which keeps a sign-in); **one environment per open profile**, never two over one folder; which pane is in which environment; the **debugging endpoint** an environment may open — when, on which address, how its port is learned, who is told, and when it closes (Q34, ruled 2026-11-30: only the environment of a Blank profile whose pane an agent opened, loopback only, told only to that agent, closed with the pane; a named profile's environment never has one in 0.5.0); the spare and warm-up machinery per environment rather than per process; what a crash or a runtime update does to one environment and not to the others; macOS's equivalent (a data store per profile, no debugging endpoint). **Revision (j), the spikes' facts** (spikes S-1 and S-3, 2026-12-01): the port is read from `<folder>\EBWebView\DevToolsActivePort`, which appears only once the environment's first controller exists and is left stale, its dead port in it, after an exit or a crash — so Folio reads it after the pane's controller is created and tells the agent the port only once `/json/version` answers with the file's browser path; a stale file is no endpoint, in the start's sweep too. The port is loopback-only and refuses a WebSocket carrying any `Origin` header with 403, so a page cannot open the protocol's connection — not authentication; a page cannot read `/json/list` over plain HTTP either, since the endpoint sends no `Access-Control-Allow-Origin` (spike S-8, 2026-12-03). **The pane's close ends the whole browser**: windows an agent opened through the endpoint keep the browser process and its port alive after the pane's controller closes, so Folio sends CDP `Browser.close`, ends the process if it has not exited within a bound, and holds the environment until `BrowserProcessExited`. **`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` and the machine policy are appended to Folio's arguments**, so Folio's own environments are created with that variable removed from the process environment Folio hands to WebView2 (every environment of the process, agents' Blank ones included, gets only Folio's arguments); the policy is the administrator's and is documented. **Revision (l), after Codex's review (2026-12-03, *rework*)**: one creation request per key stated exactly (one current, adoptable request; a retry while an earlier native call is outstanding refused; a late completion matched by the entry's lifetime); **one owner per environment** holding its COM reference, its exit subscription, its state and its cleanup, apart from every pane, so a crash or a runtime update invalidates it once; **the delayed kill goes through a process handle kept from the browser's start**, checked by its creation time and executable, never through a bare process id, and `TerminateProcess` only starts the end, the folder deleted only after `BrowserProcessExited`; every close step idempotent and resumable, the endpoint withdrawn from replies when closing starts; **after Folio's own crash**, a cleanup record per Blank pane lets the next start end a still-running browser whose identity checks and delete its folder, never a folder no record names, another instance's or a named profile's; the endpoint published only for the current environment lifetime and browser; **the complete list of overrides from outside**, from Microsoft's *Globals* page for the WebView2 Win32 API (read 2026-12-03): `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` (appended), `WEBVIEW2_USER_DATA_FOLDER` and `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` (replacing), `WEBVIEW2_RELEASE_CHANNELS` and `WEBVIEW2_CHANNEL_SEARCH_KIND`, the two script-debugger variables, and the registry's `Software\Policies\Microsoft\Edge\WebView2` values under `HKLM` then `HKCU`, named for the program or `*` — the six variables removed once at process entry, before any route can create an environment, the registry's values read and not changed, what Folio refuses on finding one open as the owner's packet Q4 (default: an agent's Blank refused for added arguments, every profile but Folio's own for a folder override); the loopback HTTP and WebSocket path for `Browser.close` over WinHTTP, whose features are already on (the browser note §3, §8, §9, §10). On macOS a profile's record holds its store's UUID (the name is Folio's label); a store is removed only after every view of that profile is gone ("Data store is in use" otherwise), its UUID then forgotten, since reopening a removed UUID makes a new empty store; a Blank profile's UUID store is removed at pane close. **Revision (m), downloads under a CDP client** (spike S-8, 2026-12-03): WebView2's `DownloadStarting` handler, which today cancels every download, is not raised at all once any CDP client sets `Browser.setDownloadBehavior`; that setting is one per browser, the last caller wins, and a client can undo Folio's; `Page.setDownloadBehavior` shares the same slot; the host's own DevTools call is refused both ("Not allowed"), and the profile's `DefaultDownloadFolderPath` is ignored under a client's setting. Folio's own CDP connection, opened with `{ behavior: "default", eventsEnabled: true }`, is told of every download in the browser and `Browser.cancelDownload` stops it at 0 bytes, even against a Playwright client's default connection. So the environment's owner holds **Folio's own CDP connection** for every agent's Blank environment, opened before the endpoint is told to anyone and kept until `BrowserProcessExited` (the same WinHTTP WebSocket that sends `Browser.close`); it never sets `allow` or `allowAndName` itself; a lost connection closes the pane. Written in `docs/plans/design/browser-multi-instance-2026-11-30.md` §2–§5, reviewed by Codex before B1b is built | the owner's words of 2026-11-30; mem:browser-05-multi-instance-1103 (2026-11-03: one pane, one WebView2 environment, its own debugging port); B2 (a separate profile by default); `docs/plans/web-preview/plan.md` §0 (one environment per process); spikes S-1 and S-3 (2026-12-01, revision (j)); spike S-8 (2026-12-03, revision (m)) | asked (the owner, 2026-11-03 and 2026-11-30); note written, reviewed 2026-12-03, reworked (revision (l)); the download connection added (revision (m), 2026-12-04) | A4 (D-54's WebView2 generations) for any minting or moving of a session or controller generation; the platform slice (the map, adoption, invalidation, the spare's epoch by profile) may precede A4, `ControllerSlots` staying per host (revision (l)) | M (note, written) | B1b, MC1's browser tools, B2, B1 |
| C5 | The grant door (revision (h)) | **Folio's own question, which Folio itself enforces.** Who asks: an agent, named as C6 names a caller. What it asks for: a Folio tool tier (T3a, T3b), a named browser profile (B1b), a connector account's read or write (MC2), a hosted server (MC2). The answers: **Allow** (this once), **Deny**, **Always allow** (recorded for this agent program and this resource until revoked; Q35, ruled 2026-11-30: the grant's key is the agent program, its canonical configuration root, a stable resource id and the operation class). Where *always* is recorded and how it is revoked (Settings ▸ Agents ▸ *Authorised*, V9b); a revoke ends the access already in flight under it. The account and the payload a card shows are frozen when it is shown and re-validated when the call runs. One master switch, *Signed-in profiles are always allowed*, off by default. What can never be always-allowed (Q35): a social site's post, reply or like, on every route — Folio's tools, a hosted server's, the browser tools — whatever the master switch, a server grant or a hosted tool's `readOnlyHint` says (the hint is the server's claim, counted only for a server the person has marked trusted). Every answer and every use is an L2 line. The card is V6a. **What a Blank pane's open grants without a card** (revision (j), spikes S-1 and S-2, 2026-12-01; recommended, open in B1b): the agent's own disposable browser (open: the owner's packet Q3, revision (l)). Folio's navigation gate covers the pane's own navigations and no other CDP action; windows the agent opens itself through the endpoint (Playwright's `newPage`, `newContext`) are not seen by Folio and are the agent's own, on a profile that starts with none of the person's sign-ins, ended with the browser when the pane closes (or at the next start after a Folio crash); no download completes in an agent's Blank pane (rule A, the coordinator's ruling of 2026-12-03 after spike S-8; revision (m)). The door's wording (V9b, the `browser_open` reply) says what the gate covers. **Revision (l), after Codex's review (2026-12-03, *rework*)**: the card's interaction is D-8's *grant request* row, which the owner rules before ticket 15 builds it (open: the owner's packet Q2; default: no focus taken, no default button, Esc folds without answering, arrival order, a withdrawn or ended or replaced ask leaves the card unanswered and no grant); **program identity** is consent recorded under the program path and configuration root the record names — a copied program is the same program, the credential is a bearer, and no text calls it a barrier against a hostile program of the same user (open: Q7, that wording the default); the root resolved by a fallible resolver, aliases of one root sharing a key; typed resource ids with generations, so one account never inherits another's consent; one answer spent once, atomically, and invalidated with its session before it can create a grant; **a fixed execution record per write**, rendered on the card and executed as recorded, checked again at the effect, a hosted server's write frozen only to its outgoing arguments (open: Q8; default: accepted for hosted servers only, said on the card); **precedence deny > never-always > always-allow > ask** at the effect-admission point, a social-marked hosted server's every tool asked; a resource-by-answer table (open: Q9; default: a connector's reads for the agent run, a named profile for the pane it opens, a write for the call, Revoke not overriding the master switch and saying so); **revoke** stops admission, cancels what is queued, reports what was running as *cancelled; the other side may already have acted* and never retries it (open: Q10, that wording the default), stops per-agent hosted instances and closes the panes it opened. The MCP note §5, §6.3; the browser note §6. **Not WB §11's Allow/Deny**: those were answers to the agent's own permission prompts, which Folio cannot deliver (§3 row 27); registering Folio's entry asks no trust in either agent, and the agent's own approval modes decide its tool calls before C5 is asked (spikes S-4, S-5) | the owner's ruling of 2026-11-03 (the allow/deny card with a third button, *always allow*; a revocable *Authorised* table; a master switch; reading a signed-in profile apart from writing for the person) and of 2026-11-30 (writes behind the "needs you" card, *always allow* per agent and account); TF §3 (tiers); A2's grant-request role (§6 Q8); the owner's ruling on Q35 (2026-11-30, after Codex's review); spikes S-1, S-2, S-4, S-5 (2026-12-01, revision (j)) | ruled (direction; Q35 ruled 2026-11-30); note written, reviewed 2026-12-03, reworked (revision (l)); open: the owner's packet Q2, Q7, Q8, Q9, Q10 | C1, A2 (the grant request as an asking role: D-8's row ruled before ticket 15, revision (l)), T2 | M (in the MCP note, §5) | MC1, MC2, B1b, V9b, T3a, T3b |
| C6 | Folio's tool namespace and routing (revision (h)) | **One server, one namespace, one route per call.** Every tool an agent sees through Folio — Folio's own (MC1), a built-in connector's, a hosted server's (MC2) — has one name in one list, a class (*read*, *write*, *operate*) that decides whether C5 is asked, and one route: the caller's capability (T2) is resolved to its session (C1) and its agent run (`agent_epoch`) before anything runs; a call whose session has gone is refused, never sent elsewhere; every call is one L2 line; results that carry outside text (a mail's body, a page's text, a hosted server's answer) arrive in C2's labelled envelope with the line that says source fields are untrusted reference data — **the envelope ships in 0.5.0 with C6**, because the connectors need it, while C2's typed-input admission stays in 0.5.1 (Q37, ruled 2026-11-30); a tool's class comes from Folio, and a hosted server's `readOnlyHint` counts only for a server the person has marked trusted (Q35). Capability discovery and versioning are T1's. **Revision (l), after Codex's review (2026-12-03, *rework*)**: **the gone or replaced session is checked again at one effect-admission point**, serialised with the session registry's lifecycle and carrying `{principal, session, incarnation, agent_epoch}`, the targets and the grants' generations through every queue, card and worker — a hosted server's start, a secret's provisioning and a connector's dispatch are effects too; a move re-scopes *the caller's tab* there; **outcomes** `not_executed` (only before admission), admitted, completed and `outcome_unknown`, so **a timeout is never "not executed"**, with an operation id apart from the pipe's and MCP's ids and retries answered from the retained outcome; **an exact envelope grammar**: one line of JSON with Folio's fixed header keys, every source string escaped after MCP's decoding (controls, U+2028, U+2029, every format character), bounds applied before serialising, and every MCP result form mapped — text, image, audio, resource link, embedded resource, `structuredContent`, `isError`, a JSON-RPC error, `_meta` — none forwarded raw, structural separation claimed and nothing more; **tool names that cannot collide**: a hosted server's id has no underscore, so the first `__` always ends it, Folio's and the connectors' names contain no `__`, duplicates without case are not exported and never overwrite a route; class (read, write, operate) apart from the tier; the endpoint's limits per platform (Windows: the logon session; Unix: the user) and the client's name check stated as such; the tool variables reserved at the environment's final composition; an allowlisted log record built from typed fields, refusals included, its bound and record size named constants; **when the log cannot be written: open, the owner's packet Q11** (default: a record reserved before admission, the call refused when it cannot be). The MCP note §2, §3, §3.1, §4, §9 | WB §6 (one interface, every action leaves a record); TF review items 1, 3, 5; the owner's ruling of 2026-11-30 (every call logged) | proposed (revision (h)); note written, reviewed 2026-12-03, reworked (revision (l)); open: the owner's packet Q11 | C1, T1, T2, L2 | S–M (in the MCP note, §3–§4) | MC1, MC2 |

### 2.A Foundations: ownership and the domain crate

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| A1 | `bt-workbench` completes its birth | The reach rule and `Places` move into the crate (census-4); the crate already holds the ledger, `WaitClock` and the seen rule | OC §5.1, (b)6, (b)8; SD D-57, D-48; AR §12.1 ("born 2026-09-25") | in flight (0.4.6) | census-3 (on main) | S | — |
| A2 | The asking/telling table is one declaration | Roles (gate, dialog, tool, toast, notification, pane state, mark, hint, log line) each with a policy record; the keyboard rungs, mouse rungs and `menu_or_dialog` derive from it (census-5a note, 5b code) | OC (b)3, (b)8, owner rulings 2026-09-25; SD D-8 | ruled (0.4.6) | owner rulings (given); 0.4.5 ticket 57 | S + M | TF asks for three new rows (agent notification, grant request, comment receipt) — §6 Q8 |
| A3 | Session registry and a view-owned configuration boundary | D-1's first slice, on the existing thread (D-1's smallest change): the session registry implementing C1; `deliver_attention`'s routing moves beside it | SD D-1 (0.4.7); OC §5.1 step 3; AR §4.1, §12.1 | ruled (0.4.7; gate I1) | A1, C1 | L | changes an owner: a Codex-reviewed note first (CONVENTIONS rule 11) — C1's note, `docs/plans/design/session-identity-2026-12-03.md` (2026-12-03; its §4 steps A3a–A3d), review owed |
| A4 | A `Site` names a session; the ledger leaves `LeafSession` | D-54 (identity, admission, lifecycle, WebView2 generations included); the `bt-layout::SeatId` edge exception goes. Today `Site` is still `{ tab, seat }` and the ledger sits on `LeafSession` | SD D-54 (0.4.7); OC (b)6, (b)9 (Q5 settled by Codex) | ruled (0.4.7; gate I1) | A3, C1 | M | C1's note, `docs/plans/design/session-identity-2026-12-03.md` (2026-12-03; its §4 step A4; the vendor record moves in A3c), review owed |
| A5 | A document owner with a revisioned selection mapping | D-17's first slice: a selection taken at one revision cannot be applied at another; both preview faces consume one mapping | SD D-17 (0.4.7, with D-1) | ruled (0.4.7) | A3 | M | — |
| A6 | The fourth configuration entrance is designed | D-9: the tool face's row of the entrance table (TF §5 drafts it: domain queries and commands, never a preference); one preference, "allow external programs to control Folio" | SD D-9 (0.4.7); TF §5; WB §6 | ruled (0.4.7 design); **row written 2026-12-03** (AR §9: *Always allow* recorded in `grants.json` by the person's answer, C5; the preference not in 0.5.0, with the reason) | — | S (docs) | — |
| A7a | The three 0.6 decisions, as a decision record | Who controls PTY size and input order; what counts as *seen* and what *answers*; who may interrupt the desktop; written before any second interactive view | AR §12.2; WB §11.7.4 | ruled (as a requirement) | C1 | S | — |
| A7b | The second view's ownership design | Scroll, selection, IME composition, query responses, resize and the source pane closing, for a live second view of one pane (the list WB §13.3.3 leaves open) | WB §13.3.3 | ruled (drag-out is 0.5.x); no design | A7a | M (design) | §6 Q27 |
| A8 | The rest of 0.4.7's closure the 0.5 code stands on | D-6 chains, D-16 the enumeration lane, D-49 the resize chain, D-51/D-55 observation and projection classes, D-56 the emergency journal, D-65/D-66 (see D3), D-78…D-83 the `Drop` inventory and the non-portable suites | SD (each row, 0.4.7) | ruled (0.4.7) | — | S–M each | — |
| A9 | PTY birth and resize leave the window thread | D-43, D-44: "deferred → 0.5 toward 0.6 — needs D-1's session owner to keep input and resize order". Co-scheduled with the floats by preference, not by necessity (WB §11.7.4's float is one PTY, one size). Revision (f): a mechanical relocation behind A15 — the lane move changes no caller of the façade, and is not its prerequisite | SD D-43, D-44; WTB rows 11–12; remote-seam note §2.2 | ruled (0.5 toward 0.6) | A3, A4, A15 | M each | §6 Q11 |
| A10 | The presentation lane | D-41, in the ledger's words: "presentation on the window thread; the present mode has no owner"; acquire, submit, present off the window thread, and "since ticket 37 a presented picture is a pair (frame and metrics …), and the lane must carry both". The owner deferred building it on 2026-09-24 until the self-inflicted waits were fixed and measured (WTB §R-E); AR §5.4's migration order puts the presentation line in 0.5. The ledger's version cell still reads 0.4.5 (I7) | SD D-41 (the row on main, read for revision (d)); WTB §R-E (replaces §4's paragraph) | open (the owner's decision after measurement) | A8 | L | §6 Q11 |
| A11 | The thread door's remaining families and the lint | A2b–A2e: file doors, wait doors, `bt-pty` transport doors, then the lint | TD (i)1 | ruled 0.4.6, or all four move to 0.4.7 ("the owner's call, flagged") | A2a (done) | M, M, S–M, M | §6 Q12 |
| A12 | `bt-platform`'s first extraction; `bt-term → bt-math`'s first slice | D-12 (the read ledger, file primitives, process doors into one systems crate); D-15 "ahead of the 0.5 composition layer" | SD D-12, D-15 (0.4.7); mem:dependency-direction-and-split-0921 (2026-09-21) | ruled (0.4.7) | the `bt-app` move's end (D-32, 0.4.6) | M each | — |
| A13 | The composition layer becomes a library crate | Grid plus formula compositing leaves `bt-app` (the split's Step 3); its hard acceptance is that the web demo (X2) can link it; the first `Runtime` block extracted in 0.5 | mem:dependency-direction-and-split-0921 (the 2026-09-21 "decoupling in two halves" entry the owner agreed to: existing `Runtime` blocks are extracted in 0.5, composition first); mem:bt-app-split-freshness-0918 (2026-09-20) | ruled (direction, 0.5); ticket scope and slice proposed | A12 | L | §6 Q19 |
| A14 | Extension seams stay internal but recorded | Registries for preview renderers, link/path recognition, the agent adapter table, commands with stable ids; one DESIGN page naming the seams and what is not done (no dynamic loading, no public API promise) | mem:product-philosophy-extensibility (owner, 2026-09-20: "leave a path"); WB §6 | ruled | — | S (docs), seams built as touched | — |
| A15 | The session domain façade (the remote-seam note's "SD") | One semantic owner, on today's window thread, behind one API whose callers never touch `LeafSession` fields: session lifecycle (create, view bind and unbind, child exit, explicit close, retirement), every `DualPlaneSession` read and write, the PTY drain, exit detection and close, one admission queue for typed input (C2's) and one ordered resize, and a window-thread adapter. Driven through the existing doors only — `PtyBirth` (WTB row 11), `PtyResize` (row 12), `PaneRetirementWait` (row 15, only in `Exiting`), row 19's bounded ring residue, `PtySession::try_wait` as the only exit probe, the pinned `shutdown` drop exception under SD D-81, and `SessionStore`'s door for desired state; it introduces no door, and `window_waits.tsv`'s `minted at` and the bare-site inventory move with their owners. In 0.5 a domain boundary, not a windowless host. **Bounded in 0.5.0** (Q37, ruled 2026-11-30): A15 lands there as the existing thread and domain boundary; its admission queue for typed input is C2's and lands with C2 and `pane_send` in 0.5.1 | `docs/plans/design/remote-seam-2026-09-27.md` §2.2, §9 (commit 7fd826f9); AR §12; WTB rows 11, 12, 15, 19 | proposed (revision (f)); its own Codex-reviewed note owed (CONVENTIONS rule 11) | C1, A3, A4 | M (note) + L | — |

### 2.L The attention ledger as data

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| L1 | Ledger v2: facts owned, the word derived | Five independent facts (agent lifetime, turn phase, outstanding waits, the acknowledgement watermark, account quota, plus the last outcome), each with one owner and one expiry; the row's word and the pane's dot computed every frame and stored nowhere; keyed by C1's session identity, with WB §13.2's `{TabId, SeatId, incarnation}` as the view address (§3 row 13); unknown quota facts are valid until Q1/Q2 arrive | WB §13.2, §13.1, §11.3.2, §13.6 row 2; OC §5.1, (b)6; AR §12.1 | ruled | A1, C1, A4, A15 | M | — |
| L2 | The append-only action log | Agents only; one line per action (when · pane · agent · verb · outcome); no payload, no typed text, no output; size-bounded; removed by `--uninstall-cleanup --purge`; the interruption counts are queries over it | WB §11.9, §12.4.7 (ruled 2026-09-20), §13.6 row 2 | ruled; **revision (h): lands in 0.5.0**, because every MCP and connector call is one of its lines (MC1, MC2); keyed by C1's session and C6's caller, so its edge to L1 becomes a preferred sequence | C1, C6; L1 preferred | S–M | — |
| L3a | The ledger's model contract | The domain's observations and commands (AR §12.1's in/out columns) with revision, ordering, stale-target and retry semantics; explicit seen, answered and client-presence inputs; states as A2A `TaskState` with `x-folio/idle` and `x-folio/limited`; never `AppEvent`, `Runtime`, a window handle or `Instant`. Event subscription, debouncing and graceful fallback are a design question here (proposed, mem:oxide-borrowable-ideas item 6) | AR §12.1, §12.3; WB §3.1; mem:mobile-app-is-not-a-projection (2026-09-21: structured events and a reply channel); mem:dinotty-reference (2026-09-18) | ruled (direction) | L1, C1 | M | — |
| L3b | The ledger's outward serializer and transport | The versioned snapshot and delta on the wire, built for the first external consumer | AR §12.3 | ruled (direction) | L3a, T1 | S–M | — |
| L4 | The recognition floor | A row exists only on a hook credential from the pane or an OSC row from its tty; nothing else lists an agent; agents inside WSL, ssh or tmux are invisible in 0.5 and a forwarding lane is reserved for 0.6 | WB §11.8, §13.1 | ruled | L1 | S | — |
| L5 | *Turn finished* notifications default to on | Waiting and Failed always notify; Done follows the switch, which defaults to on in 0.5. `bt-persist`'s `turn_end_notification` already defaults to true, so a migration is needed only if a shipped default differs | WB §13.3.2 (owner, 2026-09-20); `crates/bt-persist/src/settings.rs` | **shipped before 0.5** (revision (h), §1.1: the switch since 0.1.0, the default true; no migration) | L1 | S | — |
| L6 | The interruption numbers are shown | Waits, wait durations, the person's response delay — "the only way to know whether any of this helped" | WB §2.5, §11.9 | proposed (no surface designed) | L2 | S (design) | — |

### 2.V The workbench surfaces

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| V1 | The Agent rail | One list for the whole application: this window's rows, a rule, the other windows' rows; gone when no agent runs; at the sidebar's foot and the card column's foot, foldable by its whole header; a row click takes the tab, focuses the pane and rings it | WB §11.3; PS second round (2026-09-23: a row click rings the pane), 13, 25, 26, 39; mem:ui-agent-workbench-scope (2026-09-20, 2026-09-23) | ruled (structure); **parked** (revision (h): the owner, 2026-11-30, the task board and the agent list "feel useless now"; kept, not deleted) | L1, D1, D5 | M | V7, §6 Q32 |
| V2 | The agent row | Mark · title · context ring and % · this turn's clock or the sub-agent count · state word; creation order; no `⌄`; the sub-agent glyph is Codex's G2 | WB §11.3.3, §12.3; PS 18, 27, 36, 54, 55 | ruled, except one line or two; **parked with V1** (revision (h)) | V1 | S–M | §6 Q2, Q32 |
| V3 | The detail card (the agent row's glance card) | On a rail row: a **250 ms** rest peeks the card and moving into it keeps it; a click **inside the card** pins it; Esc or a click outside closes a pinned card; a click on the row goes to the pane. One card at a time, its row keeps the hover fill; fields only, clamped lines, placed by one shared function. **The attention list's rows have no card.** The tab glance card keeps 350 ms | WB §4.3, §11.3.5, §13.3.5; PS 18, 19, 29, 75 | ruled, except its actions; **parked with V1** (revision (h)) | V1 | S–M | §6 Q3, Q32 |
| V4 | The attention badge and its list | One dot and one number: the number is the total of every window's dots, the colour the most urgent class; the list is the same component as the notification; it stays in every tab mode | WB §4.4, §11.6, §13.3.7; PS first round (2026-09-23), 76; mem:workbench-05-task-board-1103 (owner, 2026-11-03 evening: the title bar's attention count is taken off for now) | ruled; **parked** (revision (h): the owner took the title bar's count off on 2026-11-03 and parked the agent list on 2026-11-30) | L1, D1 | M | §6 Q32 |
| V5 | The notification | Appears for every agent that needs the person (the focused pane included), expands to the latest reply, a click goes there. **Mute per agent silences the notification only — never the dot, and never Failed.** Where it appears: the focused Folio window, else a system notification, else every window; one notification is one object, handled anywhere and gone everywhere. The reply text comes from Claude Code's transcript path the Stop hook hands over (a bounded tail read, as `attention_words` does today), else the pane's own screen tail; S2 extends this domain model rather than replacing it | WB §11.7.2, §12.1, §13.3.6, §13.3.7; PS 45 | ruled; **the system notification with the program's own words shipped in 0.1.0** (§1.1); the rest open | L1, A2 | M | §6 Q17 |
| V6a | The card: one question, its choices, one answer (revision (h): V6's first half, brought forward) | A notification that asks: a title, one or two lines, up to four choices or one line of text, and one answer, which goes back to whoever asked; one object across windows (V5's identity rule), answered anywhere and gone everywhere; it stays until answered, withdrawn by its asker, or its asker's session ends (then it reads *No longer asked* and goes); no input that goes to a terminal (that is C2's). **Two askers in 0.5.0:** an agent through MC1's `card_ask`, and Folio itself through C5's door (Allow · Deny · Always allow) and MC2's write gate (the "needs you" card). A door card shows the account and the payload the call will use, frozen when it is shown and re-validated when the call runs; a card still pending when its asker's session is replaced cannot authorise the replacement (Q35, Q37, ruled 2026-11-30). **In today's look, in the window's existing card family** (the update card, `crates/bt-app/src/update_card.rs:28`; the quit card): the owner ruled on 2026-11-30 that the current look is fine and the appearance work comes later; the 2026-11-03 wish to draw the allow/deny card afresh goes with that later slice | mem:workbench-05-notification-model (owner, 2026-09-21: several choices, take input); mem:workbench-05-task-board-1103 (2026-11-03: one card, one question, a few buttons; the card answered in place); mem:browser-05-multi-instance-1103 (2026-11-03: the allow/deny card with *always allow*) | asked; the first half ruled in direction (revision (h)) | A2 (the grant request as a role; its record is written with this row if A2 has not landed) | M (design) + M | §6 Q26 |
| V6b | The notification card grows up: the rest | V6's other half: it can become a small window, stay, be clicked; queue rather than evict; anchor to terminal panes; the pane strips and the preview pills migrate into it; the PowerShell invitation becomes a notification. Its migration scope is distinct from V5's first agent notification | mem:workbench-05-notification-model (owner, 2026-09-21); OC owner ruling 3 (2026-09-25) | asked (the invitation's move is ruled) | V6a | M (design) + M–L | §6 Q17, Q26 |
| V7 | A waiting row sticks to the rail's top | Optional. Its original necessity — a wait scrolled out of view while the badge was hidden (WB §11.6) — was withdrawn when the badge stayed in every tab mode; creation order remains ruled | WB §11.11 Q1, §12.4; PS first round (2026-09-23) | open (an optional owner choice) | V1 | S | §6 Q4 |
| V8 | Agent facts on pane heads and tabs | The pane head's meta (state word, ring, sub-agent count, a drop order); tab status dots and the tab glance card listing its panes; the owner's 2026-09-18 ask that a tab with agents shows more | WB §4.6; PS 68b, 68c (owner-approved exploration, not ruled); mem:ui-agent-workbench-scope item 6 (2026-09-18); mem:workbench-05-task-board-1103 (owner, 2026-11-03 evening: the state words on pane heads are ugly, take them off) | proposed; **parked** (revision (h)) | L1, D1 | M | §6 Q32 |
| V9a | Settings ▸ Agents: detected agents, accounts, notices | Detected agents (read-only: mark, name, how found, sessions), accounts, quota notices | PS 68a, 70 | proposed (an owner-approved exploration) | Q2, L1 | M | — |
| V9b | Settings ▸ Agents: registration and grants | Add or remove Folio per agent; the live grants with Revoke. **Revision (h):** also the *Authorised* table of C5's *always allow* answers (agent program and its configuration root × resource × operation class, with Revoke, which ends the access in flight; Q35, ruled 2026-11-30), the master switch, which hosted servers the person trusts (their `readOnlyHint` counts only then), and the connectors' accounts (MC2: add, sign out, which account is current). **Revision (k):** what the person pastes — a mail account's address, server and app password; a calendar's ICS address — and what they sign into — Google, once, for calendar writes; the mail row says in its own words that an organisation's account may offer no app password and then cannot be added. It ships with the grants it revokes, so its edge to V9a is now a preferred sequence, not a hard one | TF §3, §4 (owner R4, 2026-09-24); the owner's ruling of 2026-11-03 (the *Authorised* table) and of 2026-11-30 (accounts switched once, in Folio's Settings); the owner's ruling of 2026-12-01 (what is pasted and what is signed into, revision (k)) | ruled | T3a, T6, C5; V9a preferred | S–M | — |
| V10 | The agent float | The tear-out float (a row dragged out becomes a live second view of that pane, expanded by default); one PTY, one size, never reflowed; the local rehearsal of 0.6. **In the window first** (§6 Q5(a), ruled 2026-09-27: WB §12.4 Q2's recommendation). **The zoom float** (the tab's agent stays reachable over a zoomed pane, compact by default; PS 35) **stays an exploration outside 0.5** (§6 Q5(b), 2026-09-27: the coordinator's recommendation, taken under the owner's blanket "as recommended"; the owner did not speak to it by name) | WB §11.7.4, §12.4 Q2, §13.3.3 (drag-out: 0.5.x); PS 28b, 35, 37, 40, 50, 56; mem:workbench-05-notification-model (2026-09-23); the owner's sentence of 2026-09-27 | ruled for 0.5.x (drag-out, in the window); the zoom float out of 0.5 | A7a, A7b, A15, L1, C2 (its input line: a terminal view, keystrokes as typed, Enter included — revision (f)) | L | — (§6 Q5 ruled) |
| V11 | Reply in the notification and the list | One mechanism in C2; **the reply follows its view: the conversation view sends to the agent; a terminal view sends keystrokes as typed, Enter included; no paste-without-Enter mode** (owner, 2026-09-27; supersedes §3 row 21's paste-only — revision (f)); offered only when the agent verifiably waits for free text; never for a permission prompt | WB §11.7.3, §13.3.1 (0.5.x); PS 28a | ruled (0.5.x) | V5, C2, A7a | M | — |
| V12 | The work-in-progress hint | When a new agent is opened, "N waiting on you" is visible; it never blocks | mem:attention-bottleneck-idea (point 6, 2026-09-20) | proposed | V4 | S | §6 Q20 |
| V13 | Pre-authorised answers | "Read-only commands always allowed", answered by Folio with a trace | WB §2.4; mem:attention-bottleneck-idea (point 4) | open: the delivery path was withdrawn (no hook can return a decision, WB §11.1–§11.2) | L2 | S (design) | §6 Q20 |
| V14 | The task board (revision (h), recorded so it is kept) | The owner's ask of 2026-11-03: the Agent rail becomes a task board — one main agent per project posts cards (approve, answer, start, try, look, hand on, failed), three areas (waiting on you, to-do, activity), a full-window view behind one button, the conversation beside a card on demand. Drawn in five prototype rounds (r1–r5, 2026-11-03, the coordinator's records `design05/board`); never a row of this plan until now. **Parked** on 2026-11-30 (*"feels useless now"*). What survives into 0.5.0 without the board: the card (V6a) and an agent's way to raise one (MC1's `card_ask`) | mem:workbench-05-task-board-1103 (2026-11-03, rounds r1–r5); the owner's words of 2026-11-30 | parked (revision (h)) | V6a, MC1, S2 | M–L (design exists as five rounds) | §6 Q32 |

### 2.Q Quota and accounts

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| Q1 | The statusLine lane (revision (h): Glance's, ported with Q2) | **Folio becomes Claude Code's status line only when the user turns it on** (Settings ▸ Agents), as Glance does: `folio statusline` keeps what Claude Code tells it — `rate_limits.five_hour` and `.seven_day`, each a used percentage and a reset, dated by the session's last answer in `transcript_path` — and passes the same input on to the status line it took the place of (claude-hud's, or Glance's own), run by the same shell, whose words are shown unchanged; with none it prints nothing. Only the `statusLine` member is written, through the hooks installers' byte-preserving splice, its self-check and `Config::land` (`crates/bt-app/src/attention_hooks.rs:1079`–`1104`, `:1397`–`1418`, `:2120`–`2157`), the setting's other fields (padding, refresh) kept; the value it replaced is kept in Folio's folder and put back when it is turned off and on uninstall, where Folio's value is still the one there (a tool that replaced it since is left alone); Folio's value is known by its program operand, as its hooks are (`crates/bt-app/src/attention_ownership.rs:152`). "Wrap or refuse" (2026-09-20): wrapping is taken. Ported with the readers (Q2), so it waits with them | Glance `src/ai/statusline.rs:1`–`9` (the lane), `:37`–`56` (what is read), `:73`–`120` (dated by the transcript), `:199`–`234` (the replaced command, run by the same shell), `:346`–`398` (put in, taken out, the other fields kept); WB §7, §11.8, §13.6 row 6a; mem:quota-strip-probe (2026-09-20) | ruled; **with the port** (Q2): not before Glance's multi-account support is done | Q2 | M (a port) | — |
| Q2 | The readers: Glance's `src/ai`, ported (revision (h)) | **Folio ports Glance's AI module when Glance's multi-account support is done — not before** (the owner, 2026-11-30: Glance first builds the windows of every account signed in once, several ChatGPT or Claude accounts side by side; Folio takes the result and adds only its UI). Same owner, so the code moves as it is; token-monitor's parts keep its MIT licence file, and Qwen's reading keeps tokscale's (both in Glance's `licenses/`), listed in Folio's third-party notices. What it reads, as Glance reads it today: **tokens by tool, model and day** from the tools' own records — Claude Code's transcripts in each `CLAUDE_CONFIG_DIR` folder's `projects`, else the user's `.claude` and `.config/claude`; Codex's `sessions`, `archived_sessions` and `session_index.jsonl` under `CODEX_HOME`; Kimi Code's, Qwen Code's and MiniMax Code's session files; ZCode's database — read as they grow, how far each file was read kept in a local binary file, every response counted once however many copied or forked transcripts hold it (by the response's id and its request's), in quarter hours, kept 32 days; **Codex's windows** from the logs' `token_count` as they last stood, and from the account itself as Codex asks for them, with the sign-in Codex keeps; **Claude's** from Q1; **the providers' plans and balances** (DeepSeek, Kimi, Moonshot, GLM, MiniMax, Volcengine, OpenRouter) by the user's keys, read from the environment variables each provider's own tools read, each provider off until turned on, nothing read that spends from an account. **Sign-ins** (§3 row 33, reversing 2026-09-15): Folio may read a vendor CLI's own sign-in (Codex's `auth.json`, Claude Code's credentials) and ask that vendor's usage endpoint, read-only, sent only to that vendor; the residual risk is that these endpoints are undocumented and use the vendor's own client id, so they may change or be disallowed — hence read-only, at low frequency, and silent on failure (the lane shows nothing; Settings ▸ Agents says why). **Keys:** Folio reads the environment and stores none (Glance also keeps keys typed in, under DPAPI, `src/ai/keys.rs:1`–`4`: not ported). **What the port adds:** the Mac (Glance's sign-in, provider, status-line and SQLite parts are Windows-only, `src/ai/mod.rs:16`–`28`; `sqlite.rs` loads Windows' own `winsqlite3.dll`, so MiniMax's and ZCode's names on the Mac wait on a reader that keeps §3.3), and MC2's HTTP client in place of Glance's updater's (`providers.rs:65`–`67`). Its schema (`Tool`, `Tokens`, `Limit`, `Balance`, `Window`, `Usage`) is what the UI rows build against as a fixture before the port lands | Glance `src/ai/mod.rs:1`–`9`, `:41`–`48`, `:56`, `:82`, `:135`, `:161`, `:193`, `:300`–`306`, `:318`, `:343`–`362`; `claude.rs:1`–`5`, `:26`, `:105`; `codex.rs:1`–`12`, `:113`, `:138`–`160`; `providers.rs:1`–`8`, `:41`–`55`, `:213`–`223`; `kimi.rs:1`–`5`; `qwen.rs:1`–`5`; `minimax.rs:1`–`6`; `watch.rs:1`–`8`; `licenses/token-monitor-MIT.txt`, `licenses/THIRD-PARTY.txt:67`–`70`; mem:quota-strip-probe (2026-09-15, 2026-09-20: the adapter table, kept as the record); the owner's rulings of 2026-11-30 | ruled (2026-11-30); **waits on Glance's multi-account support** | Glance's AI module with multi-account support (outside this repository) | M–L (a port: about 5,000 lines with their tests exist) | — |
| Q3 | Chip, panel and toasts | Buckets read available / exhausted / unknown; toasts read what is left and the next reset; the panel groups company → account, subscriptions first, then API accounts with a balance, unreadable vendors last; used up is amber and static; vendor marks on the group heads; two time columns. Revision (h): **Folio's UI over the Glance port**, built in 0.5.1 in today's look (the appearance rows come later, §3 row 32; D1 restyles it) against a fixture of Q2's schema, and shown only once the port lands (an empty source shows nothing, WB §7). The panel carries what Glance's AI module reads: each account's windows with their used share and reset, balances, tokens today by tool and model and the last days by tool; a value from a log or a status line carries its time and is never extrapolated (mem:quota-strip-probe, 2026-09-20) | WB §4.5, §13.3.8, §13.6 row 6b; PS first and second rounds (2026-09-23), 15, 51, 57, 61, 77, 78, 82; Glance `src/ai/mod.rs:135`, `:161`, `:193`, `:318` (what it shows) | ruled (structure); the control's form open; **built in 0.5.1 against the fixture, shown with the port** (revision (h)) | Q2 (its schema; the port before it is shown), Q1, L1; D1 preferred (revision (h)) | M–L | §6 Q6, Q7 |
| Q4 | Accounts as bookkeeping, per company | An account is attributed from the hook's or statusLine child's environment; a label appears only when one vendor has more than one account; no switching and no "reopen with another account"; the least-used account sorts first in the new-agent menu. Revision (h): an account is a configuration folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `KIMI_CODE_HOME`) or a provider's key; **the port tells each account's windows apart** (Glance's multi-account work: every account signed in once, side by side), and Folio adds only a pane's attribution to its account and the label; companies as Glance's `Tool` lists them | WB §4.7, §11.8; mem:quota-strip-probe (owner, 2026-09-20); Glance `src/ai/mod.rs:56`, `:343`–`362`; the owner, 2026-11-30 (several accounts side by side) | ruled; **built in 0.5.1 against the fixture** (revision (h)) | Q2 | S–M | — |
| Q5a | "This turn" | Model, context bar, turn tokens, cache hits, output, tokens per second, from the conversation-view model. Revision (h): the turn's tokens are counted from S2's model once per response, by the response's id and its request's, as Glance's reader counts them | mem:ui-agent-workbench-scope (owner, 2026-09-26); Glance `src/ai/claude.rs:1`–`5`, `:26` | ruled, no design; **0.5.1** (revision (h)) | S2, Q3 | S (design) + M | — |
| Q5b | "Resources" | The system's CPU and memory, and this session's: the second needs process attribution, which does not exist (the pane's root is the shell and there is no agent process walker, WB §13.1) — a measurement and design decision first. Revision (h): the machine's half lands in 0.5.1, read by Folio itself; the session's half waits on Q24 | mem:ui-agent-workbench-scope (owner, 2026-09-26); WB §13.1 | ruled (ask); attribution undesigned; **0.5.1 for the machine's half** (revision (h)) | Q3 | S (design) | §6 Q24 |
| Q6 | The gauge follows the current tab's account | The chip shows the active tab's agent account, falling back to the worst in-use account. Revision (h): over Q4's attribution, built in 0.5.1 against the fixture | PS 58 | open (owner exploration); **built in 0.5.1 against the fixture** (revision (h)) | Q3, Q4 | S | §6 Q6 |

### 2.O Opening things, menus and tabs

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| O1a | The where × what panel, first cut | One component for the tab `⌄`, the tab column's `+ New tab ⌄` and the pane's `Split with ▸` (with the split picker, `Auto` by default): folders on the left select, kinds on the right open; Browser on its own strip; `Preview… ▸` lists recent files. The owner's rule: *typing is an accelerator, never the only way*. **Without** the agent sublevels and **without** the resumable Recent section at its foot | WB §14; mem:workbench-05-where-what-panel (2026-09-20); PS 14, 20–24, 30, 31, 38, 44, 47 | ruled (structure; visual rounds 2026-09-23) | D1, D4a, D5 | M | — |
| O1b | The panel's agent levels and resumable Recent | An agent row's `▸` (New session, the sessions Folio observed, `All…` = the agent's own picker) and the Recent section's resumable sessions | WB §14.2–§14.4; PS 14 | ruled | O1a, S1 | S–M | — |
| O2 | The pane `⌄` menu, six items | Zoom/Restore · Split with ▸ · Duplicate · Move to tab ▸ · Move to window ▸ · Close, wearing the picked glyphs; the tab `⌄` is the panel; a hidden quick-terminal window is never a destination | PS 41, 43, 46, 49; mem:chevron-menu-ruling (2026-09-23); WB §14.5.4 | ruled | D4a | S–M | — |
| O3a | The Recent view: paths and the person's own opens | A third view of the files column, per tab, with its own bounded per-tab activity model: paths recognised in terminal output ("mentioned", never labelled as edited) and the person's own opens; a click opens the preview; read/unread owned by that model. Needs no ledger and no protocol | WB §4.8, §11.10 row 1 | ruled. **Revision (h):** the view moves to the appearance slice (0.5.5); its per-tab activity model is built first, in 0.5.0, for MC1's `recent_files` | D1 (the view); none (the model) | S–M | — |
| O3b | The Recent view: agent file events | An explicit file-event adapter (today the wire discards hook payloads beyond the declared id and lede fields, and `PostToolUse` is mapped as a clear receipt, not a file write), "who" as a small mono agent mark, created / edited / mentioned, the unread dot, and the optional follow-the-agent's-latest-file | WB §4.8; `attention_wire`, `attention_map` | ruled (scope); the adapter undesigned | O3a, L1, G1 | M | — |
| O4 | Merging tabs | A tab can join another tab as panes (a tab-menu verb); cards mode gets drag-in with the card redo | mem:ui-agent-workbench-scope (2026-09-20) | proposed (the menu half was proposed for 0.4.4; not verified here) | O2 | S–M | — |
| O5 | Tab groups | A group is a project, optionally bound to a folder | WB §9; mem:ui-agent-workbench-scope (owner, 2026-09-20: "no groups for now" — deferred, not refused) | deferred | — | M (design) | — |

### 2.S Sessions: agent recovery and the conversation view

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| S1 | Agent recovery | "Agent recovery" (owner, 2026-09-27): agent sessions as first-class objects; a pane remembers program + folder + session id; pinned tabs resume their agent after a restart and a Recent row resumes on a click; auto-resume **on by default**, with a switch (2026-09-18); Folio starts the agent and never sends anything; session lists in two layers (sessions Folio observed through hooks, then `All…` = the agent's own picker), empty sessions hidden, a resume chain one row. **No design note exists**: the pieces are rulings in three places | mem:ui-agent-workbench-scope item 4 (2026-09-18); WB §14.4; mem:workbench-05-where-what-panel (2026-09-20) | ruled in parts; no design; **shipped in part in 0.4.10** (revision (h), §1.1: resume after a restart on both platforms, the switch, the start flags; pinned tabs since 0.4.6) — what is left is the session lists, the Recent resume (O1b) and Q13 | C1, A3, A15, L1 (observed session ids only); per vendor, that vendor's verified resume facts (G1) — recovery lands vendor by vendor | M (design), then M–L | §6 Q13 |
| S2 | The conversation view | A pane toggles between conversation and terminal; the data comes from the agent's own local transcripts (Claude Code's JSONL, Codex's sessions), not from the screen; turns, actions, files and waits form one model that is also the mobile app's API; version one is read-only plus a reply at a wait, **sent to the agent directly** (owner, 2026-09-27; supersedes §3 row 21's paste-only — revision (f)); a research ticket first (both formats and how often they change, guard tests on samples). It extends V5's domain model; by default it reads the known session's transcript path an agent handed over, with bounded parsing — broader discovery is a question for the owner only if research shows it is needed (Q22) | mem:ui-agent-workbench-scope (owner, 2026-09-26; VelaTerm reference) | ruled; no design | C1, L1, C2 (reply); L3a by schema coordination. **Revision (h):** S2 lands in 0.5.1, the one view the owner kept early (2026-11-30); its edge to V5 is turned round — V5, later, consumes the model S2 builds, so V5 is no longer its prerequisite | S (research) + M (design), then L | §6 Q14, Q22 |
| S3a | `[Image #N]` links in an agent's input line | Learn a pane's `[Image #k]` → file mapping from the OSC 8 links Claude Code prints; the mapping's lifetime across agent replacement and resume; recognise the same text in the input area; the file-exists verdict off the input path (today's hit path reads only `frame.hyperlink_at`) | IDX (0.4.7 small, owner ask 2026-09-27); mem:ui-agent-workbench-scope (2026-09-27) | **shipped in 0.4.7 and 0.4.8** (revision (h), §1.1) | — | — | §6 Q21 (answered by the release) |
| S3b | `[Image #N]` as a thumbnail in the conversation view | The placeholder shown as the picture | mem:ui-design-05-approach-0922 (2026-09-27) | asked | S2, S3a | with S2 | — |
| S4 | A finished turn in three lines | What it did, what it says it did not verify, CI | WB §2.3; mem:attention-bottleneck-idea (point 3) | proposed (the notification's expand shows the latest reply, ruled) | S2 | S (design) | — |
| S5 | Background services: the primitives | Revision (g). **Send a pane to the background** = unbind its view; the session lives on as A15's session with no bound view (the remote-seam note's §4.2 "bind"/"unbind" transitions, and its §7 Q3 model of a session held with no window drawing it, brought into 0.5 for a service only — §3 row 25). **Bring a service forward** = bind a pane to it (V10's view binding). The session's scrollback and state are the ordinary session's: nothing is copied, replayed or kept apart. The tool face gains the same two verbs (`folio` and MCP, one domain API, T1), so an agent can send its own dev server to the background and bring it back; they are acting verbs under T5's tiers. **Hard contract: no second process model** (§4.2) — a service **is** a `LeafSession` with no view, not a new kind of process or supervisor; stopping it is the session's ordinary close. That close must end the **whole process tree**, not only the child Folio started (a dev server's workers, a watcher's children): a Windows Job object, a macOS process group — **the one new obligation on the PTY layer**, checked when A15 lands. Until 0.6's tray host (note §7 Q3), Folio quitting ends every service as it ends every session. **Revision (h):** since 0.4.10 closing the last window keeps Folio, its shells and its agents running in the notification area or the Dock (§1.1), so a service outlives its windows already; quitting still ends it | the owner's ruling of 2026-09-28 in conversation (on the coordinator's proposal: *"可以,照此做,UI 到时候要设计"*); `docs/plans/design/remote-seam-2026-09-27.md` §4.2, §7 Q3 (commit 7fd826f9); A15; precedents: JetBrains' Services tool window, VS Code tasks (`isBackground`), Procfile / overmind, tmux detach | ruled (2026-09-28); no design | A15, V10; T5 (the two tool verbs only) | M | — |
| S6 | Background services: the panel and the declared list | Revision (g). **One row per service** — name, state (running, or exited with its code), uptime, the last output line — with **start / stop / restart / show** (show = S5's bring forward). **A declared list per project folder** — name, command, cwd, env — stored beside the profiles (`profiles.json`). A service's exit or error becomes a notice through L1. The phone sees and restarts a service under the capability-parity ruling (remote-seam note §7 Q12). **Not in scope:** start at boot or daemon management (the operating system's job); dependencies between services; restart policies beyond one toggle; VS Code-style readiness matchers (the first version reads the exit code and, optionally, one line match). **UI: to be designed in the prototype** (a prototype round runs in parallel); **where it sits — a sidebar view or the where × what panel (O1a) — is the owner's call** | the owner's ruling of 2026-09-28 in conversation; remote-seam note §7 Q12 (commit 7fd826f9); precedents: JetBrains' Services tool window, VS Code tasks (`isBackground`), Procfile / overmind, tmux detach | ruled (2026-09-28); no design; the placement open | S5, L1 | M (design) + M | the placement (owner) |

### 2.T The tool face and comments

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| T1 | The tool face | `folio <verb>` from the agent's shell and `folio mcp` over stdio, both adapters of one domain API; public-protocol discipline from day one (version, capability discovery, structured errors, stable verbs); a third endpoint with bounded ingress, operation identity and reserved replies; event subscription and backpressure designed with L3a | WB §6; TF §2 and review items 3, 5; AR §12.3 | ruled (direction); no ticket yet. **Revision (h):** brought forward to 0.5.0 — `folio mcp` is MC1's server and the one door MC2's connectors stand behind; the `folio <verb>` half ships the same verbs (`folio browser …` first, B1b). Its first cut publishes no agent state, so its edge to L3a holds for the state values, which reach the wire in 0.5.1 with L3a and S2; request, reply, version, discovery and errors do not wait for L3a | A1, A3, A4, C1, A6; L3a (agent state on the wire only) | L | — |
| T2 | A distinct tool credential | One per tool-enabled session incarnation (e.g. `FOLIO_TOOL_CAP`); `FOLIO_ATTENTION` stays attention-only; grants are central in-memory records, revalidated at admission | TF review item 1; owner 2026-09-24 (supersedes WB §11.9's "extend the same token") | ruled | T1 | M | — |
| T3a | Permission tiers: read, read other, notify | Read its own tab (default) · read other tabs (asked once per agent per session) · notify; not a sandbox, and no string may imply one | TF §3; WB §6 | ruled | T2, A2 (the grant ask is an asking surface) | M | — |
| T3b | Permission tiers: send and operate Folio | Send (per target pane, shown on that pane, non-persistent) · **operate Folio** (the top tier, per agent, explicit, revocable in Settings ▸ Agents) | TF §3; owner 2026-09-24 | ruled. **Revision (h):** both tiers are recorded and asked in 0.5.0 through C5 (MC1's `pane_focus` and its other-tab opens are *operate*); the send tier's only verb, `pane_send`, admits through C2 and lands in 0.5.1 | T3a, C5; C2 (the send verb) | M | §6 Q15, Q35 |
| T4 | Read verbs first | What the person is looking at (focused pane, file and line, selection, working folder), pane list and text, the ledger; every read returns a revision; an agent reads the live buffer, not the disk; web page text and web selections through C3a's read boundary; **the comment read endpoint** (`folio comment <id>`, revision (c)): it reads an immutable sent batch, says whether its context is captured or live, and keeps TF review item 5's bounds and screenshot-access rules. **Revision (h):** the pane list and a terminal pane's screen text arrive first, in 0.5.0, as MC1's `panes_list` and `pane_read`; T4 keeps the rest | WB §13.6 row 8, §12.4.7; mem:oxide-borrowable-ideas (2026-09-18, points 2–3); mem:dinotty-reference (point 3) | ruled | T1, T3a, A5, C3a | M | — |
| T5 | Acting verbs and the typing tier | Open a file at a line (with a brief highlight), split, open or navigate a page, type into another pane (agent-to-agent), complete enough to drive Folio; a write names the revision it read and a stale write is refused | WB §13.6 (0.5.x), §12.4.7; AR §12.3; TF owner ruling 2026-09-24; mem:workbench-05-tab-scope-and-handoff (2026-09-24) | ruled (0.5.x) | T4, C2, T3b | M–L | — |
| T6 | Registration | Settings ▸ Agents adds and removes Folio from each agent (the vendor's own `mcp add`/`remove` only where it proves a byte-preserving round trip — revision (j): neither does, so Folio writes both files itself; one uninstall mark each); registration does **not** add allow rules to the agent's permission list (TF Q4); first a release-pinned MCP/CLI survey per agent (stdio support, add/remove grammar and scope, environment forwarding, reload, behaviour outside Folio) — G1's hook survey does not cover MCP. **Revision (h):** brought forward to 0.5.0 as **MC1's registration** — the one entry every agent gets is Folio's (the owner, 2026-11-30); it is written in the **user scope only** (Q36, ruled 2026-11-30), in the folder the pane's effective launch environment names, wrappers' overrides included — the top-level `mcpServers` of Claude Code's `~/.claude.json` (under `CLAUDE_CONFIG_DIR` when set; not `settings.json`) and Codex's `config.toml` under `CODEX_HOME` (by default `~/.codex`); a configuration root first reported by a hook gets a card offering the entry; a project-scope entry (`.mcp.json`, a private project entry in `.claude.json`, a trusted project's `.codex/config.toml`) that shadows Folio's is reported, never overwritten; Folio never searches the disk — by the hooks installers' edit (byte-keeping for `config.toml`, value-keeping for `.claude.json`, revision (j); `crates/bt-app/src/attention_hooks.rs:1079`, `:1398`, `:2120`; `toml_edit` for `config.toml`, `crates/bt-app/src/attention_codex.rs:102`), owned by its program operand as the hooks are, with one uninstall mark per vendor (`crates/bt-app/src/uninstall.rs:176`–`207`'s rows). **Revision (j), the survey's first facts** (spikes S-4 and S-5, 2026-12-01, Claude Code 2.1.332 and codex-cli 0.166.0): the paths hold (`.claude.json` under `CLAUDE_CONFIG_DIR` when set; `[mcp_servers.<name>]` in `CODEX_HOME`'s `config.toml`). **Claude Code** passes a stdio server the parent's whole environment, so Folio's entry carries no `env` map for `FOLIO_TOOL_*`; it **reformats and rewrites the whole `.claude.json`** (at every start and on its own `mcp add`/`remove`), so Folio's write-time self-check for that file compares **parsed JSON outside Folio's key, not bytes**, re-reads the file just before writing and redoes a refused write from a fresh read — unlike the hooks installer's byte rule for `settings.json`, which stands; a local-scope `folio` entry wins over Folio's (the shadowing V9b reports). **Codex** passes only its default set (18 names on Windows) plus what `env_vars` or `env` name — `FOLIO_TOOL_PIPE` did not arrive unlisted — so Folio writes `env_vars = ["FOLIO_TOOL_CAP", "FOLIO_TOOL_PIPE"]` itself; `codex mcp add` cannot write `env_vars` and drops comments inside server tables, so Folio edits `config.toml` with its own comment-keeping splice (`toml_edit`, as the hooks installer does) and never through `codex mcp add`, and puts no marker comment inside its table. Adding a server asks for no trust in either agent; tool calls follow the agent's approval modes (Codex: `auto`, `prompt`, `writes`, `approve`), and Folio writes none; the Agents page says so (the MCP note §7) | TF §4, Q4, review item 7; owner R4; the owner's ruling of 2026-11-30; spikes S-4, S-5 (revision (j)) | ruled (Q36 ruled 2026-11-30); surveyed for Claude Code 2.1.332 and codex-cli 0.166.0 (2026-12-01) | T1 | S (documentary inventory) or M / per-vendor (a verified matrix) + M | none open (§6 Q36 ruled); re-pinned at the ticket per vendor release. **2026-12-03, MCPSURVEY:** Claude Code's scope and precedence wording re-read from the full page (unchanged); Codex asks no question about the server and asks per tool call by its annotations under its default `auto` mode, and an *always* answer writes `[mcp_servers.folio.tools.<tool>]` into Folio's table, which a repair keeps; the oldest releases are Claude Code 1.0.6 and Codex 0.47.0 (`env_vars`); when a running agent reads an added entry stays unknown for both and is measured by T6's evidence run |
| T7 | Instruction snippets for agents | Folio ships the lines that tell an agent when to use its tools; appended, never overwriting, and only with consent | mem:oxide-borrowable-ideas (point 5) | proposed | T4 | S | — |
| T8 | The selection popover | Comment · Translate · Search on every selection, in previews, web pages and terminal panes (an agent's own pane included); copy stays Ctrl/Cmd+C | PS 60, 67, 71, 83 (rulings 2026-09-26); mem:workbench-05-tab-scope-and-handoff (2026-09-23…26) | ruled | D1, C3a | M | — |
| T9a | Comment batches, typed | Enter adds to the current tab agent's batch; a pending strip on the float and on the agent's docked pane; quoted ranges keep a wash; Send types one line per comment and then Enter, through C2; without bracketed paste the batch stays pending with a reason (TF Q1); this slice promises no `folio comment` pull | TF R1, §1, §5, Q1, review items 2, 4, 5 (owner 2026-09-24); PS 62, 65, 66, 72 | ruled (supersedes WB §8's "never auto-submitted") | T8, C2, A3, A5 | M | — |
| T9b | Comment batches, the full envelope | The labelled envelope with its untrusted-source line and escaping; the 80-character excerpt as the domain's own policy; an absolute, quoted executable path on its last line (TF Q2), and `folio comment <id>` to fetch more | TF §1, Q2, review items 5, 8 | ruled | T9a, T4 | S–M | §6 Q25 |
| T10 | Translate | Terms from an offline dictionary looked up **in context** (the longest entry covering the selection within its block); a dictionary **miss shows "Not found" and never falls through to the AI**; sentences and paragraphs through the user's own AI API key; never through the agent; the card is marked with its source; Settings ▸ Translation. A mock lookup table is not an implementation source: dictionary data, language and packaging, contextual extraction, and provider and key storage need a research/design subtask | PS 83 (rulings 2026-09-26, corrections 2026-09-26 late); mem:workbench-05-tab-scope-and-handoff (2026-09-26) | ruled | T8, C3a | S (research) + M | §6 Q16a |
| T11 | Search | The selection opens in a floating web window, **one per tab**: a later search in that tab loads the new query in it as a navigation (‹ › walk the queries); Escape and focus go back to the source pane; the engine is a setting. S–M only when limited to reusing the existing web-float chassis | PS 83 (2026-09-26, and its late corrections) | ruled | T8, C3a | S–M | — |
| T12 | Page elements and screenshots | Alt+click picks a page element; a comment carries its element description and a screenshot (C3's element and screenshot extension) | mem:workbench-05-tab-scope-and-handoff (2026-09-20, 2026-09-23); WB §8 row 6 | ruled (gesture) | T9b, C3 | M | — |

### 2.B The browser

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| B1a | Several pages in the web pane | The owner, 2026-09-27: *"if the browser can get several tabs early, do that"*. A visible strip of pages in the **existing** web pane class: open a page in a new page, switch, close; a link from a page in use opens beside it, never over it. **No** promotion to a class of its own, **no** agent verbs, **no** profile change. **What it promises about lifetime** (revision (e)): a hidden page of the strip stays a live page for the session (its engine and document kept, sized but not shown, as hidden seats are today); after a restart the ordered list of open pages and the active one come back, each loaded at its last committed URL — document state (scroll, form input, script state) does not survive a restart. **The link promise** (revision (e)) covers ordinary same-frame user-link navigation on both platforms as well as `target=_blank` and user-initiated new-window requests; deliberate address entry, back/forward, reload, redirects and script navigation without a gesture stay navigations in the same page, classified so none becomes a new page; a request routed to a new page keeps the source page's navigation and mint admission (`webnav`), not only the destination's address-bar gate; request forms an engine cannot attribute to a user gesture are named in the note as unsupported. B1's note defines "page in use". **Prerequisite:** the page-set lifecycle contract in B1's Codex-reviewed note, due at 0.5.0 (§4.2) — not C3a's selection and DOM readers | the owner's sentence of 2026-09-27; Q10 (ruled in direction, 2026-09-27); `webhost::WebSeat`, `WindowRuntime.web` (OC census row 130), `bt_platform::PageVisual`, `webnav::Origin`; DESIGN §7.9 ①②③⑦⑧, §7.12; the Codex check of (d), findings 1–4 | ruled (the owner, 2026-09-27); no design yet (B1's note). **Revision (h): moved from 0.5.1 to 0.5.2**, after B1b: the owner's multi-instance ask of 2026-11-30 comes first; B1a then gives a pane of any environment several pages | B1's design note (its page-set lifecycle contract), D1, B1b (preferred: the page set is built over C4's environments, not today's single one) | **M, provisional** — decomposed and re-estimated after B1's 0.5.0 note, in two parts. (i) **The owner and lifecycle migration:** a live-page key distinct from the pane (`WindowRuntime.web` is keyed by `LeafId` and `bt_platform::PageVisual` is `{tab, seat}`, so two pages in one pane need distinct native visual keys); the census row's 22 functions in 9 modules, many of them all-page or addressed lifecycle work — retirement, cross-window transfer, DPI, capture, docking and pane moves, local-file refresh, blank-page withdrawal, window shutdown, placement, event draining, scheme propagation — not reads of the shown page; outcome, commit and focus routing by page rather than by pane; the pool and current-buffer projection; restart restoration of the page list (a session schema addition). (ii) **The strip and the navigation entrances:** the link classification above on both platform arms (Windows `NavigationStarting` and `NewWindowRequested`, handled and dropped today; WebKit's main-frame policy and `targetFrame == nil`, cancelled today) and their validation on both platforms | — |
| B1 | The browser pane's promotion | "Browser upgrade" (owner, 2026-09-27): the browser becomes its own class beside shell, files and preview, *"closer to a real browser"*, callable by agents; the 2026-08-19 web-preview rulings need re-ruling because their premise changed (§3 rows 11, 22–24). **Several pages with a visible strip, and a link never replacing a page in use, are ruled (Q10, 2026-09-27) and arrive first as B1a**; B1 promotes the pane with its pages rather than rebuilding them. **B1's note carries the page-set lifecycle contract B1a and C3a both consume** (revision (e); §4.2). Designed together with B2, on C3. **No design note exists; it is due at 0.5.0** (revision (d)), so B1a is built to it. **Revision (h):** B1's "callable by agents" half arrives first as **B1b** (one environment per profile, a debugging endpoint, `folio browser …`), on C4, written in `docs/plans/design/browser-multi-instance-2026-11-30.md`; B1's own note still owes the page-set lifecycle contract, due in 0.5.0's design column, ahead of B1a and C3a in 0.5.2 | mem:ui-agent-workbench-scope item 2 (2026-09-18) and 2026-09-20 night; WB §9, §10 Q10; mem:rulings-evolve (2026-09-20); mem:preview-line-numbers-deferred (2026-09-18); the owner's sentence of 2026-09-27 | asked (the promotion); pages and links ruled; no design | B1a, B1b, C3, D1, O1a | M–L (design), then L | §6 Q10 (the rest of the note's scope) |
| B1b | Browser multi-instance: one pane, one environment (revision (h)) | **One browser pane is one isolated browser environment**: its own cookies, cache, storage and sign-ins, so several agents' Playwright skills never share a browser. A pane opens on a **profile**: *Blank* (the default for an agent: a new temporary profile, deleted when its pane closes) or a **named profile** the person created and signed into (*my Xiaohongshu*, *school Canvas*); two panes on one named profile share its environment, like two windows of one browser. On Windows the environment of a **Blank profile whose pane an agent opened** opens a **debugging endpoint** on the loopback address, for that pane's life only, so Playwright's `connectOverCDP` drives that pane's browser with no change to an existing skill; the endpoint is handed only to the agent that opened the pane, through MC1 (`browser_open`) or `folio browser open` (T1), never written into an environment variable or a file. **A named profile gets no endpoint in 0.5.0** (Q34, ruled 2026-11-30): an agent drives it only through MC1's own browser tools, which pass C5's door. **macOS** gets the isolation (a `WKWebsiteDataStore` per profile) and MC1's own browser verbs, and no debugging endpoint (WKWebView has none); an agent that needs Playwright there uses Playwright's own browser, hosted and isolated per agent by MC2's Playwright MCP — not attached to Folio's panes, and no arbitrary script redirected (Q33, ruled 2026-11-30). The pane stays visible in the agent's own tab and does not take the focus; it is never headless by default. A signed-in profile opens for an agent only through C5's door; posting, replying or liking on a social site raises a "needs you" card first, every time, on every route (Q35, ruled 2026-11-30). An environment is a browser process tree of its own, so **a cap limits how many Blank environments exist at once — a count with refusal at admission, not eviction and not a memory bound** (revision (l)): environments being created and closing ones count, globally across windows and agents; an agent asking for one more is refused with the count, the limit and the remedy, and no other pane is closed. **The cost, measured** (spike S-1, 2026-12-01, runtime 158): about 145 MB private and 290 MB working set per blank environment, nothing shared between two, and 0.15–0.4 s to its first controller (about 0.8 s after the machine was idle); the cap's N is open as the owner's packet Q5 (revision (l)): default 4, measured before release with four Playwright-driven Blank environments at once, and 2 — the one concurrent case measured — if that measurement fails. **What Playwright gets, measured** (spike S-2, 2026-12-01, Playwright 1.65.1): `connectOverCDP` drives the pane — `goto`, `fill`, `click`, `evaluate`, `screenshot`, interception, tracing — and every navigation of the pane passes Folio's `NavigationStarting` gate (a cancel is `net::ERR_ABORTED` in Playwright); but `newPage()` and `newContext()` open browser windows Folio never sees (no gate), downloads under Playwright's defaults bypass Folio's cancel and show the downloads bubble, and `browser.close()` only disconnects. So the CDP road is **the agent's own disposable browser** (recommended; open decision below), in revision (l)'s narrower words: Folio gates the pane's own navigations and mediates no other CDP action; the agent's extra windows are its own, on a Blank profile that starts with none of the person's sign-ins (not a promise that it can never hold one); Folio ends them all with the browser at pane close, or at the next start after a Folio crash; **no downloads at all in an agent's Blank pane** (rule A, the coordinator's ruling of 2026-12-03, revision (m)): spike S-8 (2026-12-03) showed that the profile's `DefaultDownloadFolderPath` does not hold against a client's `Browser.setDownloadBehavior` and that the handler is not even raised under one, while Folio's own CDP connection is told of every download and can cancel it — so the handler cancels and Folio's connection cancels every download it is told of, and a client that sets `allow` still gets nothing; a person's browser pane, and every pane without an endpoint, keeps today's handler alone (ticket 25 of the 0.5.0 ticket plan later); the per-pane download folder of ticket 20 becomes **rule B, a later rule, open since 2026-12-03**, for once a filtering proxy or an engine change lets Folio keep the folder authoritative; the downloads bubble, which S-8 saw take the foreground, never opens in an agent's Blank pane; the Agents page's wording says what the gate covers. **Acceptance adds** (revision (j)): Playwright's `connectOverCDP` drives an agent's Blank pane and each of its navigations passes the gate; closing the pane ends the whole browser — windows the agent opened through `newPage` and `newContext` included — and the port stops answering (CDP `Browser.close`, then the process ended past a bound); a stale `DevToolsActivePort` is never reported as an endpoint; with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` set where Folio starts, Folio's own panes have no endpoint. **Acceptance adds** (revision (l)): each of WebView2's six override variables set where Folio starts changes nothing of Folio's, whichever route creates the first environment; a Folio killed mid-close leaves nothing at the next start but what that start ends and deletes; a kill never reaches a process other than the browser whose handle was kept; N + 1 Blank environments refused without closing a pane. **Acceptance adds** (revision (m)): in an agent's Blank pane, a Playwright client that calls `setDownloadBehavior` with `allow` and triggers a navigation download, an `<a download>`, and a `fetch` + blob download — and the same under Playwright's default connection — leaves no file anywhere, opens no downloads bubble and moves no foreground, and sees each download cancelled; a person's pane cancels the same three with the handler alone. The real-engine tests need a signed-in session: session 0 refuses a controller with `0x80070578` (S-1), a skip reason for the build box's runs. On macOS (spike S-3, 2026-12-01, macOS 26) identifier stores isolate cookies and persist; the profile record holds the UUID, removal waits until every view of the profile is gone | the owner's words of 2026-11-30; mem:browser-05-multi-instance-1103 (2026-11-03: the proposal, then the owner's additions on the sign-in door); `crates/bt-platform/src/webview.rs:814`–`825`, `:1067`, `:1080`; `crates/bt-app/src/webhost.rs:695`, `:749`; `crates/bt-platform/src/macos_webview.rs:1531`; spikes S-1, S-2, S-3 (2026-12-01, revision (j)); spike S-8 (2026-12-03, revision (m)) | asked (the owner, 2026-11-03 and 2026-11-30); the door ruled (2026-11-03); Q33–Q35 ruled (2026-11-30); note written; port 0, `DevToolsActivePort`, the loopback binding and the shutdown measured (2026-12-01); reviewed 2026-12-03 with C4, reworked (revision (l)); download control measured and rule A ruled (2026-12-03, revision (m)) | C4, C5, V6a, T1 (the CLI half), MC1 (the agent half); today's look, no D1 (revision (h)) | L (Windows) + M (macOS) | §6 Q33, Q34, Q35 ruled. Open (revision (j), moved into the owner's packet for 0.5.0 by revision (l), each recommended answer the default the tickets assume): **Q3, the CDP road as the agent's own disposable browser**, with the narrower guarantees (the browser note §3, §11; if refused, no endpoint until a separately reviewed enforcement exists); **Q4, a policy from outside is not changed by Folio but checked**: the registry's values read before an environment is created, an agent's Blank refused for added arguments and every profile but Folio's own for a folder override, with the reason (if refused: documented only, and the guarantees gain "unless a policy on this machine says otherwise"); **Q5, the cap N** (default 4, measured); **rule B, downloads into a per-pane folder** (open since 2026-12-03, revision (m); the owner's to rule once a filtering proxy or an engine change lets Folio keep the folder authoritative). Owed: spike S-7 (the pinned Playwright MCP release on macOS). Done: spike S-8 (2026-12-03). Verified at the ticket: the oldest runtime accepted (S-1 and S-8 ran on 158 only; both re-run on it), `bringToFront` and the agent's windows against Folio's foreground; the downloads S-8 did not measure (from a popup or a `newPage` window, `data:` URLs, a service worker, one Chromium marks dangerous, the cancel racing a tiny file); on macOS the API on macOS 14 and `localStorage` isolation in the app |
| B2 | The browser's security model | A separate profile by default without the person's cookies; an agent reaches local addresses by default; sites granted one by one. **Revision (h):** the separate profile arrives with B1b and C4 (an agent's default profile is *Blank*); the sites granted one by one stay here | mem:ui-agent-workbench-scope (2026-09-18, accepted by the owner); WB §8 row 7; mem:workbench-05-tab-scope-and-handoff (point 3) | ruled (direction) | B1, C3, C4 | in B1's design | — |
| B3 | Watching an agent drive a page | Its own visible cursor with the vendor's mark; the person's touch takes over; closing the pane sends it to the background with a row "driving a web page · domain" and Stop, never invisible (a change of close from retirement to background, which C3 must allow); WebView2 has CDP, WKWebView needs a second implementation | WB §8 row 7, §13.6 (0.5.x, last) | ruled (last) | B1, B2, T5, T3b, C3 | L | — |
| B4 | Room for 0.6 in the browser | How a remote machine's dev server would be addressed in the local browser pane: a recorded design seam, not a reverse proxy built in 0.5 | mem:dinotty-reference (point 5, 2026-09-18) | proposed | B1 | S (a design section) | — |

### 2.N Folio's MCP server and the services behind it (revision (h))

The owner's three asks of 2026-11-30 are B1b (§2.B), MC1 and MC2. The ids are
MC1 and MC2 because M1 and M2 are the Mac's rows (§2.M). Both rows are written
out in `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`.

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| MC1 | Folio's MCP server | **`folio mcp`, over stdio, started by the agent from the one entry Folio registers in its configuration** (T6: the top-level `mcpServers` of Claude Code's `.claude.json` and Codex's `config.toml`, user scope only, in the folder the pane's launch environment names (Q36, ruled 2026-11-30), by the hooks installers' edit — byte-keeping for `config.toml`, value-keeping for `.claude.json`, which Claude Code rewrites whole (spike S-4, 2026-12-01) — with an uninstall mark each). The process gets its pane's tool credential (T2) from the pane's environment: Claude Code passes a stdio server its whole environment (spike S-4), Codex only its default set plus what the entry's `env_vars` names, so Folio's Codex entry lists `FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE` (spike S-5); a variable missing in `folio mcp` is a refusal that names it, never a fallback; it speaks to the running Folio over a local endpoint with a reply channel, built on the attention and launch pipes' primitives (`crates/bt-platform/src/launch_pipe.rs:1`–`23`: the logon-session descriptor, the server's identity asked of the kernel), and C6 routes every call to its session. **The tools, and who may call them without a card** (C5): `panes_list` — the panes of the caller's tab (other tabs: T3a's *read other*, asked once per agent per session); `pane_open` — a shell, an agent or a preview in the caller's tab, unfocused (another tab: *operate*); `pane_focus` — *operate*, always asked (it moves the person's focus); `pane_read` — a terminal pane's screen text, bounded, with a revision (own tab free; other tabs *read other*); `pane_send` — text typed into another pane, T3b's send tier, per target pane, shown on that pane and never persistent, admitted through C2 (**0.5.1**); `browser_open` — a browser pane in the caller's tab on a profile (B1b): *Blank* without a card, a named profile through C5; it returns the pane and, on Windows and for a Blank profile only, the debugging endpoint, with the line saying that Folio's gate covers the pane's own view and that windows the agent opens itself are its own and close with the pane (revision (j), spike S-2) (a named profile has none in 0.5.0 and is driven through the browser tools alone; Q34, ruled 2026-11-30); `browser_list`, `browser_close` — the caller's browser panes; `card_ask` — raise a V6a card and wait for its answer (T3a's *notify*, granted with registration; muted per agent as V5 says); `recent_files` — the caller's tab's recent paths and opens (O3a's per-tab model, built here without its view). Capability discovery, versions and structured errors are T1's; every call is an L2 line | the owner's words of 2026-11-30; WB §6; TF §2–§4 and the owner's rulings (2026-09-24); T1–T6; mem:browser-05-multi-instance-1103 (2026-11-03); spikes S-4, S-5 (2026-12-01, revision (j)) | asked (2026-11-30); tiers ruled (TF); Q34, Q36, Q37 ruled (2026-11-30); note written, reviewed 2026-12-03 with C5 and C6, reworked (revision (l): `folio mcp` reads stdin while replies wait, keeps ids as they came and refuses a reused one; `card_ask` is class *operate* under T3a's *notify*, `pane_send` *write* under T3b's *send*; the endpoint's limits stated per platform) | T1, T2, T3a, T3b, T6, C5, C6, V6a, B1b (browser tools), L2; C2 (`pane_send` only, 0.5.1) | L | none open (§6 Q34, Q36, Q37 ruled); verified locally at the ticket (Q37): a move keeps identity, a replacement invalidates capabilities, a pending card cannot authorise a replacement session, an agent's exit ends its run's access while its shell lives on |
| MC2 | Folio's connectors behind its MCP | **The outside services every agent reaches through MC1's one door, in two layers.** (1) **Built-in connectors**, implemented by Folio in Rust over the system's own network stacks, adding no package: **e-mail and calendar first**, connected so that no Google review is needed (revision (k), the owner's ruling of 2026-12-01). **Mail over IMAP and SMTP with an app password** — Gmail's app passwords (the account needs 2-Step Verification) or any IMAP and SMTP provider's own password — on a TLS socket over the system's TLS (Schannel on Windows, Network.framework on macOS), which Folio does not have yet; no Gmail API and no OAuth for mail. **Calendar reads from the calendar's private ICS address** (Google's *Secret address in iCal format*, or any provider's ICS feed), pasted once, read-only, fetched by the system's HTTP stack (`crates/bt-platform/src/http.rs:1`–`30`, WinHTTP, and NSURLSession, which today carry one GET). **Calendar writes** (create or change an event, answer an invitation) through the Google Calendar API with Folio's own OAuth client in Google's unverified *In production* state, by OAuth's desktop flow (a browser sign-in, PKCE, a loopback redirect); the HTTP stack grows the methods and headers that API needs. CalDAV, Microsoft's OAuth for Outlook and Canvas come later. **Their secrets — the app password, the ICS address (whoever has it reads the calendar) and the calendar's tokens — are held only by Folio**, in the system's secret store — DPAPI on Windows (`Win32_Security_Cryptography`, a feature already on, `crates/bt-platform/Cargo.toml:1070`), the Keychain on macOS — and are never written into an agent's configuration, environment or any file an agent is pointed at; no tool returns one. That is a broker, not an OS boundary: DPAPI and the Keychain protect a token per OS user, so a process of the same user — an agent's included — could in principle read what Folio can read; absolute isolation would need an OS boundary, and no text Folio shows claims otherwise (Q35, ruled 2026-11-30). (2) **Hosted third-party MCP servers**: Folio keeps their configuration (secret values in the same store), starts them on first use, one instance per calling agent session unless the server is declared shared, and re-exposes their tools under their own prefix through MC1, so an existing server works on day one and the agent still sees one entry; a hosted tool's `readOnlyHint` is its server's claim and makes it *read* only once the person has marked that server trusted (Q35). On macOS this layer is also Playwright's route: Playwright's MCP server hosted per agent with a profile folder of that agent's own (Q33). A hosted server needs whatever runtime it needs (Node, Python); it is optional, and Folio ships none of them. **Writes** (send a mail, accept an invitation, post a comment) raise the "needs you" card first (V6a, C5), with *Always allow* per agent and account, the account and payload frozen on the card and re-validated when the call runs (Q35); reads of a connected account are asked once per agent and account; **every call is an L2 line**. **Accounts** are added, signed out and switched once, in Settings ▸ Agents (V9b): for mail the person pastes the address, the server and an app password; for a calendar's reads, its ICS address; for its writes, they sign into Google once in the system browser; switching the agent's own vendor account (a claude.ai sign-in, a Codex sign-in) changes nothing here, which is the reason the owner wants the services at Folio's level. Text that comes back from the outside (a mail's body, an event's description) is untrusted and arrives in C6's envelope | the owner's ruling of 2026-11-30 (relayed by the coordinator): built-in connectors with tokens in the system store, hosted servers behind Folio's MCP, writes behind the card, every call logged, accounts switched once in Settings; mem:browser-05-multi-instance-1103 (2026-11-03: e-mail, Canvas, calendar; the hosted connectors reconnect on an account switch); the owner's ruling of 2026-12-01 (the connection roads, revision (k)); Google's and Microsoft's pages read 2026-12-01 (§9) | ruled (2026-11-30; Q35 ruled the same day, after Codex's review; the connection roads ruled 2026-12-01, which closes Q32); note written, reviewed 2026-12-03 with C5 and C6, reworked (revision (l): each write an execution record; a connector's account a typed id with a generation; a hosted server's id without underscores; every hosted tool of a social-marked server asked; open: the owner's packet Q8, Q9, Q10) | MC1, C5, C6, V6a, V9b, L2 | L (connectors: a TLS socket, IMAP, SMTP, an ICS reader, the calendar API) + M (hosting) | **Acceptance** (revision (k)): mail searched, read and sent over IMAP and SMTP against a real Gmail account with an app password, and against one other IMAP provider; a calendar's events read from its ICS address, a recurring event and its exceptions included; an event created and changed, and an invitation answered, through the unverified client after its warning page. **What Google's pages say** (read 2026-12-01; addresses in §6 Q32): the unverified *In production* state takes 100 new users in total over the project's whole lifetime, never reset, each after the unverified-app screen; its refresh tokens have no fixed expiry, unlike *Testing*'s seven days, but still stop working when revoked, after six months unused, beyond 100 live tokens per account and client, or when a Workspace administrator restricts the service; reading calendar events is Google's own example of a sensitive scope, no Google page lists each Calendar scope's class, and a sensitive verification takes about ten business days with no security assessment. **Which scopes**: the narrowest that creates, changes and answers the person's events (`calendar.events.owned`, and `calendar.events` only if answering an invitation needs it), their class read in Google's console when they are added, pinned at the ticket; their verification submitted only when the preview approaches the cap. **Open:** (a) **Outlook.com** has refused Basic authentication, a password over IMAP included, since 2024-09-16 (Microsoft's page, §9), so its road is Microsoft's OAuth with Folio's own app registration — a later point release, the registration's terms read then; (b) **accounts an app password cannot serve**: Google's page says the option may be missing on a work, school or other organisation's account, with Advanced Protection, or when 2-Step Verification uses security keys only — the mail connector's row in Settings says so in its own words, and such an account has no mail road in 0.5.0; (c) Google revokes every app password when the account's password changes, and calls app passwords *not recommended*: Settings reports a refused password as an app password that no longer works, and no Folio text calls the road safer than it is; (d) how fresh a Google ICS feed is, which no Google page states: measured at the ticket; (e) on a provider whose SMTP server files no copy, a sent mail is appended to the Sent folder over IMAP. If 0.5.0's scope slips, this row moves to a point release (Q37) |

### 2.P Preview and documents

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| P1 | Preview beauty and line numbers | Highlighting where there is none (`.ps1`) and readability where there is; line numbers for code, plain text and diffs (two columns), the Markdown source face only; a click on a number selects the line; "copy as reference" (`path:324-329`) for agents; the prototype's first round (a 42 em measure, growing margins, the type ladder, a Line numbers menu row) | mem:ui-agent-workbench-scope item 7 (2026-09-18); mem:preview-line-numbers-deferred (2026-09-18); PS 53, 59 | asked; explored, not ruled | D1 | M–L | — |
| P2 | Markdown editing conveniences | "Markdown editing conveniences, the preview's completion and the UI restyle go together in 0.5" | mem:ui-design-05-approach-0922 (owner, 2026-09-23) | asked; unspecified | A5, D1 | S–M (design); the build is sized and scheduled only after the note (revision (c)) | — |
| P3 | The formula renderer as a separate process | A render has no time or memory ceiling today (worst measured ~5.4 s); "the correct answer is a separate process that can be killed, in 0.5" | mem:roadmap-2026-09-15 (2026-09-17) | proposed | — | M–L | §6 Q19 |

### 2.D The design system

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| D1 | The tokens, specified | Colours (light: Apple's macOS system colours for marks and coloured text at every size; dark: today's; two blues — the identity accent keeps #3059d8 / #7a99ff for folders, links, focus, primary button and ticks, Apple blue is for state and graphs), spacing 4/8/12/16/24/32, the type scale, control heights, state rules (a control keeps its plate, a readout changes tone only; the light hover/open tone of a coloured glyph is the hue "pressed", 87 % of its HSL lightness, replacing round 23's value), ✓ for selection; the colour toggles are final; **rounded panels are a trial (an exploration)**, and the sidebar stays a plain column; pages are not covered | IDX (D05-1, dispatched 2026-09-27); mem:ui-05-design-pick-0926 (2026-09-26, 2026-09-27); PS rounds 20–26 | in flight (docs) | — | S–M | its own open table; §6 Q28 |
| D2 | The tokens land in the product | A generated palette table from the tokens file; the looser density as the chrome's default; the terminal grid, its font sizes and the title-band slots keep their measured values | D05-1 ("so a later ticket can generate the product's palette table"); mem:ui-design-05-approach-0922 (2026-09-22: "more modern = a new system, not a new identity") | ruled (direction) | D1, D3, precondition 2 (§1) | M–L | — |
| D3 | Overlay translucency in encoded space | D-65's L variant and D-66: a fading surface stops showing text before its plate, and translucent inks match the CSS mock; "before the 0.5 restyle" | SD D-65, D-66 (0.4.7) | ruled (0.4.7) | — | M | — |
| D4a | The icon picks 0.5.0 uses | Zoom Z1, Restore R1, Split with S9, Duplicate D3, Move to M1 and the Move submenus' glyphs; the sub-agent glyph G2; the outline folder derived from the filled folder's silhouette, hollowed (round 25) | PS 36, 42, 43, 49, round 25 (2026-09-27) | ruled | D1 | S–M | — |
| D4b | The rest of the icon catalogue | The remaining rows of the picking sheet and the gear eventually redrawn on the house grid, each dressed with its surface; what the owner asked: *"simple and clean, and clearly descriptive"* | PS 34; WB §4.5, §4.9; mem:ui-agent-workbench-scope (2026-09-18) | asked | D4a | M (spread over surfaces) | — |
| D5 | Marks and the trademark review | Official vendor marks except Claude's, which is the own-drawn eight-ray burst (2026-09-23); **a monochrome vendor mark wears the primary ink wherever it sits, whatever the text beside it; coloured marks keep their own fills** (PS 81, the standing states-and-glyphs rule); one replaceable slot per vendor; each vendor's brand guide read before shipping | WB §4.9, §13.4; PS first round (2026-09-23), 81; mem:agent-coverage-systematic (2026-09-20) | ruled (see §3 row 1) | — | S–M | — |
| D6 | Whole-window drafts and "always light" | A full-window style draft in both themes beside the mock; a static edge highlight on tabs and controls (the static layer of macOS 26's material), not an animation | mem:ui-design-05-approach-0922 (2026-09-27) | asked (exploration, not ruled) | D1 | M (design) | — |
| D7 | Fewer words | No string explains the interface: a string names a thing, states a fact, or is the person's or the agent's own words; a state is one word | WB §11.4 (owner, 2026-09-20); mem:fewer-words-in-ui | ruled (a house rule) | — | — | — |

### 2.G Agent coverage

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| G1 | The coverage survey lands and orders the work | The owner, 2026-09-20: *"shouldn't we build a table of the mainstream ones — what you have now is still all from me telling you"*; the 2026-09-22 fifteen-vendor table (adoption, permission hooks, turn-end hooks, screen text, notification protocol) replaces the 2026-09-20 survey in the repo and sets the adapter order | mem:agent-coverage-systematic (2026-09-20, 2026-09-22); SURVEY; WB §13.5 | asked; **landed 2026-12-03** (SURVEY; the adapter order is its §6) | — | S | — |
| G2 | One Claude-shaped hook reader | Parameterised (config root, file path, event aliases) so about seven vendors that rebuilt Claude Code's event layer cost rows and a config template, not code; Gemini, Qwen and Kimi rows first | WB §13.5; mem:agent-coverage-systematic (2026-09-22) | proposed | G1, L1 | M | — |
| G3 | Gemini CLI | Its own ticket after the first 0.5 (its hook is a shell string with no `args[]` form) | WB §13.5, §13.6 (0.5.x) | ruled (0.5.x) | G2 | M | — |
| G4 | The generic lane | Parse OSC 99; set `OPENTUI_NOTIFICATION_PROTOCOL=osc777` in pane environments; never claim to be another terminal; ask vendors to add Folio to their allowlists only "once we have a few hundred stars" (owner, 2026-09-23) | mem:agent-coverage-systematic (2026-09-22, 2026-09-23) | proposed; the allowlist timing ruled | L4 | S–M | — |
| G5 | Several models side by side | Comparing models on the same task | mem:ui-agent-workbench-scope (2026-09-18, a coordinator addition the owner accepted in general) | proposed; no design | — | — | §6 Q20 |

### 2.K The desk assistant

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| K1 | "Where did I leave it" | A low-presence helper: a desk card per agent pane (what you last said, the start of its last answer, how long ago) with no model; plans kept outside agent memory in a `DESK.md`; an optional model with the user's own key to extract decisions, each with its source. Its place in 0.5 was named on 2026-09-18 | mem:desk-assistant-plan (2026-08-30); mem:ui-agent-workbench-scope (2026-09-18) | asked; three decisions open | L1, S2 | S–M (design) | §6 Q20 |

### 2.M Platform

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| M1 | The Mac's full menu bar | "If it is done, do the whole menu bar"; single-pane zoom belongs there, not as a lone row | mem:pane-zoom-design-0923 (owner, 2026-09-24: its own 0.5 Mac-polish item) | ruled (0.5) | — | M | — |
| M2 | The Mac gear's hover without a plate | The owner's 2026-09-23 ruling differs from the build (a pill wash since 2026-09-14): a product change | PS decisions of 2026-09-23 | ruled | D1 | S | — |

### 2.R Remote and mobile groundwork (laid in 0.5)

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| R1 | The mobile app's design project | A separate project for the mobile design (created 2026-09-27, ticket M-0); the style-ref sample is its starting point; the app presents messages and information, it is not a projection of the desktop; it will consume the ledger. Independent of L3 shipping; its schema is coordinated with L3a and S2 | IDX (M-0, 2026-09-27); mem:mobile-app-is-not-a-projection (2026-09-21); mem:ui-05-design-pick-0926 (2026-09-26) | in flight (design only, outside this repository) | — | S–M | — |
| R2 | The remote protocol, designed only | In 0.5 remote gets its protocol design, not code, against §5.1's contracts (a)–(e) while they are being implemented; the 2026-09-10 research was written when remote was 0.4 and is its starting point | the coordinator's 0.5 order (2026-09-27, the owner agreed to the parallel list); `docs/plans/remote/research-2026-09-10.md` | proposed | C1, A7a, L3a | M (design) | — |

### 2.X Other

| id | title | what it is | source | state | depends on | size | open decisions |
|---|---|---|---|---|---|---|---|
| X1 | The Chinese copy of 0.5's strings | New strings ship in English and are listed in `CHINESE_PENDING`; the Chinese copywriter writes them later. No source rules when | standing rules §Copy | open | — | S per batch | §6 Q16b |
| X2 | The web demo | Real rendering in the browser (wasm) with a fake shell of five or six preset commands; replaces the website's hand-drawn demo; "the 0.5 stage" | mem:bt-app-split-freshness-0918 (2026-09-20); mem:publicity-plan (2026-09-20) | asked | A13 | M–L | §6 Q19 |
| X3 | The adversarial audit | Once per minor version such as 0.5 (not per 0.5.x), strictly triaged | mem:pace-and-split-priority-0921 (the coordinator's answer of 2026-09-21, recorded as pending the owner's acceptance) | proposed (acceptance not found) | — | M | §6 Q30 |
| X4 | Domestic promotion at the 0.5 release | Xiaohongshu and the like wait for 0.5. The claim *"the whole of Folio can be driven by an agent"* waits for the acting verbs (T5); until then the pitch is attention routing | mem:publicity-plan (owner, 2026-09-20); mem:product-philosophy-extensibility (2026-09-20) | ruled (timing) | — | — | — |

## 3. Where a later ruling replaced an earlier one

| # | earlier | later (taken) | where |
|---|---|---|---|
| 1 | Claude's glyph is U+2733, drawn geometric, in Claude's orange (2026-09-20 evening) | Claude wears the own-drawn eight-ray burst `claude-a` (2026-09-23); every other vendor keeps its official mark | WB §13.4 → PS first round (2026-09-23) |
| 2 | Comments are never auto-submitted (WB §8 row 6; §13.3.4 "sends no Enter") | Send types the batch and then Enter (2026-09-24) | TF R1 |
| 3 | The badge is not drawn while the rail is on screen (WB §4.4, §11.3) | The badge stays in every tab mode (2026-09-23) | PS first round (2026-09-23) |
| 4 | Used-up quota turns the chip red when every in-use account is exhausted (WB §11.9) | Used up is amber and static; red is only a failed agent (2026-09-24) | PS 78 |
| 5 | The quota strip comes after 0.5 (2026-09-15) | Quota is part of 0.5 (2026-09-18) | mem:roadmap-2026-09-15 → mem:ui-agent-workbench-scope |
| 6 | The pane `⌄` menu: five items with one `Move to ▸` (2026-09-23, item 41) | Six items, `Move to tab ▸` and `Move to window ▸` (2026-09-23, item 46) | PS 41 → 46 |
| 7 | Search opens a web pane beside the selection (the prototype's first build, 2026-09-25) | Search opens a floating window (2026-09-26) | PS 83 |
| 8 | The translation card is the tab's agent's (the prototype's first build, 2026-09-25) | Offline dictionary plus the user's own key; never the agent (2026-09-26) | PS 83 |
| 9 | The tool token extends `FOLIO_ATTENTION` (WB §11.9) | A distinct tool credential (2026-09-24) | TF review item 1 |
| 10 | Allow / Deny on rows and in the list (the mock, WB rev 1) | None anywhere (2026-09-20, confirmed 2026-09-23) | WB §11.2; PS second round (2026-09-23) |
| 11 | The web preview is one page per pane, no tabs (2026-08-19) | The browser becomes its own class, closer to a real browser (2026-09-18) — the pages and links were ruled on 2026-09-27 (rows 22–24); the rest is unruled (B1) | WB §9 |
| 12 | Crawling a vendor's session directory by a guessed layout is not done; a transcript path an agent handed over may be read (WB §14.4, 2026-09-20) | **Not a replacement — a boundary to reconcile** (revision (b)): the 2026-09-26 ruling chooses the agents' local transcripts over the screen and orders format research; it does not authorise broad discovery. Both hold until research says otherwise: render the known session's handed-over transcript, and use the vendor's own picker for other sessions (S2, Q22) | mem:ui-agent-workbench-scope (2026-09-26) |
| 13 | The ledger is keyed by pane: `{TabId, SeatId, incarnation}` plus an agent-lifetime epoch (WB §13.2, 2026-09-20) | A stable session identity separate from the view address; `Site` names a session; routing sits beside the session registry (2026-09-25) — C1. The rail keeps one live row per pane as a presentation rule | OC §5.1 step 3, (b)6; AR §12.1 |
| 14 | The agent card peeks after 350 ms, the `⌄` pins it, and the attention list's rows are the same component (WB §4.3, §4.4) | A 250 ms rest peeks it, a click inside the card pins it, a row click navigates; the attention list's rows carry no card (2026-09-23). The tab glance card keeps 350 ms | PS 18, 19 |
| 15 | Monochrome marks follow the theme's text colour (WB §4.9) | A monochrome vendor mark wears the primary ink wherever it sits, even beside muted text; coloured marks keep their fills (2026-09-24) | PS 81, states-and-glyphs rule |
| 16 | The light hover/open tone of a coloured glyph is the darkened value at 4.5:1 (round 23, 2026-09-26) | The hue "pressed", 87 % of its HSL lightness (round 24, 2026-09-27); the sidebar stays plain and rounded panels are a trial (round 25); the identity accent is kept beside Apple blue (round 26) | PS rounds 24–26 |
| 17 | `folio` resolves on the pane's `PATH` (the tool-face note's first draft, Q2) | An absolute, quoted executable path on the envelope's last line for the first release (2026-09-24) | TF owner rulings |
| 18 | A dictionary miss falls through to the AI (item 83's first build) | A miss shows "Not found" with no AI call; lookup is contextual (2026-09-26 late) | PS 83 corrections |
| 19 | Search: one pane per tab (item 83, 2026-09-25) | One floating window per tab, reused, with query history and focus return (2026-09-26) | PS 83 |
| 20 | The waiting row sticks to the rail's top because the badge is hidden while the rail shows (WB §11.6, §11.11 Q1) | The badge is shown in every mode, so the sticky row is optional, not a remedy (2026-09-23) | PS first round |
| 21 | Comment Send submits with Enter (TF R1, 2026-09-24), read in revision (b) as covering every typed input | R1 covers comment Send only; the notification reply stays paste-only with the agent's draft preserved (WB §13.3.1). C2 carries both modes (revision (c)). **Superseded by the owner's ruling of 2026-09-27** (revision (f)): the reply follows its view: the conversation view sends to the agent; a terminal view sends keystrokes as typed, Enter included; no paste-without-Enter mode | TF R1, review item 4; WB §13.3.1; the owner's ruling of 2026-09-27 (remote-seam note §7 Q8) |
| 22 | The web-preview form of 2026-08-19 (`docs/plans/web-preview/plan.md` §0, the line that makes the web page a preview pane's content): **no several pages inside the preview — several pages come from terminal-less tabs**; and its built form, DESIGN §7.9 ⑦, one page per tab (2026-08-22): a tab that already has a page takes a second address **as a navigation in that seat**, not a second pane or a second controller | Several pages with a visible strip in one web pane (Q10 ruled in direction, 2026-09-27), built first as B1a in the existing web pane class. What does **not** fall: the web page stays a preview buffer (§7.7 ①, §7.9) until B1's promotion (row 11), the preview-pane-per-tab singleton stays a rule about panes, and "history = the preview switcher" (2026-08-19) stays until B1's note scopes history | the owner's sentence of 2026-09-27; Q10; B1a |
| 23 | `window.open` / `target=_blank` in the same form (plan §0's line on the external profile, a review-round addition to the 2026-08-19 form): **only a user-initiated new-window request becomes a navigation in the same pane**, a popup without a gesture is cancelled; as built (DESIGN §13.38 row ⑳), neither opens anything | A link from a page in use opens **beside it, never over it**, as a new page on the strip (Q10 ruled in direction, 2026-09-27; B1a). What does **not** fall: a popup without a gesture is still cancelled, and the target still passes `webnav`'s gate — together with the source page's navigation and mint admission (revision (e)). The promise also covers ordinary same-frame user links, which take neither new-window door (B1a) | the owner's sentence of 2026-09-27; Q10; B1a |
| 24 | One engine, one thumbnail and one visual per pane: DESIGN §7.12 (2026-08-23, the correction to §7.9 ②), whose three window tables — `WindowRuntime::web`, `WindowRuntime::web_thumbs` and the compositor's visual table — are keyed by `LeafId{tab,seat}`, with `bt_platform::PageVisual{tab,seat}` as the native name | **Extended, not repealed** (revision (e), Codex's check of (d), finding 4): for B1a a pane holds an ordered set of live pages, so each table is keyed by a live-page identity and the native visual name gains the page; §7.12's rule that two pages alive in one window never share a name stays, now per page. Two further assumptions are extended the same way: **§7.9 ①'s committed-URL key** (`switcher_key`) stays the pool, switcher and history identity, but it is not a live-page identity — two open pages on the same URL are two pages; **§7.9 ⑧'s restored pool rows** are history, not an ordered set of open pages — B1a adds that set (and its restoration, B1a's lifetime promise) beside the pool. The pool, the switcher as history, the preview-buffer classification (§7.9) and the one-preview-pane-per-tab policy stay | the owner's sentence of 2026-09-27; Q10; B1a; B1's note |
| 25 | Unbinding a session's last view ends it in 0.5 (today's behaviour); a session outlives its views only in 0.6, behind the tray (remote-seam note §4.2's last-view row and §7 Q3, "0.5 as today", ruled 2026-09-27) | **Narrowed, not repealed** (revision (g)): a session the person or an agent **sends to the background** (S5) lives on with no bound view in 0.5.x; every other last-view unbind still ends its session as today. What does **not** fall: Folio quitting ends every session, services included, until 0.6's tray host; the tray itself stays 0.6. The note's §4.2 row and Q3 are the note's to amend, not this plan's | the owner's ruling of 2026-09-28 in conversation; S5 |
| 26 | **Folio never holds a third-party token** (the coordinator's proposal of 2026-11-03, which the owner's brief of 2026-11-30 still carried): an agent in any pane can run code, so a token in Folio's hands leaks on injection; outside services come from local MCP servers that Folio lists and writes into each agent's own configuration | **Folio's own MCP server is the one door; behind it Folio holds the connectors' tokens in the system's secret store and hosts third-party servers itself** (the owner, 2026-11-30). The worry was a token written into an agent's configuration, which the agent reads, prints and may commit; with this shape the agent is never given the token. What does **not** fall: no token in any agent configuration, environment, transcript or tool result; Folio writes one entry per agent configuration, its own, and no third-party entry. On Windows DPAPI binds a secret to the account, not to the program, so code running as the same account can still ask for it; the note says so (`folio-mcp-and-connectors-2026-11-30.md` §6). Q35's ruling (2026-11-30) states it for both systems: DPAPI and the Keychain protect per OS user, the broker keeps tokens out of agents' configuration and prompts, and it is not an OS boundary | the owner's ruling of 2026-11-30; MC2; mem:browser-05-multi-instance-1103 |
| 27 | **No Allow / Deny anywhere** (WB §11.2, 2026-09-20, confirmed 2026-09-23; §3 row 10) | **Not a replacement — a boundary** (revision (h)). WB §11.2 is about the agent's own permission prompts, which Folio has no way to answer (WB §11.1–§11.2). C5's card asks **Folio's own** question — may this agent use this Folio tier, profile or account — and Folio both delivers the answer and enforces it. Both hold: no Allow / Deny for the agent's prompts, an Allow · Deny · Always allow card for Folio's grants | C5; the owner's rulings of 2026-11-03 and 2026-11-30 |
| 28 | **A task board is refused** (§5.2's row, from WB §2: an orchestrator, a built-in controller agent, a task board) | The owner asked for a task board on 2026-11-03 and five prototype rounds drew it; on 2026-11-30 he called it *"useless now"*. It is **parked** as V14, kept and not deleted; WB §2's refusal of an orchestrator and a controller agent inside Folio stands | mem:workbench-05-task-board-1103; the owner's words of 2026-11-30 |
| 29 | **One web environment per process** (`docs/plans/web-preview/plan.md` §0; `crates/bt-platform/src/webview.rs:814`–`825`: two environments over one folder with different options fail, two with the same options are two browser trees for nothing) | **One environment per open profile** (C4, B1b). What does **not** fall: never two environments over one folder; the preview's and the person's own web panes keep today's environment and folder; a spare and a warm-up belong to one environment | the owner's words of 2026-11-30; C4 |
| 30 | **The first 0.5 is the attention surfaces** (WB §13.6's order; §5's slices ruled by Q1 on 2026-09-27: the rail, the badge and the notifications in 0.5.0, quota in 0.5.1) | **The owner's order of 2026-11-30**: the browser, Folio's MCP server and the connectors first; the conversation view next; the selection and comment rows; the appearance, agent-list and board rows after (§5) | the owner's words of 2026-11-30 |
| 31 | **Quota is part of 0.5** (2026-09-18, row 5), built in Folio as Q1–Q6 from a probe of each vendor (WB §7, mem:quota-strip-probe) | **Ported from Glance** (the owner, 2026-11-30): Glance, the owner's other program, already reads what AI tools spent and their accounts' windows (its `src/ai`); Folio ports those readers (Q1, Q2) once Glance's multi-account support is done, not before, and builds only the UI (Q3–Q6), against a fixture of the port's schema in 0.5.1. A Q7 drafted the same day, reading Glance's interface at run time, was withdrawn: the owner meant *ask Glance how it does it and do the same in Folio* | the owner's rulings of 2026-11-30 |
| 32 | **0.5.0 wears the new look** (§5's 0.5.0 row, 2026-09-27; the owner's clarification of 2026-11-03 that 0.5's new UI is drawn afresh, the allow/deny card included) | **The current look is fine** (the owner, 2026-11-30): the D-, O- and V-rows of the appearance work are not in 0.5.0–0.5.2. What does **not** fall: D1's specification stays the target of the later slice; a surface born before it (V6a's card, B1b's profile choice, V9b's tables) wears today's look and is restyled with the rest | the owner's ruling of 2026-11-30 |
| 33 | **Folio never touches the vendors' OAuth tokens** (2026-09-15, mem:quota-strip-probe: Folio starts the vendor's own CLI to read percentages and never reads, keeps or sends a token) | **Folio may read a vendor CLI's own sign-in** (Codex's `auth.json`, Claude Code's credentials) **and ask that vendor's usage endpoint, read-only, sent only to that vendor**, as Glance does for Codex (Glance `src/ai/codex.rs:138`–`160`, `providers.rs:213`–`223`). The residual risk: the endpoints are undocumented and use the vendor's own client id, so they may change or be disallowed; hence read-only, at low frequency and silent on failure. Nothing is refreshed or written back, so no sign-in is rotated under the CLI | the owner's ruling of 2026-11-30 |
| 34 | **The connectors speak to Google's APIs through a reviewed OAuth client** (Q32, ruled 2026-11-30, revision (i)): Gmail and Google Calendar over their HTTPS APIs, the preview's client in Google's *Testing* status, calendar and `gmail.send` submitted for verification when MC2's ticket starts, `gmail.readonly` and `gmail.modify` (restricted, with the annual security assessment) when the preview nears the cap, and a question put to Google first on "through a third-party server"; IMAP and SMTP after | **No Google review on the mail road at all** (the owner, 2026-12-01, revision (k)): mail over IMAP and SMTP with an app password; calendar reads from the private ICS address; calendar writes through Folio's own client in the unverified *In production* state, its sensitive calendar scopes submitted only near the cap; Outlook through Microsoft's OAuth later. Q32 is closed as moot, its verify item with it; it would return only if Folio ever asked for a restricted scope. What does **not** fall: one sign-in held by Folio alone for every agent of every account through the one entry; the secret store and its caveat (Q35, row 26); writes behind the card; every call an L2 line | the owner's ruling of 2026-12-01; MC2; §6 Q32 |

## 4. Dependencies (revised in (b))

Two kinds of edge, never mixed. **A hard contract** (solid arrow): the dependent
cannot ship truthfully or safely before the prerequisite. **A preferred
sequence** (dashed arrow): an order this plan proposes for cost or coherence,
which the owner may change without breaking anything. Revision (a) mixed the
two; the review's finding 8 lists the edges that were preferences.

### 4.1 The graph

```mermaid
flowchart LR
  subgraph G["Inherited gates (before 0.5)"]
    I1[I1 first slices: A3 A4 A5 A6 A12]
    I2[I2 UI-DEVIATIONS zero]
    I3[I3 ledger zero: A1 A2 A8 D3]
    I4[I4 thread door A2b-A2e]
    I5[I5 budget A4, B4-B9]
    I6[I6 lane failures D-70..76]
  end
  C1[C1 session identity] --> A3[A3 registry] --> A4[A4 Site = session]
  A4 --> A15[A15 session façade] --> L1
  A15 --> C2 & A9 & S1 & V10
  A1[A1 bt-workbench] --> L1[L1 ledger v2]
  C1 --> L1
  A4 --> L1
  L1 --> L2[L2 log] & L3a[L3a model contract] & L4[L4 floor] & L5[L5 turn finished]
  L1 --> V1[V1 rail] & V4[V4 badge] & V5[V5 notification]
  V1 --> V2[V2 row] & V3[V3 card]
  A2[A2 roles table] --> V5 --> V6[V6 cards grow up]
  D1[D1 tokens] --> V1 & V4 & O1a[O1a panel] & O3a[O3a Recent] & Q3[Q3 quota] & T8[T8 popover]
  D3[D3 encoded overlays] --> D2[D2 product palette]
  D1 --> D2
  D4a[D4a picks] --> O2[O2 pane menu] & O1a
  D5[D5 marks] --> V1
  D2 -.-> V1 & O1a & Q3 & T8
  Q1[Q1 statusLine] --> Q3
  Q2[Q2 Glance's readers, ported] --> Q3
  L1 --> Q3
  GL[Glance's multi-account readers, outside] --> Q2
  Q2 --> Q1 & Q4[Q4 accounts]
  Q3 --> Q5a[Q5a this turn] & Q5b[Q5b resources] & Q6[Q6 follows the tab]
  S2 --> Q5a
  Q4 --> Q6
  O3a --> O3b[O3b file events]
  C2[C2 typed-input admission] --> T9a[T9a comments typed] & V11[V11 reply] & S2[S2 conversation] & T5[T5 acting verbs] & T3b[T3b send, operate]
  C1 --> C2
  C3a[C3a web selection boundary] --> T8 --> T9a & T10[T10 translate] & T11[T11 search]
  A6[A6 fourth entrance] --> T1[T1 tool face]
  A4 --> T1
  L3a --> T1 --> T2[T2 credential] --> T3a[T3a read tiers] --> T4[T4 read verbs] --> T5
  C3a --> T4
  T3a --> T3b --> T5
  T4 --> T9b[T9b full envelope]
  T1 --> T6[T6 registration] --> V9b[V9b grants UI]
  C1 --> S1[S1 recovery] --> O1b[O1b agent levels, resumable Recent]
  L1 --> S1
  L1 --> S2
  L3a -.-> S2
  C1 --> A7a[A7a 0.6 decisions] --> A7b[A7b second-view design] --> V10[V10 floats]
  A9[A9 PTY lifecycle] -.-> V10
  A15 --> S5[S5 services: primitives]
  V10 --> S5
  T5 -->|"the two tool verbs only"| S5
  S5 --> S6[S6 services panel, declared list]
  L1 --> S6
  B1N[B1 note with the page-set lifecycle contract, due 0.5.0] --> B1a[B1a several pages] --> B1
  D1 --> B1a
  B1N -->|"shared contract: owner, lifetime, navigation invalidation (no B1a build edge)"| C3a
  C3[C3 web ownership] --> B1[B1 browser] --> B2[B2 security] --> B3[B3 agent drives a page]
  C3 --> T12[T12 elements]
  T5 --> B3
  L3a -.-> R1[R1 mobile design]
  C1 --> R2[R2 remote protocol design]
  A7a --> R2
  A12[A12 slices] --> A13[A13 composition crate] --> X2[X2 web demo]
  G -.-> D1
  %% revision (h): the owner's three asks of 2026-11-30
  A4 --> C4[C4 web environments] --> B1b[B1b browser multi-instance]
  C4 --> B2
  B1b -.-> B1a
  B1b --> B1
  C1 --> C5[C5 grant door]
  T2 --> C5
  A2 --> V6a[V6a the card]
  C5 --> V6a
  T1 --> C6[C6 namespace and routing]
  T2 --> C6
  C6 --> L2
  C5 --> MC1[MC1 Folio's MCP server] & MC2[MC2 connectors behind it] & B1b & V9b
  C6 --> MC1 & MC2
  V6a --> MC1 & MC2 & B1b
  T6 --> MC1
  T3a --> MC1
  T3b --> MC1
  B1b --> MC1
  L2 --> MC1 & MC2
  C2 -->|"pane_send only"| MC1
  MC1 --> MC2
  V9b --> MC2
  S2 -.->|"V5 consumes S2's model"| V5
```

### 4.2 The same, as a list with the reasons

**Hard contracts.**
- **C1 before A3, A4, L1's public keys, L3a, T1, T2, S1, S2, V10 and R2.** Every
  outward identity and every recovery needs one session identity that a move,
  a replacement and a resume each treat differently (OC §5.1, (b)6; AR §12.1;
  TF review items 1–3). Today `Site` is still `{ tab, seat }`.
- **A15 (the session domain façade) after A3 and A4, before L1, L3a, C2, T1,
  T2, S1, V10 and A9** (revision (f)): every consumer of session lifecycle is
  written once, against the session rather than a view (remote-seam note
  §2.2). T1, T2 and L3b inherit it through L3a; A9 becomes a mechanical
  relocation behind it.
- **A1 before L1** (the ledger v2 is `bt-workbench`'s), **A4 before L1 and T1**
  (the key the ledger and the tools publish is the session, not the seat).
- **L1 before every surface that shows an agent's state** (V1–V5, Q3's "in use",
  S1's observed sessions): one fact, one owner (WB §3.2, §13.2).
- **C2 before T9a, V11, S2's reply, T5, T3b and V10's input line.** Readiness
  before any reply or send (TF review items 2–6; WB §11.7.3).
- **C3a before T8, T10, T11 and T4's web readers; C3 before T12, B1, B2, B3.** Web ownership before
  selection adapters, and before the promotion and **background pages in B3's
  sense** — agent-controlled pages that survive their pane's closure (revision
  (e)); ordinary hidden members of B1a's page set arrive earlier, under B1's
  note (OC's census; SD D-54; AR §5.2). Several pages in today's pane class are
  B1a, below (revision (d)).
- **B1's note, with its page-set lifecycle contract, before B1a and before C3a;
  D1 before B1a; B1a before B1** (revision (d), rewritten in (e) after Codex's
  check of (d), finding 1). B1a changes an owner — `WindowRuntime.web` goes from
  one page per pane to an ordered set (OC census row 130) — so it waits for a
  Codex-reviewed note (CONVENTIONS rule 11): B1's, due at 0.5.0. Today's
  `webhost::WebSeat` is reusable machinery (its own engine, mint, `WebMachine`
  generations, hidden-seat sizing apart from presence, rehost outcomes), **not**
  a many-pages-per-pane owner: the map is keyed by `LeafId`,
  `bt_platform::PageVisual` is `{tab, seat}`, and outcomes, commits, `Gone` and
  focus receipts are routed by pane — choosing another element of a list cannot
  make a late commit, close or focus event name the right page. So the note
  brings forward the necessary part of C3's lifecycle design and settles: a
  stable **live-page identity**, distinct from the pane and view address and
  from the URL and history identity (§3 row 24); ownership of the ordered set
  and the active page; callback, commit and focus routing across switches;
  hidden-page sizing and presence; closing one page versus the pane or the
  window; move, rehost and crash. Agent grants, the promotion and DOM readers
  stay in their later cuts. **C3a consumes the same owner, lifetime and
  navigation-invalidation contract**, not merely a page id's spelling; its
  DOM-result revision checks stay its own. That is a hard shared-contract edge
  from the note to both consumers, and no edge from B1a's build to C3a's — so
  B1a lands in 0.5.1, before C3a (0.5.2). The strip is a new surface dressed at
  birth (D1); B1 promotes the pane with the pages B1a gave it.
- **T1 → T2 → T3a → T4 → T5; T3b before T5; T4 before T9b** (the full envelope
  promises `folio comment`). **T1 before T6** and the release-pinned MCP survey
  before registration (TF review item 7).
- **S1 before O1b**: recovery before its resume entrances.
- **A7a and A7b before V10** (the second view's owners), **A7a before R2**
  (AR §12.2: before the second client).
- **No second process model for background services** (revision (g), the
  owner's ruling of 2026-09-28): **A15 and V10 before S5, S5 and L1 before S6.**
  A service is a `LeafSession` with no bound view, owned by A15 like every
  session; sending it to the background unbinds its view and bringing it
  forward binds one (V10's binding), so S5 adds no process kind, supervisor or
  store of its own. Stopping a service is the session's ordinary close, which
  must end the whole process tree — a Windows Job object, a macOS process group:
  the one new obligation on the PTY layer, checked when A15 lands. S5's two
  tool verbs follow T5's tiers. S6's exit and error notices are L1 facts.
- **Q2's schema before Q3, Q4 and Q6 are built; the port (Q1, Q2) before any
  of them is shown**: the chip shows only what an honest source gives (WB §7),
  and a fixture is not one. **Glance's multi-account support before the port**
  (the owner, 2026-11-30).
- **D1 (the tokens and components a surface actually uses) before that
  surface**; **D3 before the translucent restyle it affects**; **D4a before O2
  and O1a**; **D5 before V1** (the rail wears vendor marks).
- **A12 → A13 → X2**: the web demo links the composition layer.
- **Revision (h): C4 before B1b; A4 before C4.** An environment per profile
  replaces the one environment per process (§3 row 29), which is an owner
  change and waits for C4's reviewed note; D-54's WebView2 generations (A4)
  are what a second environment's controllers are counted by. **Revision (l)
  narrows the A4 edge** (Codex's review of C4, 2026-12-03, finding 9):
  `ControllerSlots` checks a generation it is given and `WebMachine` mints it,
  while the environment's tickets and epochs are separate facts, so C4's
  platform slice — the map, adoption, invalidation and the spare's epoch,
  keyed by profile — may precede A4, with `ControllerSlots` per host and no
  epoch read as a generation; anything that mints or moves a session or
  controller generation still waits for A4.
- **C1, T2 and A2 before C5; C5 before MC1, MC2, B1b and V9b; V6a before
  MC1, MC2 and B1b.** A grant names a caller, so the caller's identity comes
  first; every *always allow* needs its Revoke in the same version (V9b); the
  card is the door's only surface.
- **T1 and T2 before C6; C6 before MC1 and MC2; L2 before MC1 and MC2.** One
  namespace, one route, one log line per call, before any tool is offered.
- **T6, T3a, T3b and B1b before MC1** (registration, the tiers, the browser
  tools); **C2 before MC1's `pane_send` only**, so `pane_send` lands in 0.5.1
  while the rest of MC1 lands in 0.5.0.
- **MC1 and V9b before MC2.** The connectors stand behind MC1's door, and an
  account is added and switched in V9b.
- **Edges turned into preferred sequences by revision (h)**, each with its
  reason in its row: L2 → L1 (L2 is keyed by C1 and C6), T1 → L3a for
  everything but agent state on the wire, V9b → V9a, S2 → V5 (turned round:
  V5 consumes S2's model), B1b → B1a (the page set is built over C4's
  environments), and D1 → T8, D1 → B1a and D1 → Q3 (a surface born before the
  appearance slice wears today's look and is restyled with it, §3 row 32).

**Preferred sequences** (the owner may reorder them).
- **D2's whole-product landing** before the other surfaces is a release policy,
  not a technical dependency (WB §1 dresses a surface at birth).
- **A9 with V10**: co-scheduled by preference; WB §11.7.4's float is one PTY, one
  size, and needs no asynchronous PTY birth or resize.
- **L3a with S2 and R1**: shared schema coordination, not a prerequisite; the
  mobile design project already exists (M-0) and S2 reads transcripts, not
  attention deltas. The consumable contract is required before a real external
  client, not before design.
- **The inherited gates before D1's product work**: the tokens spec may land
  while the gates close; the product palette waits for I2.
- **The version order in §5**: quota before comments, comments before recovery,
  Gemini in 0.5.1 — preferences, not deductions.

## 5. A proposed slicing (revised in (b); re-sliced in (h))

### 5.0 The slicing of revision (h) — the live table

The owner's order of 2026-11-30: **0.5.0** the browser multi-instance, Folio's
MCP server and the connectors behind it, with their contracts; **0.5.1** the
conversation view and Glance's usage; **0.5.2** the selection and comment rows;
the appearance, agent-list and board rows after (§3 rows 30–32). The leaning
of 2026-09-27 stands: design once, implement in small versions. The versions
after 0.5.2 are this plan's proposal; the owner named only their order.
**A surface born before 0.5.3 wears today's look** (§3 row 32), so the edges
from D1 to T8 and to B1a become the later restyle, not a prerequisite.

| version | what a user sees | what the engineering line gets | rows landing (a design row lands as its note) | design notes due here for later rows |
|---|---|---|---|---|
| **0.5.0** | Every browser pane can be a browser of its own: a blank one, or a named profile you signed into; an agent opens its own browser panes in its tab and, on Windows, drives its blank ones with Playwright without touching anyone else's, and the windows it opens itself that way close with its pane; a signed-in profile is driven only through Folio's own browser tools. Agents get one `folio` entry, which Folio registers for Claude Code and Codex: through it they list, open and read panes, raise a card and get your answer, and list the tab's recent files. Behind the same entry, every agent can read your mail (an app password, pasted once) and your calendar (its private ICS address, pasted once), and can create or change an event once you have signed into Google for it; a send, an event written or an invitation reply asks you first; other MCP servers Folio hosts appear there too. A card asks before an agent uses a signed-in profile, another tab or a connected account: Allow · Deny · Always allow. Settings ▸ Agents lists what is always allowed, with Revoke, and the accounts | Session identity and the session façade (C1, A3, A4, and A15 bounded to its thread and domain boundary, without C2's input admission — the ledger's 0.5 rows, Q37 ruled 2026-11-30); the fourth entrance (A6); the tool face's first cut (T1, T2, T3a, T3b, T6); the grant door, the namespace, the untrusted-result envelope and the log (C5, C6, L2); web environments (C4), with the endpoint's live check and a close that ends the whole browser (revision (j)); a TLS socket over the system's TLS, IMAP and SMTP clients, an ICS reader, OAuth for the calendar's writes, and the secret store (revision (k)); an MCP client for hosted servers | C1, A3, A4, A15, A6, T1, T2, T3a, T3b, T6, C4, C5, C6, B1b, MC1, MC2, V6a, V9b, L2, G1 | C2, S2's research and note, L1 and L3a's refresh against MC1, B1's page-set lifecycle note (for B1a and C3a), Q3's form (§6 Q6, Q7) |
| **0.5.1** | A pane toggles to a conversation view of its agent, built from the agent's own transcript; at a wait you reply there and it goes to the agent; a finished turn reads in three lines if that is cheap on the same model; the view shows this turn's model, context and tokens, and the machine's CPU and memory; agents can type into another pane, which shows it | The ledger v2 with its model contract and the recognition floor; typed-input admission; the transcript model; the quota chip, panel and toasts over a fixture of the Glance port's schema, shown once the port lands | L1, L3a, L4, C2, S2, S3b, S4 (built only if cheap on S2's model; else back to awaiting), Q3, Q4, Q5a, Q5b (the machine's half), Q6 | C3a, T10's research |
| **0.5.2** | Select any text and Comment, Translate or Search; comments batched and typed to the agent; several pages in a browser pane, a link opening beside the page in use | The revisioned selection mapping; the web selection boundary; the page set | A5, C3a, T8, T10, T11, T9a, B1a | T4's refresh, C3 |
| **0.5.3** | The new look; the six-item pane menu and the where × what panel; the Recent view, with what agents wrote; the panel's agent levels and resumable Recent | The tokens as a generated palette; encoded overlays; the file-event adapter; the rest of agent recovery | D1, D2, D3, D4a, D5, M2, O2, O1a, O3a, O3b, O1b, S1 | V6b, A7b |
| **0.5.4** | Agents read what you are looking at — the focused file and line, the selection, a page's text; comments carry a `folio comment` link; agents open a file at a line, split, navigate and type; more agents recognised, Gemini CLI among them | The rest of the read verbs; acting verbs; the outward serializer; the remote protocol's design | T4, T9b, L3b, T5, R2, A7a, G2, G3, G4 | S5 |
| **0.5.5** | The browser as its own class, keeping its pages and profiles; an agent driving a page you can watch | Web ownership in full | C3, B1, B2, B4, T12, B3 | — |
| **0.5.6** | The tear-out float, in the window | PTY birth and resize under the session owner | V10, A9, A7b | S6 |
| **0.5.7** | Notifications that appear in Folio, expand and take you there; cards that stay, queue and anchor; reply from a notification; Settings ▸ Agents' detected agents; a pane sent to the background keeps running as a service | The notification object; the no-view session and the process-tree close | V5, V6b, V11, V9a, S5 | — |
| **0.5.8** | Preview beauty and line numbers; the Mac's menu bar; the web demo | `bt-platform`'s first extraction; the composition crate; the Markdown-conveniences note | P1, P2 (the note), M1, A12, A13, X2 | — |

**0.5.0 is the largest**, and it may ship in two at the owner's choice: MC1 and
B1b first, MC2 in a point release, if the connectors' own pieces (a TLS socket,
IMAP, SMTP, an ICS reader) are slower than the rest. No Google review is on that
path any more (revision (k); Q32 closed 2026-12-01). If 0.5.0's scope slips for any reason, MC2 is the
part that moves; identity and the grants are not weakened to keep it (Q37,
ruled 2026-11-30).

**The Glance port (Q1, Q2) is in no numbered slice:** it lands in the first
point release after Glance's multi-account support is done (the owner,
2026-11-30), and with it the chip, the panel and the toasts show.

**0.5.0's acceptance, in the user's terms.** On Windows, two agents in two tabs
each open a blank browser pane and run a Playwright script against it; neither
sees the other's cookies or pages, and both panes stay visible and never take
the focus. Closing either pane ends its whole browser, windows the agent
opened itself included, and its port stops answering; a stale
`DevToolsActivePort` is never reported as an endpoint; with
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` set where Folio starts, Folio's own
panes still have no endpoint (revision (j), spike S-1); a download either script starts in its pane writes no file and opens no downloads bubble (revision (m), spike S-8). On macOS the same two panes are isolated and the agents drive them
through Folio's own browser tools. A named profile opens for an agent only
after the card, never with a debugging endpoint, and the agent drives it
through Folio's own browser tools; *Always allow* is listed in Settings ▸ Agents and Revoke ends
it, calls in flight included. Claude Code and Codex each carry one Folio entry, written without changing
any other value of `.claude.json` (which Claude Code rewrites whole in its own
layout) or any other byte of `config.toml`, and removed by Folio's uninstall;
under both agents `folio mcp` receives the pane's credential (Codex through
the entry's `env_vars`; revision (j), spikes S-4, S-5); switching
Claude Code's or Codex's sign-in changes nothing Folio offers. An agent asks
for today's mail and gets it with the line that says its text is untrusted,
over IMAP from a Gmail account added with an app password and from one other
IMAP provider; it lists this week's events from a pasted ICS address, a
recurring one included; it creates an event through the unverified Google
client after the person's one sign-in (revision (k)). A send or an event
written raises the "needs you" card, and nothing is sent or written without its
answer or an *always allow* for that agent and account. No token is in any file an agent is
pointed at, in any environment, or in any tool's result. Every call is one line
of the action log. Nothing about the rail, the badge or the look changes.

### 5.0.1 Coverage of revision (h): every row, exactly once

| disposition | rows |
|---|---|
| inherited gate, before 0.5 (§2.I); I1 now closes inside 0.5 (§1.1, Q37) | I1, I2, I3, I4, I5, I6, A1, A2, A8, A11 |
| conditional on a measurement ruling | I7, A10 |
| shipped before 0.5 (§1.1) | L5, S3a |
| 0.5.0 | C1, A3, A4, A15, A6, T1, T2, T3a, T3b, T6, C4, C5, C6, B1b, MC1, MC2, V6a, V9b, L2, G1 |
| 0.5.1 | L1, L3a, L4, C2, S2, S3b, S4, Q3, Q4, Q5a, Q5b, Q6 |
| 0.5.2 | A5, C3a, T8, T10, T11, T9a, B1a |
| 0.5.3 | D1, D2, D3, D4a, D5, M2, O2, O1a, O3a, O3b, O1b, S1 |
| 0.5.4 | T4, T9b, L3b, T5, R2, A7a, G2, G3, G4 |
| 0.5.5 | C3, B1, B2, B4, T12, B3 |
| 0.5.6 | V10, A9, A7b |
| 0.5.7 | V5, V6b, V11, V9a, S5 |
| 0.5.8 | P1, P2 (design note only; build unscheduled), M1, A12, A13, X2 |
| with the Glance port, after Glance's multi-account support (§3 row 31) | Q1, Q2 |
| parked by the owner, 2026-11-30 (kept, not deleted) | V1, V2, V3, V4, V8, V14 |
| standing acceptance rule (applies to every version) | A14, D7, D4b, X4 |
| awaiting the owner's scope ruling | V7, V12, V13, G5, K1, O4, L6, T7, P3, D6, X1, X3 |
| ruled, version unassigned: after S5 | S6 |
| deliberately deferred out of 0.5 | O5 |
| in flight outside this repository | R1 |

A7b's design lands at 0.5.3's design column and the row itself in 0.5.6. S1 is
listed once, in 0.5.3, for what 0.4.10 left (§1.1). D3 leaves gate I3 for the
appearance slice by the owner's ruling (§3 row 32); D-65 and D-66's version
cells are the ledger's to realign. Q5b is listed once, in 0.5.1, for its
machine half; its per-session half waits on Q24. C3a is C3's narrow half, one row in
§2.C, so §2's 120 rows take 121 entries here.

### 5.0.2 The slicing of revisions (b)–(g), superseded by (h)

Kept as the record. Where it disagrees with §5.0, §5.0 rules.

The owner's leaning (2026-09-27): design once, implement in small versions;
0.5.0 is the foundations plus the first visible surfaces. This is a proposal.
**Moving quota and the read tools out of the first release departs from WB
§13.6's first-0.5 order and needs the owner's approval (Q1)** — it is a proposed
reslicing, not something the dependencies force. **Approved (revision (d)):**
the owner ruled Q1 on 2026-09-27 — the slices as written, the departure from WB
§13.6, V6's release and the "awaiting" dispositions of §5.1 — and in the same
sentence pulled the browser's several pages forward (B1a, 0.5.1).

**Agent recovery is 0.5 scope** (revision (d)): asked *"agent conversation
recovery is in 0.5, right?"*, the owner confirmed on 2026-09-27 that S1 (agents
come back after a restart, 0.5.4) and S2 (the conversation view, "this turn",
reply from a notification, 0.5.5) are both 0.5. Nothing moved.

**The gate.** 0.5 implementation starts when I1–I6 have closed (§2.I). A gate
moved into 0.5 needs a dated owner ruling (Q23). I7 does not block.

| version | what a user sees | what the engineering line gets | rows landing (a design row lands as its note) | design notes due here for later rows |
|---|---|---|---|---|
| **0.5.0** | The new look on the surfaces it ships; the six-item pane menu and the where × what panel; the Recent view of paths and opens; the Agent rail, rows and detail cards; the badge and its list; notifications that appear, expand and take you there | **The session domain façade (A15), first**; the ledger v2 with its log sink and its model contract; the tokens as a generated palette | A15, D1, D2, D4a, D5, M2, O2, O1a, O3a, L1, L2, L3a, L4, L5, V1, V2, V3, V4, V5, G1 | C2, C3a, V6, O3b's adapter, S1, T10's research, **B1 with B2 and B4** (moved from 0.5.3 in revision (d), so B1a is built to it; revision (e): it carries the page-set lifecycle contract B1a and C3a both consume) |
| **0.5.1** | The quota chip, panel and toasts; Settings ▸ Agents (detected agents, accounts, notices); more agents recognised, Gemini CLI among them; agent facts on pane heads and tabs; notification cards that stay, queue, anchor and take input; Recent shows what agents wrote; **several pages in the web pane, a link opening beside the page in use** | The statusLine lane; the provider table; the Claude-shaped hook reader; the generic lane; the file-event adapter; the web pane's page set | Q1, Q2, Q3, Q4, V9a, V8, V6, O3b, G2, G3, G4, A7a, B1a | the tool face's note refreshed against C1/C2 (T1, T2, L3a), C3 |
| **0.5.2** | Select any text and Comment, Translate or Search; comments batched and typed to the agent | Typed-input admission; the web selection boundary | C3a, C2, T8, T10, T11, T9a, A7b | S2's research and note |
| **0.5.3** | Agents can read what you are looking at through `folio` and MCP; Folio registers itself with them; comments carry a `folio comment` link | The tool endpoint, the tool credential, the read tiers; the outward serializer | L3b, T1, T2, T3a, T4, T6, V9b, T9b, R2 | — (B1's note moved to 0.5.0, revision (d)) |
| **0.5.4** | Agents come back after a restart, vendor by vendor; the panel's agent levels and resumable Recent (0.5 scope, confirmed by the owner on 2026-09-27) | Session recovery on C1 | S1, O1b, S3a (if Q21 puts it in 0.5) | — |
| **0.5.5** | The conversation view; "this turn"; reply from a notification (0.5 scope, confirmed by the owner on 2026-09-27) | The transcript model, extending V5's | S2, S3b, Q5a, V11 | — |
| **0.5.6** | The tear-out float, in the window (§6 Q5(a), 2026-09-27); the zoom float is not in 0.5 (§6 Q5(b)) | PTY birth and resize under the session owner (co-scheduled) | V10, A9 | S5 (the no-view session and the process-tree close, against A15's note; revision (g)) |
| **0.5.7** | The browser as its own class, keeping B1a's pages (Q10 ruled in direction, 2026-09-27); agents that open, split, navigate and type; an agent driving a page you can watch; **a pane sent to the background keeps running as a service and comes back when a pane is bound to it — by the person or by an agent's own verb** (revision (g)) | Web ownership in full; acting verbs; the send and operate-Folio tiers; **the no-view session and the process-tree close** (S5) | C3, B1, B2, B4, T5, T3b, T12, B3, S5 | S6 (UI from the prototype round; placement the owner's call) |
| **0.5.8** | Preview beauty and line numbers; the Mac's menu bar; the web demo | The composition crate; **the Markdown-conveniences design note (P2) — its build is deferred until the note scopes and sizes it** | P1, P2 (the note), M1, A13, X2 | — |

0.5.7 is the largest; it may split into "browser" and "an agent drives it" at the
owner's choice.

**0.5.0's acceptance, in the user's terms** (review finding 6). Only recognised
local agents are listed (a hook credential or an OSC row, L4); a row shows only
evidence-backed facts — state, title, the latest reply — and context, account,
to-do and sub-agent fields are **absent** until their sources exist (Q1, S2);
there are no permission-answer buttons and no reply inputs; focusing a pane
acknowledges without resolving a wait; Failed always notifies; every window
shares one notification identity; the panel's resumable Recent and agent levels
are absent until S1 (0.5.4); the icon catalogue, the optional whole-window
exploration (D6) and the full opening panel stay beyond the subset 0.5.0 uses.
That is a truthful, releasable improvement: launch shells and agents, browse
Recent, see every recognised agent across windows, receive and expand a
notification, jump to the exact pane, and answer in the agent's own terminal.

### 5.1 Coverage of revisions (b)–(g): every row, exactly once (superseded by §5.0.1)

| disposition | rows |
|---|---|
| inherited gate, before 0.5 (§2.I) | I1, I2, I3, I4, I5, I6, C1, A1, A2, A3, A4, A5, A6, A8, A11, A12, D3 |
| conditional on a measurement ruling | I7, A10 |
| 0.5.0 | A15, D1, D2, D4a, D5, M2, O2, O1a, O3a, L1, L2, L3a, L4, L5, V1, V2, V3, V4, V5, G1 |
| 0.5.1 | Q1, Q2, Q3, Q4, V9a, V8, V6, O3b, G2, G3, G4, A7a, B1a |
| 0.5.2 | C3a, C2, T8, T10, T11, T9a, A7b |
| 0.5.3 | L3b, T1, T2, T3a, T4, T6, V9b, T9b, R2 |
| 0.5.4 | S1, O1b, S3a |
| 0.5.5 | S2, S3b, Q5a, V11 |
| 0.5.6 | V10, A9 |
| 0.5.7 | C3, B1, B2, B4, T5, T3b, T12, B3, S5 |
| 0.5.8 | P1, P2 (design note only; build unscheduled), M1, A13, X2 |
| standing acceptance rule (applies to every version) | A14, D7, D4b, X4 |
| awaiting the owner's scope ruling (proposals and asks not scheduled) | V7, V12, V13, G5, K1, O4, L6, S4, T7, P3, Q5b, Q6, D6, X1, X3 |
| ruled, version unassigned: after its prerequisite, the 0.5 second half or 0.6 (revision (g)) | S6 |
| deliberately deferred out of 0.5 | O5 |
| in flight outside this repository | R1 |

C3a is C3's narrow half (one row in §2.C) and lands in 0.5.2; C3 whole lands in 0.5.7.

B1a is B1's first cut (its own row in §2.B, revision (d)) and lands in 0.5.1;
B1, the promotion, lands in 0.5.7 with B2, B3 and B4.

A design row (A7a, A7b, R2, B4) lands as its note in the version shown; B4 is built only as a seam.

### 5.2 What stays out of 0.5, and the minimum 0.5 lays for it

The minimum 0.5 obligation toward remote and mobile (review finding 14; AR
§12.1–§12.3; mem:mobile-app-is-not-a-projection):

- **(a)** stable session/view separation and lifetime — C1, A3, A4;
- **(b)** domain observations plus commands and results, with revision,
  ordering, stale-target and retry semantics — L3a, T1's operation identity;
- **(c)** one authority for seen, answered and interruptions, with explicit
  client presence before a second interactive view — L1, A7a;
- **(d)** a shared conversation and attention identity, and a reply boundary
  another front end can use — S2's model on V5's, C2;
- **(e)** recorded extension points for forwarding and for addressing a remote
  dev server — L4's reserved lane, B4's seam.

A9 and V10 stay separately justified 0.5 work, not prerequisites for 0.6. The
backend transport, reconnection and forwarding stay in 0.6. R2's design may
proceed against (a)–(e) while they are built.

| out of 0.5 | where it goes | what 0.5 lays |
|---|---|---|
| Remote: a backend owns session state and clients are views | 0.6 (owner, 2026-09-18) | (a)–(e) above |
| Agents inside WSL, ssh or tmux | 0.6's forwarding lane | the lane named and reserved; `WIRE_VERSION` versions the grammar, not the transport (WB §11.8) |
| The mobile app's implementation | after the remote protocol exists | R1's design project (already created); L3a; S2's model |
| An OS-window float | 0.6: §6 Q5(a) ruled the in-window float first on 2026-09-27 (WB §12.4 Q2's recommendation) | — |
| The zoom float (PS 35) | an exploration outside 0.5 (§6 Q5(b), 2026-09-27: the coordinator's recommendation, taken under the owner's blanket "as recommended") | V10's in-window float |
| Folio as an ACP client | 0.6/0.7 | the ACP registry's per-agent icons (WB §13.5) |
| An orchestrator, a built-in controller agent, a task board | refused (WB §2); the task board, asked on 2026-11-03, is parked since 2026-11-30 as V14 (§3 row 28) | V6a's card and MC1's `card_ask` |
| VS Code extension compatibility, in-process plugins, dynamic loading | refused (WB §2, §6) | A14's recorded seams |
| Account switching or rotation | refused (WB §4.3, §4.7) | Q4's bookkeeping |
| Tab groups as projects (O5) | deferred, not refused (WB §9) | — |
| Games in the quick terminal | deferred to "0.5+" on 2026-09-07 (mem:roadmap-2026-09-07); unscheduled | — |

## 6. Open questions for the owner (triaged in (b))

Each question is marked **answered by source** (with the citation; nothing to
ask), **owner** (a genuine product decision), **research first** (a fact to
measure before anything is asked), or **release owner** (scheduling).

1. **Ruled (the owner, 2026-09-27: "go with your recommendations throughout").**
   The slices of §5 as written, including the departure from WB §13.6's
   first-0.5 list (quota and read tools later), V6's release and the coverage
   table's "awaiting" dispositions. The same sentence added B1a (Q10).
2. **Owner, on the real surface** (not an architecture blocker). The agent row's
   density: WB §11.3.3 (2026-09-20) ruled one line; the 1:1 port and PS 54 give a
   later two-line baseline. Decided at birth on a real window (WB §1).
3. **Narrow conflict, owner.** The detail card's actions: WB §13.3.5 removed Stop
   and "go there"; PS 16 renamed Go to in the reproduced card without re-ruling
   the policy. Recommendation: keep WB §13.3.5's no-action card unless the owner
   says otherwise. The trigger (250 ms, pin inside the card) is **answered by
   source** (PS 18).
4. **Owner, optional.** A sticky waiting row: its old necessity is gone (§3 row
   20); creation order stays ruled.
5. **Ruled (2026-09-27), in two halves of different standing.** (a) **An
   in-window float first** — WB §12.4 Q2's recommendation, which the owner's
   "go with your recommendations throughout" adopts. (b) **The zoom float (PS 35)
   stays an exploration outside 0.5** — this half was the coordinator's
   recommendation, taken under the owner's blanket "as recommended"; the owner
   did not speak to the zoom float by name, so a later reader may reopen (b)
   without reversing anything the owner said.
6. **Owner, two questions.** (a) The quota control's form: the Q8 dial (the last
   explicit pick, PS 61), the number with a small ring (PS 77, a
   recommendation) or the gauge mark (PS 82, a variant). (b) Whether it follows
   the current tab's account (PS 58, an exploration). Used up = amber, static is
   **answered by source** (PS 78).
7. **Owner, narrowed.** WB §13.3.8 settles toasts and panel text as *left*; the
   prototype's gauges sweep the *used* share (PS 51, 61) and PS 77/78 show used
   numbers. Is the panel's text being re-ruled to *used*, or does only the sweep
   read *used*? The adapter data is normalised once either way.
8. **Partly answered by source.** Roles plus per-surface policies are ruled (OC
   owner ruling 1); TF §5 supplies the fourth entrance's semantics. What remains
   is a focused design review of the concrete policy records for the three new
   states (agent notification, grant request, comment receipt): focus,
   dismissal, queue.
9. **Answered by source.** The Recent view is the files column's third view, per
   tab (WB §4.8, §11.10). PS 14 left it as a switch for want of a ruling it did
   not find; the prototype's record is to be corrected.
10. **Ruled in direction (2026-09-27).** Several pages with a visible strip, and
    a link never replacing a page in use, are the ruling, no longer a
    recommendation (WB §10 Q10; §3 rows 22–24); the owner asked for them early,
    so they arrive first as B1a (0.5.1) in the existing web pane class. B1's
    design proposal, now due at 0.5.0, still scopes history, downloads and
    developer tools against existing code, and page lifetime, profile and close
    semantics (C3); it also carries the page-set lifecycle contract (live-page
    identity, the ordered set and active page, routing, hidden pages, close,
    move, rehost and crash) that B1a builds on and C3a consumes (revision (e)).
11. **Split.** A9: **answered by source** — "0.5 toward 0.6" (SD D-43, D-44);
    choosing its slice is scheduling (0.5.6 proposed), moving it to 0.6 would be
    a change. A10: **owner**, after the measurements (I7).
12. **Answered by source, conditionally.** TD (i)1: 0.4.6; all four move together
    to 0.4.7 only if capacity requires, keeping the pending-lint statement. No
    new decision needed now.
13. **Owner plus research.** Auto-resume default on and "start, never send" are
    **answered by source**. Lazy or immediate resume is the owner's (WB §14.4).
    Whether a vendor mints a new id on resume is a per-vendor fact to measure.
    S1's design specifies restore, pins and session-id migration.
14. **Research first.** The 2026-09-26 ruling already orders format research and
    sample guards. The owner is asked only about reach beyond handed-over
    transcripts (Q22).
15. **Owner.** May an "operate Folio" grant persist per program? TF leaves it
    open; per-pane sends stay non-persistent (not reopened).
16. **Two topics.** (a) **Research first, then owner**: the dictionary's data,
    languages and packaging, contextual extraction, and where the user's own AI
    key is stored — a concrete design first; the owner rules any privacy
    trade-off. (b) **Release owner**: whether each 0.5.x ships its Chinese
    strings or they come in batches.
17. **Owner, framed by role.** Where notifications, toasts, persistent document
    warnings and pane anchors sit are different surfaces (OC (b)3; mem:
    workbench-05-notification-model, 2026-09-21). Ask for one proposal that keeps
    the input line visible, not one position for every kind.
18. **Answered by source.** Claude wears `claude-a` (PS first round,
    2026-09-23); monochrome marks wear the primary ink (PS 81). The pre-ship
    brand review stays.
19. **Mixed.** A13's composition-first direction in 0.5 is **answered by
    source** (mem:dependency-direction-and-split-0921); its slice and X2's
    release are **release owner** (0.5.8 proposed). P3 is a proposal: **owner**,
    scope.
20. **Owner, four separate scope decisions**: V12 (the WIP hint), V13
    (pre-authorised answers — no decision-return path exists, WB §11.1–§11.2, so
    a desire alone cannot schedule it), G5 (models side by side), K1 (the desk
    assistant; its three choices open in mem:desk-assistant-plan; its no-model
    note layer need not wait for S2).
21. **Release owner, after decomposition.** S3a's release (IDX asks for the
    input-line link, 0.4.7 small or 0.5) once its mapping and lifetime work is
    bounded; S3b is separate and goes with S2.

Added in revision (b):

22. **Owner, only if research needs it.** The transcript discovery boundary
    (§3 row 12), and what the conversation view shows for a stale or missing
    transcript.
23. **Owner.** Moving any inherited gate (I1–I6) into 0.5 needs a dated ruling;
    none is proposed.
24. **Research first.** Process attribution for Q5b's per-session CPU and memory
    (no agent process walker exists, WB §13.1).
25. **Engineering proposal, then owner.** The draft-versus-sent batch lifetime:
    agent replacement, a blocked Send, a storage or log failure (TF review items
    2, 4, 8) — in C2's note.
26. **Engineering proposal, then owner.** Notification queue overflow and
    multi-window dismissal identity — in V6's note.
27. **Engineering proposal, then owner.** The second view's scroll, selection,
    IME, query-response and source-pane-close owners (WB §13.3.3) — A7b.
28. **Engineering proposal.** Which of D1's own open token decisions blocks which
    surface.
29. **Owner, with recommendations recorded.** WB §12.4's still-open items: an
    OSC-only row gets a generic mark (recommended), disarmed reply text is kept
    (recommended), minimised or other-desktop windows' rows are listed
    (recommended) — unless a later ruling is cited.
30. **Missing fact.** Was the "one audit per minor version such as 0.5" proposal
    (X3) accepted? Revision (a)'s question about what "minor" means is withdrawn:
    the source says 0.5, not each 0.5.x.

Added in revision (c):

31. **Owner, when S2's and A7b's designs propose it.** Which C2 mode the
    conversation view's reply and the float's input line use. WB §13.3.1 rules
    the notification reply paste-only; the prototype's tear-out float sends its
    line with Enter (PS 28b, an exploration). Recommendation recorded: none.
    **Ruled 2026-09-27** (revision (f)): the reply follows its view: the conversation view sends to the agent; a terminal view sends keystrokes as typed, Enter included; no paste-without-Enter mode.

Added in revision (h) — six questions, each with a recommendation. The task
board's parking, the appearance move, the quota's port from Glance and the
sign-in reversal are the owner's own rulings of 2026-11-30 and are not asked again. Q21 is answered by
the 0.4.7 and 0.4.8 releases (§1.1); Q6 and Q7 stand, for Q3's build in 0.5.1.
All six were ruled on 2026-11-30, after Codex's review (revision (i), §10):
Q33, Q36 and Q37 as recommended, Q32 with a fact to verify first, Q34 and Q35
as the review changed them. On 2026-12-01 the owner's ruling on how the
connectors connect closed Q32 as moot (revision (k)).

32. **Closed 2026-12-01: Folio does not use the Gmail API; see MC2.** Not
    answered but made moot by the owner's ruling of 2026-12-01 (revision (k)):
    mail goes over IMAP and SMTP with an app password, a calendar is read from
    its private ICS address, and only calendar writes use Folio's own OAuth
    client, in Google's unverified *In production* state, whose calendar scopes
    are sensitive and whose verification is submitted when the preview
    approaches the cap. No restricted scope is asked, so no restricted-scope
    verification and no security assessment apply, and the verify item below
    ("through a third-party server") goes with the question; it would return
    only if Folio ever asked for a restricted scope. **What Google's pages say,
    read again on 2026-12-01:** *Testing* status: up to 100 listed test users,
    and an authorization that expires seven days after consent unless only
    name, e-mail and profile are asked (*Manage App Audience*; *Using OAuth 2.0*,
    "Refresh token expiration",
    <https://developers.google.com/identity/protocols/oauth2>). The unverified
    *In production* state: 100 new users in total, after the unverified-app
    screen, a cap that "applies over the entire lifetime of the project, and it
    cannot be reset or changed" (*Manage App Audience*; the FAQ). Neither page
    gives a production refresh token a fixed expiry; *Using OAuth 2.0* lists
    what still ends one: a revoke, six months unused, more than 100 live tokens
    per account and client, a password change for a token with Gmail scopes, a
    Workspace administrator restricting the service. Calendar: "Examples of
    sensitive scopes include reading events stored in Google Calendar"
    (sensitive-scope verification,
    <https://developers.google.com/identity/protocols/oauth2/production-readiness/sensitive-scope-verification>);
    neither the Calendar API's scopes page
    (<https://developers.google.com/workspace/calendar/api/auth>) nor any other
    page read lists each Calendar scope's class, so the class is read in
    Google's console when the scopes are added. A sensitive verification takes
    about ten business days (the FAQ; the sensitive-scope page says "up to 10
    days") and asks no security assessment; the restricted-scope page asks one
    at least every twelve months, and the Gmail API's scopes page marks
    `gmail.readonly`, `gmail.modify` and `https://mail.google.com/` restricted
    and `gmail.send` sensitive. App passwords (Google Account Help,
    <https://support.google.com/accounts/answer/185833>): they need 2-Step
    Verification; the option may be missing on a work, school or other
    organisation's account, with Advanced Protection, or when 2-Step
    Verification uses security keys only; every app password is revoked when
    the account's password changes; Google calls them "not recommended". Gmail
    keeps IMAP always on (<https://support.google.com/mail/answer/7126229>). The
    secret ICS address is found under the calendar's *Integrate calendar*
    settings and can be reset (<https://support.google.com/calendar/answer/37648>).
    Outlook.com has refused Basic authentication since 2024-09-16
    (<https://support.microsoft.com/en-us/topic/c5d65390-9676-4763-b41f-d7986499a90d>).

    The question as it was asked and ruled on 2026-11-30, kept as history:

    **Owner: Google's review of the mail scopes.** Reading Gmail is one of the
    scopes Google calls *restricted*: an app that asks for it is shown as
    unverified, is capped at a small number of users, and leaves that state
    only after a yearly third-party security assessment; calendar scopes need
    Google's review without the assessment. The exact rules and costs are
    checked against Google's current pages before MC2's ticket. Options:
    (a) Folio's own client, unverified during the preview, with the warning
    screen and the cap; (b) each person brings an OAuth client of their own
    (one setup, guided by a card); (c) mail over IMAP and SMTP with an app
    password, which needs a TLS socket Folio does not have yet.
    **Recommendation: (a) for the preview**, calendar submitted for review now,
    and the assessment decided when the preview outgrows the cap.
    **Ruled 2026-11-30** (the owner, after Codex's review: as recommended, with
    the review's verify item) — the preview runs Folio's own OAuth client in
    Google's *Testing* publishing status: up to 100 listed test users, refresh
    tokens that expire seven days after consent, and a warning screen for the
    testers (the unverified *In production* state would instead cap the project
    at 100 new users in all, for its lifetime). Calendar and `gmail.send` are
    *sensitive* scopes (Google's review, about ten business days) and are
    submitted for verification when MC2's connector ticket starts; calendar's
    verification does not approve Gmail. `gmail.readonly` and `gmail.modify` are
    *restricted* (a verification of about six weeks, plus a security assessment
    at least every twelve months for an app with "the ability to access data
    from or through a third-party server") and are submitted when the preview
    approaches the cap. **Verify first, before anyone claims the assessment does
    not apply:** Folio hands a mail's text to an agent whose model runs on its
    vendor's servers, and whether Google counts that as access "through a
    third-party server" is asked of Google; keeping the tokens on the machine
    proves nothing by itself. Google's pages, read 2026-11-30: *Manage App
    Audience* (<https://support.google.com/cloud/answer/15549945>), the Gmail
    API's scopes (<https://developers.google.com/workspace/gmail/api/auth/scopes>),
    restricted-scope verification
    (<https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification>)
    and the verification FAQ (<https://support.google.com/cloud/answer/13463817>).
    The question goes into MC2's open decisions. (It left them on 2026-12-01,
    with the ruling above.)
33. **Owner: macOS's browser in 0.5.0.** WKWebView has no debugging protocol
    Playwright can attach to. **Recommendation:** on macOS, each profile gets
    its own data store and agents drive the pane through MC1's own browser
    tools (navigate, read, click, type, screenshot); a Playwright skill keeps
    launching its own browser there, now told by Folio to use an isolated
    profile folder. Folio does not ship or launch a Chromium of its own.
    **Ruled 2026-11-30** (the owner, after Codex's review: as recommended) — on
    macOS each browser profile is its own `WKWebsiteDataStore` (a persistent
    store made for an identifier, available from macOS 14; a blank profile's is
    non-persistent — superseded by revision (j): a Blank profile's store is an
    identifier store with a fresh UUID, removed at pane close, spike S-3;
    marked in revision (l)), agents drive the panes through MC1's own browser tools
    (read, click, fill and the rest of the browser note's §5), and Folio ships
    and launches no Chromium. An agent that needs Playwright on macOS uses
    Playwright's own browser, which Folio's hosted Playwright MCP server (MC2's
    second layer) starts per agent, isolated in a profile folder of that
    agent's own. Stated so nobody reads more into it: this does **not** attach
    Playwright to Folio's WKWebView panes and does **not** redirect an arbitrary
    Playwright script the agent runs by itself; Safari's WebDriver is not a
    route either (one attached session at a time, driving Safari's own
    windows). Verified at the ticket: the pinned Playwright MCP release's
    profile and browser options, its browser installation and its shutdown.
34. **Owner: which browser panes open a debugging endpoint.** The endpoint is
    a full-control door to that pane's browser, with no password, reachable by
    any program on the machine while it is open. **Recommendation:** only
    panes an agent opened through MC1 or `folio browser open`, and only while
    the pane lives; never the preview's environment or a pane the person opened
    for themselves; a signed-in profile only after C5's card, with the endpoint
    named on the card.
    **Ruled 2026-11-30** (the owner, after Codex's review: as changed by the
    review) — a raw debugging (CDP) endpoint opens **only for a pane on a Blank
    profile** (temporary, signed into nothing) **that an agent itself opened**,
    only while that pane lives, on the loopback address only, and its port is
    told only to the agent that opened the pane. **A signed-in (named) profile
    gets no raw endpoint in 0.5.0**: an agent drives it only through Folio's own
    browser tools (MC1), which pass C5's door. The reasons: the DevTools
    protocol has no authentication; loopback limits who can reach the port over
    the network, not which local program connects; a card authorises one agent,
    not the other local processes that could connect; and a named profile's
    environment is shared by its sibling panes, which an endpoint would expose
    too. So the "full control" card is not needed for an endpoint in 0.5.0; its
    wording stays in the browser note as the design for a later opt-in, marked
    so. Verified at the ticket, against Microsoft's WebView2 debugging
    documentation and the shipped runtime: port 0 and its discovery through
    `DevToolsActivePort`, the loopback binding, and the endpoint's shutdown with
    its pane.
35. **Owner: how far *Always allow* reaches.** **Recommendation:** it is
    recorded per agent program (Claude Code, Codex) and per resource (a
    profile, an account, a Folio tier) until revoked, not per session; the
    master switch *Signed-in profiles are always allowed* is off by default;
    mail and calendar writes may be always-allowed per agent and account, as
    the owner ruled; **posting, replying or liking on a social site is never
    always-allowed** and asks every time (the owner's ruling of 2026-11-03:
    the risk is to the account and the pace is the person's).
    **Ruled 2026-11-30** (the owner, after Codex's review: the matrix as
    recommended, with the review's additions) — the matrix stands: *Always
    allow* per agent program × resource until revoked; the master switch off by
    default; mail and calendar writes always-allowable per agent × account;
    posts, replies and likes on a social site never always-allowed. Added:
    (1) a grant's key is the agent program, its canonical configuration root, a
    stable resource id and the operation class; (2) the account and the payload
    a card shows are frozen when it is shown and checked again when the call
    runs; (3) the social-site rule holds on every route — Folio's own tools, a
    hosted server's tools, the browser tools — and neither the master switch
    nor a grant on a hosted server lifts it; a hosted server's `readOnlyHint` is
    that server's claim, not a fact, and moves no tool out of *write* until the
    person has marked the server trusted; (4) revoking a grant ends the access
    already in flight under it. The token caveat, stated plainly in the MCP
    note and in any text a person reads: DPAPI and the Keychain protect a token
    per OS user, so a process of the same user — an agent's included — could in
    principle read what Folio can read. Folio's broker keeps tokens out of the
    agents' configuration and prompts; it is not an OS boundary, and absolute
    isolation would need one.
36. **Owner: which configurations Folio's entry goes into.** A person may run
    Claude Code or Codex under several configuration folders, one per account
    (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`; the hooks already learn which, from the
    hook's own environment, `crates/bt-app/src/attention_wire.rs:29`–`31`).
    **Recommendation:** switching Folio on for an agent writes the entry into
    the configuration the account's environment names (as the hooks do today);
    the first time a hook reports another configuration folder, a card offers
    to add the entry there too; Folio never searches the disk for them.
    **Ruled 2026-11-30** (the owner, after Codex's review: as recommended, with
    the vendors' facts) — Folio writes its entry in the **user scope only**, in
    the configuration folder the pane's effective launch environment names (a
    wrapper's overrides included). For Claude Code that is the top-level
    `mcpServers` of `~/.claude.json`, or of `.claude.json` in the folder
    `CLAUDE_CONFIG_DIR` names when it is set — **not** `settings.json`; for
    Codex, `config.toml` in the folder `CODEX_HOME` names (by default
    `~/.codex`). The project scopes are the person's and are not written:
    Claude Code's shared `.mcp.json` and its private project entries inside
    `.claude.json`, and a trusted project's `.codex/config.toml`. When a hook
    first reports a configuration root Folio has not written, a card offers the
    entry there. A project-scope entry that shadows Folio's is reported, never
    overwritten. Folio never searches the disk. Pinned at T6's ticket, per
    vendor release: the paths, whether the environment reaches a stdio server,
    and when an added entry is read.
37. **Owner: the foundations inside 0.5.0.** The ledger moved D-1, D-9, D-12,
    D-17 and D-54 into 0.5 on 2026-10-08 (§1.1), so gate I1 closes inside 0.5,
    which Q23 asked a dated ruling for. And an MCP tool that names a pane is an
    outward identity, so C1, A3, A4 and A15 land in 0.5.0 under MC1 (§4.2's
    first bullet). **Recommendation: confirm both**, and let `pane_send` wait
    for C2 in 0.5.1 so 0.5.0 does not also carry typed-input admission.
    **Ruled 2026-11-30** (the owner, after Codex's review: as recommended) —
    I1's rows are 0.5 work (the dated ruling Q23 asked for). C1, A3, A4 and a
    **bounded A15** land in 0.5.0: A15's existing thread and domain boundary,
    not C2's typed-input admission, which comes with C2 and `pane_send` in
    0.5.1. The untrusted-result envelope ships in 0.5.0 with C6, because the
    connectors' results need it. If 0.5.0's scope slips, MC2 is deferred to a
    point release (§5.0 allows it) rather than identity or the grants being
    weakened. Verified locally at the tickets, since no vendor document settles
    them: a move keeps the session's identity; a replacement invalidates its
    capabilities; a card still pending cannot authorise a replacement session;
    an agent's exit ends its run's access even when its shell lives on.

## 7. What this plan does not decide

**Dates.** It gives sizes and order only; the release cadence is the owner's. It
also does not decide any surface's look (WB §1: decided at birth, on a real
window), nor move any fact's owner (each such ticket carries its own
Codex-reviewed note).

## 8. This note's own architecture impact

(a) Facts touched: none — a document. (b) Doors: none. (c) Debt: none added or
repaid; it cites D-1, D-6, D-8, D-9, D-12, D-15, D-16, D-17, D-41, D-43, D-44,
D-48, D-49, D-51, D-54, D-55, D-56, D-57, D-65, D-66, D-78…D-83 by their current
versions. (c′) None. (d) No. Revision (h) adds citations of D-6, D-35, D-36,
D-39, D-40, D-49, D-70, D-76 and D-78 as the ledger has them on main at
`290bdd9b5` (§1.1); it repays and opens nothing.

## 9. Source coverage (added in (b))

Each source, the rows drawn from it, and what was read and **not** adopted, with
the reason. A row count alone does not show completeness; this table is the
reviewable manifest (review finding 15). Coordinator records outside the
repository are named by file, never by location.

| source (locator) | rows drawn from it | read, not adopted — and why |
|---|---|---|
| WB, revisions 1–5 (§11–§14 rule) | A7a, A7b, A14, L1, L2, L3a, L4, L5, L6, V1–V7, V10, V11, V13, Q1, Q3, Q4, O1a, O1b, O3a, O3b, S1, S4, T1, T3a, T4, T5, B3, D5, D7, G3, §3 rows 3, 10–15, 20 | revision 1's Allow/Deny, ask strip and row `⌄` (superseded in its own §11); the context ring leaving the row (§11.9, superseded by §12.3) |
| OC, §5, §6, (b)3, (b)6, (b)8, owner rulings 2026-09-25 | A1, A2, A3, A4, C1, C3, V5, V6, §6 Q8 | census-6 and census-7 (0.4.6 tickets inside gate I3, not 0.5 increments) |
| SD, header, "The versions", rows D-1…D-83 | I1, I3, I5, I6, I7, A3–A6, A8–A12, A5, D3 | rows at 0.4.5/0.4.6 not named above: gate I3's closure covers them; none is a 0.5 increment |
| AR §12.1–§12.3 | C1, L3a, L3b, T1, A7a, §5.2 (a)–(e) | — |
| TD (i)1, §11 | I4, I5, A11 | the lint's internal mechanics (0.4.6) |
| WTB §R-F, §C-8, §4, open-rows table | I5, I7, A9, A10 | — |
| SURVEY (`docs/plans/agents/agent-survey-2026-09-20.md`) and its replacement `agent-coverage-survey-2026-09-22.md` (the coordinator's records until 2026-12-03, when it landed as SURVEY and the 2026-09-20 file left the repo; the whole file: fifteen vendors — adoption, permission hooks, turn-end hooks, screen text and notification protocols, each with a source and a date) | G1–G4, WB §13.5 rows | an upstream allowlist PR now (owner 2026-09-23: "once we have a few hundred stars") |
| `docs/plans/remote/research-2026-09-10.md` | R2 (starting point only) | its version framing (remote was then 0.4) |
| `CHANGELOG.md` *Unreleased* | — | 0.4.6 updater pieces, the ownership census and three fixes: not 0.5 |
| `docs/plans/release/plan.md`, `docs/handoff/HANDOFF-2026-08-21.md` | — | the 0.1 release gates; handoff text last updated 2026-09-15 |
| IDX (`tickets-044/00-INDEX.md`) | I2, D1 (D05-1), R1 (M-0), S3a, D1's Apple palette | 0.4.6 small tickets (spare replenishment, font lists, D2-2c, swash issue), ticket 71's CJK autolink (owner: left as is) |
| PS (`proto/STATUS.md`), rounds 1–26 and the states-and-glyphs rules | V1–V3, V8, V9a, V10, Q3, Q6, O1a, O1b, O2, O3a, T8–T12, P1, D1, D4a, D4b, D5, M2, §3 rows 1, 3, 4, 6–8, 14–20 | pixel values (the plan cites rulings, not measurements); the style-full and "always light" drafts are D6 (an exploration) |
| TF (`design-agent-tool-face-2026-09-24.md`, 2026-09-24: §§1–6, the folded Codex review, and the owner's rulings, which rule over §§1–6) | C1, C2, T1–T3b, T6, T9a, T9b, V9b, §3 rows 2, 9, 17 | Q3 "no persistent per-pane grants" is kept, not reopened |
| D05-1 and M-0 briefs (`tickets-046`) | D1, R1 | — |
| The Codex review of this plan (`tickets-046/P05-0-review-codex-2026-09-27.md`) | revision (b) throughout (§10) | — |
| The owner's rulings of 2026-09-27 (one sentence, recorded in the revision (d) brief, `tickets-046/P05-0d-plan-revision-d.md`, the coordinator's records) | Q1, Q5, Q10 (ruled), B1a, the S1/S2 confirmation, §3 rows 22, 23 | — |
| `docs/plans/web-preview/plan.md` §0; DESIGN §7.7 ①, §7.9 ②③⑦, §13.38 row ⑳ (read for revision (d)) | §3 rows 22, 23; B1a's size | the preview switcher as history and the pin as bookmark (2026-08-19): not touched by the 2026-09-27 rulings; B1's note scopes history |
| The owner's ruling of 2026-09-28 in conversation (background services, on the coordinator's proposal; recorded in the revision (g) brief, `tickets-046/P05-services-row.md`, the coordinator's records), with the remote-seam note's §4.2 and §7 Q3, Q12 (commit 7fd826f9) | S5, S6, §3 row 25, §4.2's no-second-process-model bullet | boot-time start, daemon management, dependencies between services, restart policies beyond one toggle and readiness matchers (out of scope by the ruling; S6 says so) |
| Code read for B1a's size and prerequisite: `webhost::{WebSeat, WebMachine}`, `WindowRuntime.web` (OC census row 130), `bt-platform`'s `NewWindowRequested` handler and WebKit `createWebViewWithConfiguration:` | B1a; §4.2's B1a bullet | — |
| Codex's scoped check of (d) (`tickets-046/P05-0d-review-codex-2026-09-27.md`, the coordinator's records), with its code trace (`bt_platform::PageVisual`, `apply_web_outcomes`' routing by pane, the census row's call sites, `webnav::Origin`) and DESIGN §7.9 ①⑧, §7.12 | revision (e): B1a, C3a, B1, §4.1, §4.2, §3 rows 23, 24, §6 Q10 | finding 7 (the D-41 version cell): the ledger's, changed on main by the coordinator, not in this plan |
| The owner's words and rulings of 2026-11-30, relayed by the coordinator (the revision (h) brief and five follow-ups in the coordinator's records: the asks, the shape of MC2, the shipped-rows check, the appearance and quota rulings, Q7's withdrawal, the sign-in reversal and the wait for Glance's multi-account support) | header (h), B1b, MC1, MC2, Q1–Q6, C4–C6, V6a, V14, §3 rows 26–33, §5.0, §6 Q32–Q37 | the brief's "inject third-party servers into each agent's configuration": withdrawn by the owner the same day (§3 row 26) |
| mem:browser-05-multi-instance-1103, mem:workbench-05-task-board-1103 (2026-11-03, with their same-day additions) | B1b, C4, C5, V6a, V14, V4 and V8's parking notes, Q35 | the "main agent" (总管) as a preset profile and a sidebar place: not asked again on 2026-11-30, left with V14 |
| `CHANGELOG.md` (0.1.0–0.4.10) and `docs/plans/structural-debt.md` on main at `290bdd9b5` | §1.1 (S1, S3a, L5, V5, §3 row 25, the gates) | 0.4.10's other additions (video gestures, start at sign-in, the quit card, the release key): not 0.5 rows |
| Code read for revision (h): `bt-platform`'s `webview.rs` (the environment slot, its options, its one creation call), `macos_webview.rs` (the data store), `http.rs`, `launch_pipe.rs`, `attention_pipe.rs`; `bt-app`'s `webhost.rs` (the folder), `attention_wire.rs`, `attention_hooks.rs` (the splice, the self-check, `Config::land`), `attention_codex.rs` (`toml_edit`), `uninstall.rs` (the marks), `cli.rs` (the attention verb) | C4, B1b, MC1, MC2, T6, Q36 | — |
| Glance's AI module, read on 2026-11-30 at its commit `22b856c` (the owner's other program: `src/ai/mod.rs`, `claude.rs`, `codex.rs`, `kimi.rs`, `qwen.rs`, `minimax.rs`, `providers.rs`, `keys.rs`, `statusline.rs`, `watch.rs`, `sqlite.rs`; its `licenses/`) | Q1–Q6; §3 rows 31, 33 | its multi-account support, not yet written: Q2 waits on it |
| Vendor documentation read on 2026-11-30 (Claude Code's MCP page, Codex's MCP and configuration pages, the MCP transports specification, Playwright's WebView2 and `connectOverCDP` pages, the Playwright MCP README, WebView2's user-data-folder, profile and browser-flag pages, Chrome's 2025 note on the debugging port) | the two design notes | Apple's WebKit pages did not load; the macOS data-store facts are marked to verify in the notes |
| Codex's review of Q32–Q37 (`trace/tickets-05/reviews/CODEX-REVIEW-Q32-Q37-2026-11-30.md`, the coordinator's records), with the owner's instruction of 2026-11-30 to go as recommended if the review found them fine | revision (i): §6 Q32–Q37; B1b, C4, C5, C6, A15, MC1, MC2, T6, V6a, V9b; §3 row 26; §5.0; the two design notes | the review's remark that device-only processing can avoid the restricted-scope assessment: not relied on, because Folio hands mail to agents whose models run elsewhere (Q32's verify item) |
| Google's pages read on 2026-11-30: *Manage App Audience*, the Gmail API's scopes, restricted-scope verification, the verification FAQ (addresses in §6 Q32) | §6 Q32; MC2's open decisions | none of them says whether handing data to an agent's cloud model is access "through a third-party server": asked of Google before the assessment is planned — made moot on 2026-12-01, since Folio asks no restricted scope (revision (k)) |
| The owner's ruling of 2026-12-01, relayed by the coordinator (the revision (k) brief, the coordinator's records): mail over IMAP and SMTP with an app password, calendar reads from the ICS address, calendar writes through the unverified *In production* client, Outlook through Microsoft's OAuth later, Q32 closed | header (k); MC2; V9b; §3 row 34; §5.0; §6 Q32; the MCP note §1, §6.1, §8, §11, §12 | — |
| Pages read on 2026-12-01: Google's *Manage App Audience*, the verification FAQ, *Using OAuth 2.0* (refresh token expiration), sensitive-scope and restricted-scope verification, the Calendar API's and Gmail API's scopes, the app-passwords help page, Gmail's IMAP help page, Calendar's secret-address help page; Microsoft's note on Basic authentication for Outlook.com (addresses in §6 Q32) | §6 Q32; MC2 (acceptance, open decisions); the MCP note §6.1 | the ruling's "tokens that do not expire" in the unverified state: no page says so; written as "no fixed expiry", with the listed ends. The ruling's "two calendar scopes are sensitive": no page lists each Calendar scope's class; Google's own example (reading events) is sensitive, and the class is read in the console at the ticket. The ruling's "Workspace accounts whose administrator disables app passwords": the page says the option may be missing on a work, school or organisation's account, without naming the administrator. Microsoft's app-registration terms (no user cap, publisher verification): not read, since that road is a later release |
| The spikes' evidence note (`trace/tickets-05/spikes/SPIKES-2026-12-01.md`, the coordinator's records, 2026-11-30/12-01): S-1 WebView2's DevTools endpoint and S-2 Playwright `connectOverCDP` (on the build box, WebView2 runtime 158.0.4370.45, Playwright 1.65.1), S-3 macOS `WKWebsiteDataStore` identifiers (macOS 26.6.2, SDK 26.5), S-4 Claude Code 2.1.332's and S-5 codex-cli 0.166.0's MCP registration (throwaway configuration folders) | revision (j): B1b, C4, C5, MC1, T6; §5.0; the browser note §2–§4, §7–§11; the MCP note §2, §7, §9, §11, §12 | the note's first route for the agent's extra windows, Folio holding its own CDP session and closing every target that is not its pane: untested, and it would take from the agent the windows Playwright's own calls open — the agent's own disposable browser is recommended instead; keeping agents from making top-level targets at all: the same reason; the note's reading that a Blank profile on macOS is a non-persistent store: kept as an identifier store removed at pane close, since isolation was measured between identifier stores and not between two non-persistent ones |
| Documentation the spikes read on 2026-11-30: Microsoft's WebView2 WebDriver page, the `CreateCoreWebView2EnvironmentWithOptions` and `ICoreWebView2EnvironmentOptions` references, `add_BrowserProcessExited` and its sample, the user-data-folder page; Playwright's `connectOverCDP`, WebView2 and `Browser.close` pages; the macOS 26.5 SDK's `WKWebsiteDataStore.h`; Claude Code's directory and MCP pages; Codex's MCP and configuration-reference pages | the same cells as the row above | Claude Code's scope and precedence wording and parts of Codex's reference came from summaries of truncated pages: re-read at T6's ticket; no WebView2 page mentions port 0 or `DevToolsActivePort`, so those rest on the measurement alone |
| Spike S-8's evidence note (`trace/tickets-05/spikes/SPIKE-S8-DOWNLOADS-2026-12-03.md`, the coordinator's records, 2026-12-03): WebView2's download control against a CDP client (WebView2 runtime 158.0.4370.45, Playwright 1.65.1, a loopback test site), and the coordinator's ruling the same day (rule A) | revision (m): C4, C5, B1b; §5.0's acceptance; the browser note §3, §7–§11 | the note's rule B (downloads into the per-pane folder where the client leaves the behaviour alone) and its untested option C (a filtering proxy refusing `*.setDownloadBehavior`): not adopted for 0.5.0; B kept open as a later rule |
| mem:ui-agent-workbench-scope | B1, B2, O4, O5, P1, Q5a, Q5b, S1, S2, S3a, D4b, G5, V8, §1.5 | the herdr/Orca notes (unverified references); the "Agent group by company" sketch (withdrawn by the coordinator 2026-09-20) |
| mem:workbench-05-notification-model | V5, V6, V10, V11 | "every notification appears" vs "the foreground one does not" — the owner's version was taken (WB §12.1) |
| mem:workbench-05-where-what-panel | O1a, O1b, S1 | the two-word filter's visibility (a rough edge, WB §14.6) |
| mem:workbench-05-tab-scope-and-handoff | T3a, T3b, T5, T8–T12, B2, O3a | — |
| mem:attention-bottleneck-idea | V12, V13, S4, L6 | the kanban's bulk approve (refused, WB §2) |
| mem:agent-coverage-systematic | G1–G4, D5 | a permission email to Anthropic (owner: not sent) |
| mem:desk-assistant-plan | K1 | — |
| mem:mobile-app-is-not-a-projection | R1, L3a, §5.2 (d) | desktop touch gestures (handed to the OS, not a 0.5 row) |
| mem:velaterm-reference | S2 (its origin), Q5a | Plan/Execute sub-sessions and the vkb knowledge base (an orchestrator; refused, WB §2); Tauri/tmux |
| mem:oxide-borrowable-ideas | T4, T7, L3a's event-subscription question | line-level blame (too heavy for a terminal; only its session-log layer, which L2 is); no-auth fixed port, full trust, VS Code host, tmux (refused) |
| mem:dinotty-reference | L3a, B4, §5.2 | the JS plugin system and web UI (refused) |
| mem:ui-05-design-pick-0926 | D1, R1 | — |
| mem:ui-design-05-approach-0922 | D1, D2, D6, P2, S3b, §1.2 | the offscreen screenshot tool (`shot_tests.rs`) is a verification tool for 0.5's pixel acceptance, not an increment; its ticket belongs to the engineering line — flagged to the coordinator |
| mem:preview-line-numbers-deferred | P1, B1 | — |
| mem:product-philosophy-extensibility | A14, X4 | VS Code compatibility and in-process plugins (refused) |
| mem:roadmap-044-and-updater | — | the updater and its trial rules are 0.4.6 |
| mem:publicity-plan | X4 | README, Discussions, the Rust-community post (not 0.5 increments) |
| mem:quota-strip-probe | Q1, Q2, Q4 | account switching and rotation (refused by the owner) |
| mem:issue-4-is-three-asks | — | all three asks were 0.4.4 |
| mem:architecture-review-0921 | C1, A3, A7a (the three 0.6 decisions) | — |
| mem:agent-readable-codebase-principle | — | a working principle (measure a ticket's must-read set), not an increment; it governs the tickets |
| mem:rulings-evolve | §0 "later wins", §3 | — |
| mem:roadmap-2026-09-15, mem:bt-app-split-freshness-0918, mem:dependency-direction-and-split-0921, mem:pace-and-split-priority-0921, mem:pane-zoom-design-0923, mem:chevron-menu-ruling, mem:roadmap-2026-09-07 (read beyond the brief's list because the named notes point to them) | P3, A13, X2, X3, M1, O2, §5.2's games row | — |

## 10. Revision (b), after the Codex review (2026-09-27)

Review: `tickets-046/P05-0-review-codex-2026-09-27.md` (the coordinator's
records), against `55853088`; verdict *adopt with changes*; 15 findings (5 High,
9 Medium, 1 Low). Every finding is adopted; no source contradicted one. Each
line: finding → what changed.

1. **High, session identity.** Adopted. New contract **C1** (§2.C): session id,
   incarnation, view address and vendor resume id as four things, with move,
   replacement and resume semantics. A3, A4, L1, T1 depend on it; L1 depends on
   A4 as a hard edge; S1 and S2 carry it. §3 row 13 records the supersession of
   WB §13.2's key. Source: OC §5.1, (b)6; AR §12.1; TF review items 1–3.
2. **High, typed-input admission.** Adopted. New contract **C2**; T9 split into
   **T9a** (typed, no pull promise) and **T9b** (the full envelope, after T4);
   V11, S2's reply, T5, T3b and V10 depend on C2; T6 records registration without
   allow rules, T9b the absolute quoted path (§3 row 17); T5 regains stale-write
   refusal. Source: TF review items 2–6 and owner rulings; WB §11.7, §12.4.7;
   AR §12.3.
3. **High, browser ownership.** Adopted. New contract **C3**, with its narrow half
   **C3a** for T8/T10/T11 over today's browser; B1, B2, B3, T12 depend on C3;
   B1's row says O1 is not its architecture. Source: OC census and (b)3; SD D-54;
   AR §5.2, §5.3 row 21; `webhost::WebSeat`.
4. **High, inherited gates.** Adopted. New §2.I with **I1–I7**, each with a named
   closure, covering the 0.4.7 first slices, UI-DEVIATIONS, the ledger's other
   rows, TD A2b–A2e, WTB engineering A4 and B4–B9, and D-70…D-76; revision (a)'s
   fallback is withdrawn (§1; Q23). I7 reports the D-41 inconsistency between SD
   and WTB instead of resolving it. Source: SD "The versions"; IDX; TD (i)1, §11;
   WTB §R-F, §C-8.
5. **High, vanished obligations.** Adopted. §5.1 maps every id exactly once
   (version, gate, standing rule, awaiting ruling, deferred, in flight). V6 gets
   0.5.1 with its own migration scope; V9, T3, O1 and S3 are split (V9a/V9b,
   T3a/T3b, O1a/O1b, S3a/S3b), as are L3, O3, Q5, A7, D4 and T9 where the review's
   other findings required it. Open proposals sit under "awaiting the owner's
   scope ruling".
6. **Medium, the honest 0.5.0.** Adopted. §5 states 0.5.0's acceptance in user
   terms; O1a excludes the resumable Recent section, which moves with S1 as O1b;
   V5 names its reply-text provider and bounded fallback and S2 extends that
   model; L1 says unknown quota facts are valid until Q1/Q2. Source: WB §11.1,
   §11.8, §13.1, §14.2–§14.4; PS 14.
7. **Medium, Recent's data.** Adopted. O3 split into **O3a** (paths and own opens,
   own per-tab model, "mentioned" never labelled edited; S–M) and **O3b** (the
   file-event adapter, who/what/unread; M). Source: WB §4.8; `attention_wire`,
   `attention_map`, `FilesView`.
8. **Medium, hard versus preferred edges.** Adopted. §4 draws the two kinds
   differently and lists them apart: A9 → V10, L3a → S2 and R1, and D2's
   whole-product landing are preferences; D1's used tokens are the hard visual
   prerequisite. Mechanical fixes: V1 depended on D6 (now D5); O2 named D5 (now
   D4a). Source: SD D-1; WB §1, §11.7.4, §13.3.3; IDX M-0.
9. **Medium, rows against their sources.** Adopted. V3: 250 ms, pin inside the
   card, no card on attention-list rows (PS 18, 19; §3 row 14). D5: monochrome
   vendor marks wear the primary ink (PS 81; §3 row 15). V5: mute never silences
   Failed (WB §13.3.6). V7: optional, old necessity withdrawn (§3 row 20).
10. **Medium, later prototype rulings.** Adopted. T10: contextual lookup, "Not
    found" without an AI call, a research subtask (§3 row 18). T11: one search
    float per tab, reuse, query history, focus return; S–M only on the existing
    chassis after C3a (§3 row 19). D1 cites rounds 24–26 (the pressed hover
    tone, final colour toggles, rounded panels as a trial, the plain sidebar,
    two blues; §3 row 16). D4a includes round 25's derived outline folder.
11. **Medium, the discovery boundary.** Adopted. §3 row 12 now reads "a boundary
    to reconcile", not a replacement; S2 defaults to handed-over transcripts;
    Q14 is research first, and Q22 asks the owner only about broader reach.
    Source: WB §14.4; mem:ui-agent-workbench-scope (2026-09-26).
12. **Medium, labels.** Adopted. A13: direction ruled (the 2026-09-21
    "decoupling in two halves" entry the owner agreed to), slice proposed. X3:
    proposed, acceptance not found (Q30), meaning 0.5 once. B1's several pages and
    V10's float kind are conditional on Q10 and Q5 in §5 and §5.2.
13. **Medium, sizes.** Adopted. S3a is M pending a demonstrated reuse path; S3b
    goes with S2. T6's survey is S only as a documentary inventory, M or
    per-vendor as a verified matrix. Q5 split into Q5a (turn fields) and Q5b
    (resources, needing attribution; Q24). A7 split into A7a (S, a decision
    record) and A7b (M, the second view's ownership design; Q27). A1 and L5 stay
    S; L5's migration is conditional (`turn_end_notification` already defaults to
    true).
14. **Medium, remote and mobile groundwork.** Adopted. §5.2 lists the minimum
    (a)–(e); A9 and V10 are not remote prerequisites; R1 is already in flight and
    not blocked on L3; B4 is a design seam, not a proxy. Source: AR §12.1–§12.3;
    mem:mobile-app-is-not-a-projection; TF review; IDX M-0.
15. **Low, source coverage.** Adopted. §9 is the manifest; memory citations now
    name exact files (`-0918`, `-0921`, `-0922`, `-0923`, `-0926` suffixes);
    §0.1's CHANGELOG description is corrected; oxide's item 6 is attached to
    L3a/T1 as a proposed design question.

**The review's paragraph on the slicing** is adopted: §5 budgets the design
notes into named versions, splits the old 0.5.3 into single themes (0.5.3 tool
face, 0.5.4 recovery, 0.5.5 conversation view, 0.5.6 floats), marks quota before
comments, recovery after comments and Gemini's version as preferences, keeps
browser driving last, and delays X4's "driven by an agent" claim until T5. L2's
sink stays in 0.5.0 (WB §13.6's first-ledger acceptance); L3b waits for the first
CLI/MCP consumer.

**The open-questions triage** is adopted: §6 marks each of the 21 as answered by
source, owner, research first or release owner; Q16 and Q20 are split into
their separate topics; Q22–Q30 are the missing questions the review listed; the
revision (a) audit-frequency ambiguity is withdrawn (Q30 asks only whether the
proposal was accepted).

### Revision (c), after Codex's scoped check of (b) (2026-09-27)

Check: `tickets-046/P05-0-review-codex-2026-09-27-b.md` (the coordinator's
records), against `4fbb7e3d`; verdict *one more pass*. Its closure table: 11 of
revision (b)'s fifteen findings closed, findings 2, 3, 4 and 15 partly. Its six
new findings are adopted; no source contradicts them. No slice moved.

1. **High, C2's two modes.** C2 now has a paste-only mode (no Enter, the draft
   preserved; V11, per WB §13.3.1) and a paste-and-submit mode (only when the
   operation asks; comment Send, TF R1). T9a, V11, T5 and T3b name their mode;
   S2's reply and V10's input line declare theirs in their designs (new Q31). V6's
   "take input" is qualified: terminal-bound input waits for C2's core (0.5.2).
   New §3 row 21 records that TF R1 did not reverse WB §13.3.1.
2. **Medium, early web readers and the comment endpoint.** C3a gains the shared
   web read boundary (page and navigation identity, owning-thread access,
   stale DOM-result rejection); T4 depends on C3a and T3a (it named the split
   T3); T4's acceptance gains the comment read endpoint (immutable sent batch,
   captured versus live context, TF review item 5's bounds and screenshot
   rules); C3's dependents list T4 and T10; the graph adds C3a → T4. C3a lands
   in 0.5.2, before T4 in 0.5.3, so no slice moves.
3. **Medium, D-41.** I7 now names WTB §R-E's deferral as the newer ruling and
   flags SD's 0.4.5 cell as stale scheduling for the coordinator; §1 item 1 and
   I3 carry D-41 as a conditional exception to ledger-zero, not repaid and not
   a prerequisite; its eventual construction and version stay open.
4. **Medium, I5 and the thread-door residue.** I5's closure requires A4's
   `TurnAllowance` implemented and consulted, not only its row written; D-47's
   document half moves to I3 with its own design and closure; B10 follows TD
   (j)9/(j)10 (revision (k) writes its brief and allocation) and its owed
   registry rows need repayment or a disposition; I4 carries TD (c)6 item 1's
   transport-authority residual as the debt row (k) opens. An empty bare-site
   list and a written debt row are stated not to be repayments.
5. **Medium, P2.** 0.5.8 promises P2's design note only; its build is deferred
   until the note scopes and sizes it (the P2 row, §5 and §5.1 say so).
6. **Low, locators.** §0.1 and §9 name TF as `design-agent-tool-face-2026-09-24.md`
   (its closing rulings rule over §§1–6) and the replacement survey as
   `agent-coverage-survey-2026-09-22.md`, both in the coordinator's records.

### Revision (d) — the owner's rulings of 2026-09-27

Source for items 1–5: the owner's sentence of 2026-09-27, *"go with your
recommendations throughout; but if the browser can get several tabs early, do
that; and agent conversation recovery is in 0.5, right?"* (recorded in the
revision (d) brief, the coordinator's records). Revisions (a)–(c) above stand as
written; (d) edits only the live tables. Each item: ruling → the cells changed.

1. **Q1 ruled** (the slices of §5 as written, the departure from WB §13.6's
   first-0.5 list, V6's release, the "awaiting" dispositions). → §5's opening
   paragraph (approved); §6 Q1. No row moved.
2. **Q5 ruled, in two halves of different standing.** (a) In-window float first
   (WB §12.4 Q2's recommendation). (b) The zoom float (PS 35) stays an
   exploration outside 0.5 — the coordinator's recommendation, taken under the
   owner's blanket "as recommended"; the owner did not name it. → V10's row
   (title, text, state, open decisions); §5's 0.5.6 row; §5.2's OS-window row
   and a new zoom-float row; §6 Q5.
3. **Q10 ruled in direction** (several pages with a visible strip; a link never
   replacing a page in use). B1's design proposal still scopes history,
   downloads, developer tools, page lifetime, profile and close semantics (C3).
   → B1's row; §5's 0.5.7 row; §6 Q10; §3 rows 11, 22, 23.
4. **New row B1a, several pages in the web pane**, in the existing web pane
   class, no promotion, no agent verbs, no profile change. → §2.B (new row; B1
   now depends on B1a); §2.C C3a's page identity; §4.1 (B1's note → B1a → B1,
   D1 → B1a, the note to C3a, dashed); §4.2 (a new bullet, and the C3 bullet no longer
   claims "several pages"); §5 (B1a in 0.5.1; **B1's note, with B2 and B4, moved
   from 0.5.3's design column to 0.5.0's**); §5.1 (B1a once, in 0.5.1, and a
   line under the table); §6 Q10. **The prerequisite decision:** B1a stands on
   today's web pane ownership, not on C3a. It reads nothing from a page, and each
   page is an existing `webhost::WebSeat` with its own generation, named visual
   and recovery, on the owning thread; D-54's WebView2 generations close in gate
   I1. It does change an owner (`WindowRuntime.web`, one seat per pane → a page
   set), so it waits for B1's Codex-reviewed note, now due at 0.5.0. The only
   thing it shares with C3a is page identity, which B1's note defines and C3a's
   note adopts. So B1a lands in **0.5.1**, not 0.5.2. **Size S–M**, reasoned in
   the row against `webhost`, `WindowRuntime.web` (census row 130) and the two
   platforms' new-window doors; M if hidden pages must persist as live pages.
5. **Agent recovery confirmed in 0.5.** S1 stays at 0.5.4 and S2 at 0.5.5. →
   one paragraph in §5 and a parenthesis in the 0.5.4 and 0.5.5 rows. Nothing
   moved.
6. **The D-41 cells aligned to the ledger on main.** Source:
   `docs/plans/structural-debt.md` on main after the rebase, row D-41 unchanged
   since before revision (c): version "0.4.5 — presenting off the input thread
   is the typing-stability work"; status "open — since ticket 37 a presented
   picture is a pair (frame and metrics: `SeatSignature::metrics`,
   `LeafSession::presented_metrics`), and the lane must carry both"; the
   ledger's by-version note (2026-09-25) "the owner deferred the presentation
   lane, its second client"; D-42 "independent of D-41 (budget note R8,
   2026-09-26)". → A10 now quotes the row, carries the frame-and-metrics pair as
   scope and cites WTB §R-E (it cited §4, whose paragraph §R-E replaced); I7
   quotes the row and records that the 0.4.5 tag exists with D-41 one of the
   ledger's two open 0.4.5 rows. The plan does not change the ledger; its
   version cell is the ledger's to realign.
7. **§3 rows for rulings 3 and 4.** Row 22: the 2026-08-19 web-preview form's
   "no several pages inside the preview — several pages come from terminal-less
   tabs" (plan §0) and its built form, DESIGN §7.9 ⑦ (a second address navigates
   the tab's one seat). Row 23: "only a user-initiated new-window request becomes
   a navigation in the same pane" (plan §0) and the built refusal (DESIGN §13.38
   row ⑳). Each row names what does not fall. Row 11 now says the pages and links
   are ruled.

### Revision (e) — after Codex's scoped check of (d)

Check: `tickets-046/P05-0d-review-codex-2026-09-27.md` (the coordinator's
records), against `7417cfbe`; verdict *merge with edits*. Findings 1–4 are
adopted; 5 (Q5(b)'s attribution) and 6 (§5.1 covers every row exactly once:
109 rows in §2, 110 entries in §5.1, the extra one C3a) pass; 7 is the D-41
version cell in `docs/plans/structural-debt.md`, which the coordinator changes
on main — this plan still quotes the row as it reads today. No slice moved:
B1a stays in 0.5.1, B1 in 0.5.7, B1's note in 0.5.0.

1. **Medium, the prerequisite is a page-set lifecycle contract, not only page
   identity.** Today's `WebSeat` is reusable machinery, not a many-pages-per-pane
   owner: `WindowRuntime.web` is keyed by `LeafId`, `bt_platform::PageVisual` is
   `{tab, seat}`, and outcomes, commits, `Gone` and focus receipts route by
   pane. → B1a's prerequisite is the page-set lifecycle contract in B1's
   Codex-reviewed 0.5.0 note (live-page identity distinct from the pane and view
   address and from URL and history identity; the ordered set and active page;
   callback, commit and focus routing across switches; hidden-page sizing and
   presence; one page versus pane or window close; move, rehost, crash). C3a
   consumes the same owner, lifetime and navigation-invalidation contract, and
   keeps its DOM-result revision checks. Cells: B1a (text, source, depends on);
   B1 (a sentence); C3a in §2.C; §4.1 (the note's edge to C3a is now a hard
   shared-contract edge, labelled as having no B1a build edge); §4.2 (the C3
   bullet's "background pages" now means B3's agent-controlled pages that
   survive pane closure; the B1a bullet rewritten); §5's 0.5.0 note cell;
   §6 Q10. 0.5.1 stays.
2. **Medium, the size.** → B1a is **M, provisional**, decomposed and
   re-estimated after the 0.5.0 note into (i) the owner and lifecycle migration
   (distinct native visual keys, the census row's all-page and addressed
   lifecycle sites, routing by page, the pool and current-buffer projection,
   restart restoration) and (ii) the strip and navigation entrances on both
   platform arms with their validation. The S case and the "most ask for the
   shown page" rationale are gone. B1a now says which lifetime it promises: a
   hidden page stays live for the session; after a restart the ordered page list
   and the active page return, each at its last committed URL, without document
   state.
3. **Medium, the link promise.** → B1a covers ordinary same-frame user links on
   both platforms as well as `target=_blank` and user-initiated new-window
   requests; address entry, back/forward, reload, redirects and gesture-less
   script navigation stay same-page and are classified so; a routed request keeps
   the source page's navigation and mint admission; unsupported forms are named
   in the note; B1's note defines "page in use". Also §3 row 23.
4. **Medium, §3's missing supersession.** → New §3 row 24: DESIGN §7.12's one
   engine, one thumbnail and one visual per pane is **extended** to a set of
   live pages per pane; §7.9 ①'s committed-URL key stays the pool and history
   identity and is not a live-page identity; §7.9 ⑧'s restored pool rows are
   history, not an ordered set of open pages, which B1a adds beside them. The
   pool, the switcher as history, the preview-buffer classification and the
   one-preview-pane-per-tab policy stay. Rows 11, 22 and 23 and the B1 row
   point to it.

### Revision (f) — the session domain façade and the reply ruling (2026-09-27)

From the remote-seam design note (`docs/plans/design/remote-seam-2026-09-27.md`,
commit 7fd826f9: §2.2's proposed row text, §9, §10) and the owner's ruling of
2026-09-27 on the reply (that note's §7 Q8).

1. **The session domain façade.** New row **A15** in §2.A (the note calls it
   "SD"; this plan's short name SD is the structural-debt ledger, so the row
   takes the next A number). Hard edges `C1 → A3 → A4 → A15 → L1 → L3a` (A1 → L1
   unchanged) and `A15 → C2`, `A15 → A9`; S1 and V10 name A15; A9 becomes a
   mechanical relocation behind it. Cells: A15 (new); A9 (text, source, depends
   on); C1, C2, L1, S1, V10 (depends on or dependents); §4.1's graph; §4.2's
   hard contracts; §5's 0.5.0 row (first in the engineering line); §5.1's 0.5.0
   row.
2. **The reply** (owner, 2026-09-27): the reply follows its view: the conversation view sends to the agent; a terminal view sends keystrokes as typed, Enter included; no paste-without-Enter mode. It supersedes §3
   row 21's paste-only. Cells: §3 row 21; C2 (the paste-only mode and its
   dependents); S2; V11; V10's input line; §6 Q31 (ruled).
3. **C1's wording.** `incarnation` is the child-process generation, and
   `agent_epoch` is named separately (the note's §10).

### Revision (g) — background services (2026-09-28)

From the owner's ruling of 2026-09-28 in conversation: he asked for a way to
start background services (dev servers, watchers, tunnels) without a terminal
pane standing in the foreground, with a panel to start and stop them, and ruled
the coordinator's proposal: *"可以,照此做,UI 到时候要设计"*. Industry
precedents named in both rows: JetBrains' Services tool window, VS Code tasks
(`isBackground`), Procfile / overmind, tmux detach.

1. **The primitives.** New row **S5** in §2.S: send a pane to the background =
   unbind its view, the session lives on (A15's session with no bound view, the
   remote-seam note's §7 Q3 model brought into 0.5 for a service only); bring a
   service forward = bind a pane to it; scrollback and state are the ordinary
   session's; the tool face gains the same two verbs. Hard edges `A15 → S5`,
   `V10 → S5`, and `T5 → S5` for the two tool verbs only (the verbs are acting
   verbs; T5 lands in 0.5.7). Placed in **0.5.7**, the version after V10's, so
   the whole row lands at once with T5's tiers rather than splitting its verbs
   off; its design note is due at 0.5.6.
2. **The panel and the declared list.** New row **S6** in §2.S: one row per
   service with start / stop / restart / show; a declared list per project
   folder stored beside the profiles; exit and error as L1 notices; the phone
   under the capability-parity ruling (note §7 Q12); the out-of-scope list; UI
   from the prototype round, placement (sidebar view or the where × what panel)
   the owner's call. Hard edges `S5 → S6`, `L1 → S6`. Version **unassigned,
   after S5** (the 0.5 second half or 0.6): §5.1 gains that disposition line;
   its design is listed as due at 0.5.7.
3. **The contract.** §4.2 gains "no second process model": a service is a
   `LeafSession` with no view; stopping it is the session's ordinary close,
   which must end the whole process tree (a Windows Job object, a macOS process
   group) — the one new obligation on the PTY layer, checked when A15 lands.
4. **The supersession.** §3 row 25: the note's §4.2 last-view row and §7 Q3
   ("0.5 as today") are **narrowed** for a session sent to the background, not
   repealed; Folio quitting still ends every session until 0.6's tray. **For the
   coordinator:** the remote-seam note's §4.2 row and §7 Q3 need the matching
   edit; this revision touches only this plan.

Cells: header paragraph (g); §2.S (S5, S6 new); §3 row 25; §4.1's graph;
§4.2's hard contracts; §5's 0.5.6 row (S5's note due) and 0.5.7 row (S5
landing, S6's design due); §5.1's 0.5.7 row and the new "version unassigned"
line; §9 (the ruling's row).

### Revision (h) — the owner's reprioritisation (2026-11-30)

From the owner's words and rulings of 2026-11-30, relayed by the coordinator in
the revision brief and three follow-ups (the coordinator's records). The brief
named this revision "(e)"; (e), (f) and (g) were already taken, so it is (h).
Revisions (a)–(g) stand as written; (h) edits the live tables. Each item: the
ruling or the finding, then the cells changed.

1. **What already shipped** (the coordinator's check, against `CHANGELOG.md`
   and the ledger). New §1.1: S1 in part (0.4.10's resume after a restart, the
   switch, the start flags; 0.4.6's pinned tabs), S3a (0.4.7, 0.4.8), L5 (since
   0.1.0), V5's system notification (0.1.0), 0.4.10's keep-running-when-closed
   (§3 row 25, S5); the gates' state on the ledger. Cells: §1.1 (new); the
   state cells of S1, S3a, L5, V5; S5's text; §5.0.1's "shipped" line.
2. **The task board and the agent list are parked** ("feels useless now").
   Cells: V1, V2, V3, V4, V8 (state, open decisions); new row V14 (the board's
   five rounds of 2026-11-03, recorded so they are kept); §3 row 28; §5.2's
   refused row; §5.0.1's "parked" line.
3. **Browser multi-instance.** New row B1b in §2.B; new contract C4 in §2.C
   (C3's profile half, brought forward); C3's text names C4 and C5; B1 names
   B1b and moves its page-set note's due version; B1a moves from 0.5.1 to 0.5.2
   with a preferred edge from B1b; B2's separate profile arrives with B1b;
   §3 row 29; §4.1 (C4, B1b); §4.2 (A4 → C4 → B1b); §6 Q33, Q34, Q35. The
   note is `docs/plans/design/browser-multi-instance-2026-11-30.md`.
4. **Folio's MCP server** (MC1, new §2.N). T1, T6 and T4's terminal half are
   brought forward into it; T6 becomes MC1's registration of the one entry
   (the owner's follow-up: Folio's entry is the only one an agent gets); T3b's
   tiers are asked through C5, its send verb waits for C2; new contract C6;
   L2 moves to 0.5.0 (every call is a line). Cells: T1, T3b, T4, T6, L2; C6
   (new); MC1 (new); §4.1, §4.2; §6 Q36, Q37.
5. **Folio's connectors behind its MCP** (MC2, new §2.N; the owner's follow-up
   of 2026-11-30 replaced the brief's "inject each local server into each
   agent's configuration"). Built-in connectors in Rust with tokens in the
   system's secret store, hosted third-party servers re-exposed through MC1,
   writes behind the card, every call logged, accounts switched once in
   Settings. Cells: MC2 (new); V9b (the *Authorised* table, the accounts, its
   edge to V9a made preferred); C5 (new); V6a (new, V6's first half) and V6b
   (the rest, V6's text); §3 rows 26, 27; §4.1, §4.2; §6 Q32, Q35. The note is
   `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`.
6. **Appearance later** (the owner: *the current look is fine*). The D-, O-
   and V-rows of the appearance work leave 0.5.0–0.5.2; S2 is the one view kept
   early; a surface born earlier wears today's look. Cells: V6a's and B1b's
   look; O3a (its model half first, for MC1); D3 leaves gate I3's coverage for
   0.5.3; §3 row 32; §4.2's preferred-edge list (D1 → T8, D1 → B1a); §5.0.
7. **Quota ported from Glance** (three of the owner's rulings of 2026-11-30,
   the last two relayed after this revision's first draft). A row Q7 that read
   Glance's interface at run time was drafted and withdrawn the same day: the
   owner meant *ask Glance how it does it and do the same in Folio*. Q1 and Q2
   are rewritten as the port of Glance's `src/ai` (the status-line lane; the
   readers of tokens, windows and balances), which waits until Glance's
   multi-account support is done; Q3–Q6 are rewritten as Folio's UI over the
   port, built in 0.5.1 against a fixture of its schema and shown once the port
   lands; the 2026-09-15 ruling that Folio never touches a vendor's OAuth token
   is reversed for read-only usage reads (§3 row 33). Cells: Q1–Q6 (text,
   state, edges); §3 rows 31, 33; §4.1 (the Q edges); §4.2 (the Q bullet,
   D1 → Q3); §5.0 (0.5.1, the port paragraph); §5.0.1; §6's intro; §9 (one
   row).
8. **The slicing.** §5.0 (new, the live table, its acceptance and the
   coverage table §5.0.1); the slicing of (b)–(g) kept as §5.0.2 and its
   coverage as §5.1, both marked superseded. S2's edge to V5 is turned round
   (V5 consumes S2's model); T1's edge to L3a holds only for agent state on the
   wire. Cells: S2, T1; §4.2; §5.0, §5.0.1.
9. **The gates on the ledger.** D-1, D-9, D-12, D-17 and D-54 carry 0.5 since
   2026-10-08, so I1 closes inside 0.5 and its rows are placed in versions
   (C1, A3, A4, A6 in 0.5.0; A5 in 0.5.2; A12 in 0.5.8). Cells: §1.1; §5.0.1's
   gate line; §6 Q37; §8.
10. **§6.** Q32–Q37 added, each with a recommendation; Q21 noted as answered by
    the releases; Q6 and Q7 kept, for Q3's build.

Cells: header paragraph (h); §1.1; §2.C (C3's text; C4, C5, C6 new); §2.L (L2,
L5); §2.V (V1–V5, V6a and V6b from V6, V8, V9b, V14 new); §2.Q (Q1–Q6
rewritten); §2.O (O3a); §2.S (S1, S2, S3a, S5); §2.T (T1, T3b, T4, T6); §2.B (B1a,
B1, B1b new, B2); §2.N (new: MC1, MC2); §3 rows 26–33; §4.1; §4.2; §5 (§5.0 and
§5.0.1 new, the older slicing relabelled); §5.2 (one row); §6 Q32–Q37; §8; §9
(six rows).

### Revision (i) — the owner's rulings on Q32–Q37 (2026-11-30)

The owner, 2026-11-30: *have Codex review the six questions; if they are fine,
go as recommended*. The review is
`trace/tickets-05/reviews/CODEX-REVIEW-Q32-Q37-2026-11-30.md` (the coordinator's
records; read-only, over this plan's §6 and the two design notes). Its verdicts:
Q32 *verify first*, Q33 *agree*, Q34 *change*, Q35 *change*, Q36 *agree*, Q37
*agree*. The coordinator adopted both changes and the verify item. Each item:
the ruling, then the cells changed.

1. **Q32 — as recommended, with a verify item.** The preview runs Folio's own
   OAuth client in Google's *Testing* status (100 listed test users, refresh
   tokens of seven days, a warning screen; the unverified *In production* state
   caps a project at 100 new users for its lifetime); calendar and `gmail.send`
   (sensitive) are submitted when MC2's ticket starts, `gmail.readonly` and
   `gmail.modify` (restricted) when the preview nears the cap. Whether handing
   mail to an agent whose model runs on its vendor's servers is access
   "through a third-party server" — which brings the annual assessment — is
   asked of Google first; local tokens prove nothing by themselves. Google's
   pages were read on 2026-11-30 and are cited in §6 Q32. Cells: §6 Q32; MC2
   (state, open decisions); §9 (two rows); the MCP note §6.1, §12.
2. **Q33 — as recommended.** A `WKWebsiteDataStore` per profile, Folio's own
   browser tools through MC1, no Chromium of Folio's; Playwright on macOS uses
   its own browser, hosted and isolated per agent by MC2's hosted Playwright
   MCP. Made explicit, as the review asked: Playwright is not attached to
   Folio's WKWebView panes, no arbitrary Playwright script is redirected, and
   Safari's WebDriver is not a route. The pinned Playwright MCP release's
   options are verified at the ticket. Cells: §6 Q33; B1b; MC2; the browser
   note §4, §10.
3. **Q34 — changed by the review.** A raw debugging endpoint opens only for a
   pane on a Blank profile that an agent itself opened, only while the pane
   lives, loopback only, its port told only to that agent. A signed-in profile
   gets no raw endpoint in 0.5.0 and is driven only through MC1's browser
   tools, behind C5. The "full control" card is kept as the design of a later
   opt-in, marked so. Reasons: no authentication on the protocol; loopback is
   not a check on local callers; a card authorises an agent, not other local
   processes; a named environment's sibling panes would be exposed too.
   Port 0, `DevToolsActivePort`, the loopback binding and shutdown with the
   pane are verified at the ticket against Microsoft's WebView2 debugging
   documentation. Cells: §6 Q34; C4; B1b; MC1; §5.0 (0.5.0's first cell and
   its acceptance); the browser note §3, §5, §6, §7, §10, §11; the MCP note
   §6.3.
4. **Q35 — changed by the review (additions).** The matrix stands. Added: the
   grant's key (agent program, canonical configuration root, stable resource
   id, operation class); the account and payload frozen when the card is shown
   and re-validated when the call runs; the social-site rule on every route,
   with a hosted server's `readOnlyHint` a claim until the person trusts the
   server; a revoke ends the access in flight. The token caveat: DPAPI and the
   Keychain protect per OS user; the broker keeps tokens out of agents'
   configuration and prompts and is not an OS boundary. Cells: §6 Q35; C5
   (text, source, state); C6; V6a; V9b; MC2; §3 row 26; §5.0's acceptance; the
   browser note §6, §7, §10; the MCP note §5, §6.2, §6.3, §8, §11.
5. **Q36 — as recommended, with the vendors' facts.** User scope only, in the
   folder the pane's effective launch environment names: Claude Code's
   top-level `mcpServers` in `~/.claude.json` (under `CLAUDE_CONFIG_DIR` when
   set), not `settings.json`; Codex's `config.toml` under `CODEX_HOME`. A new
   root reported by a hook gets a card; a shadowing project-scope entry is
   reported, never overwritten; no disk search. Paths, environment forwarding
   and reload are pinned per release at T6's ticket. Cells: §6 Q36; T6 (text,
   state, open decisions); MC1; the MCP note §7, §8, §11.
6. **Q37 — as recommended.** I1's rows are 0.5 work; C1, A3, A4 and A15,
   bounded to its existing thread and domain boundary, land in 0.5.0;
   `pane_send` waits for C2 in 0.5.1; the untrusted-result envelope ships in
   0.5.0 with C6; if scope slips, MC2 moves rather than identity or the grants
   weakening. Four invariants are verified locally at the tickets. Cells: §6
   Q37; §1.1's last sentence; A15; C6; V6a; MC1 (open decisions); MC2; §5.0
   (0.5.0's engineering cell, the paragraph on shipping 0.5.0 in two); the
   MCP note §3, §11.

Cells: header paragraph (i); §1.1 (one sentence); §2.C (C4, C5, C6); §2.A
(A15); §2.V (V6a, V9b); §2.T (T6); §2.B (B1b); §2.N (MC1, MC2); §3 row 26;
§5.0; §6's intro and Q32–Q37; §9 (two rows); the two design notes.

### Revision (j) — the spikes' facts (2026-12-01)

Five spikes ran before the first tickets, on throwaway programs and throwaway
configuration folders, with no change to the repository. Their evidence note is
`trace/tickets-05/spikes/SPIKES-2026-12-01.md` (the coordinator's records), and
its numbering is used here and in both design notes (the browser note's older
spike list is mapped in its §10). Each spike is now a fact with its date and
its name as source; each item below gives the fact, then the design it changes,
then the cells.

1. **S-1, WebView2's DevTools endpoint (2026-12-01, runtime 158.0.4370.45).**
   - Port 0 is honoured. `DevToolsActivePort` is written under
     `<user data folder>\EBWebView\`, only once the environment's first
     controller exists (an environment with no controller starts no browser),
     and is left stale after an exit or a crash. So Folio reads it after the
     pane's controller is created, and tells the agent the port only once
     `/json/version` answers with the file's browser path; a stale file is no
     endpoint.
   - The port is loopback-only (`127.0.0.1`) and refuses a WebSocket carrying
     any `Origin` header, loopback and `null` included, with 403. Recorded as
     the reason a browser-based client cannot reach it, not as
     authentication.
   - Cost: about 145 MB private and 290 MB working set per blank environment,
     0.15–0.4 s to its first controller. B1b's cost.
   - Windows an agent opens through the endpoint keep the browser process and
     the port alive after the pane closes; only CDP `Browser.close` ended it.
     So the pane's close ends the whole browser: `Browser.close`, then the
     process ended if it does not exit within a bound, the environment held
     until `BrowserProcessExited`. A C4 rule and a B1b acceptance item.
   - `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` and the registry policy are
     appended to Folio's arguments. So Folio's own environments are created
     with that variable removed from the process environment Folio hands to
     WebView2; the policy is the administrator's. A C4 rule, and an open
     decision in B1b: the registry policy cannot be cleared by Folio, so
     document it (recommended).
   - Session 0 cannot host a controller (`0x80070578`): a skip reason for the
     real-engine tests on the build box.

   Cells: C4 (text, source); B1b (text, source, state, open decisions);
   §5.0 (0.5.0's engineering cell, the acceptance); the browser note §2, §3,
   §7, §8, §9, §10, §11.
2. **S-2, Playwright 1.65.1 over CDP (2026-12-01).** `connectOverCDP` drives
   the pane (`goto`, `fill`, `click`, `evaluate`, `screenshot`, interception,
   tracing), and the pane's navigations pass Folio's `NavigationStarting` gate
   (a cancel is `net::ERR_ABORTED`): B1b's acceptance. But `newPage()` and
   `newContext()` open browser windows Folio never sees (no gate), downloads
   under Playwright's defaults bypass Folio's cancel and show the downloads
   bubble, and `browser.close()` only disconnects. The design decision
   recorded, recommended and open: **the CDP road is the agent's own
   disposable browser** — Folio's navigation gate covers the pane's own view;
   the agent's extra windows are its own, on a Blank profile with no sign-ins,
   so the exposure is the agent's own session; Folio ends them all with the
   browser at pane close; downloads go to a per-pane folder deleted with the
   pane. WebView2's control for that folder is the profile's
   `DefaultDownloadFolderPath`; whether it holds against a client's
   `Browser.setDownloadBehavior` is a new spike, **S-8**. The Agents page and
   the `browser_open` reply say what the gate covers. Cells: B1b; C5 (what a
   Blank open grants); MC1 (`browser_open`'s reply); §5.0 (0.5.0's first
   cell); the browser note §3, §7, §10, §11.
3. **S-3, macOS data stores (2026-12-01, macOS 26.6.2).**
   `WKWebsiteDataStore(forIdentifier:)` is keyed by a UUID (macOS 14 and
   later by the SDK), its data under
   `~/Library/WebKit/<bundle id>/WebsiteDataStore/<uuid>/`; cookies are
   isolated and persist across processes; `remove(forIdentifier:)` fails with
   "Data store is in use" while a view uses the store; reopening a removed
   UUID makes a new empty store. So C4's profile record holds the UUID (the
   name is Folio's), a removal waits until every view of that profile is
   gone, and a Blank profile's UUID store is removed at pane close. Tested on
   macOS 26 only, and `localStorage` not tested from ssh: open items. Cells:
   C4; B1b; the browser note §2, §4, §9, §10, §11.
4. **S-4, Claude Code 2.1.332 (2026-12-01).** User-scope servers are the
   top-level `mcpServers` of `.claude.json`, under `CLAUDE_CONFIG_DIR` when it
   is set; a stdio server inherits the whole parent environment, so no `env`
   map is needed for `FOLIO_TOOL_*`; Claude Code reformats and rewrites the
   whole file, so Folio's write-time self-check for it compares parsed JSON
   outside Folio's key, not bytes — in contrast with the hooks installer's
   byte rule for `settings.json`, which stands. Cells: T6 (text, source,
   state, open decisions); MC1; C5 (no trust asked); §5.0's acceptance; the
   MCP note §2, §7, §9, §11, §12.
5. **S-5, codex-cli 0.166.0 (2026-12-01).** `[mcp_servers.<name>]` in
   `CODEX_HOME`'s `config.toml`; the server gets only Codex's default
   variables (18 on Windows) plus what `env_vars` or `env` name —
   `FOLIO_TOOL_PIPE` did not arrive unlisted — so Folio writes
   `env_vars = ["FOLIO_TOOL_CAP", "FOLIO_TOOL_PIPE"]` itself, and a missing
   variable is a refusal that names it. `codex mcp add` cannot write `env_vars`
   and drops comments inside server tables, so Folio edits the TOML with its
   own comment-keeping splice, as the hooks installer does, never through
   `codex mcp add`, and puts no marker comment inside its table. Adding a
   server asks for no trust; tool calls follow Codex's approval modes, which
   Folio does not write: the Agents page's wording. Cells: T6; MC1; C5; §5.0's
   acceptance; the MCP note §2, §7, §9, §11, §12.
6. **New spikes.** **S-7**, the pinned Playwright MCP release on macOS (the
   browser note's §10, Q33), was not in the spikes' brief and is still owed.
   **S-8**, WebView2's download control against a CDP client, is new (item 2).
   Cells: B1b (open decisions); the browser note §10, §11.

Cells: header paragraph (j); §2.C (C4, C5); §2.T (T6); §2.B (B1b); §2.N (MC1);
§5.0 (0.5.0's row and its acceptance); §9 (two rows); the two design notes.

### Revision (k) — the connectors take no Google review (2026-12-01)

The owner's ruling of 2026-12-01, relayed by the coordinator. The connectors'
purpose is restated, unchanged: one sign-in in Folio, held by Folio alone,
used by every agent of every account (Claude Code under any account, Codex,
Kimi Code and the rest) through Folio's one MCP entry, so a change of account
or agent needs no reconnection. What changes is how Folio connects, so that
Google's restricted-scope verification and its annual security assessment are
not needed at all. Google's and Microsoft's pages were read again the same
day; where a page says less than the ruling's words, the plan says what the
page says, and §9 lists each difference. Each item: the ruling, then the
cells.

1. **Mail: IMAP and SMTP with an app password.** Gmail's app passwords, which
   need 2-Step Verification, or any IMAP and SMTP provider's own password; no
   Gmail API, no OAuth client for mail, nothing that expires on a schedule,
   no review. The password is in the system's secret store, with Q35's caveat
   unchanged. It needs a TLS socket over the system's TLS, which Folio does not
   have yet: MC2's size names it. Accounts that offer no app password (Google's
   page: a work, school or other organisation's account, Advanced Protection,
   2-Step Verification by security keys only) cannot use this road, and the
   Settings row says so. Outlook.com has refused Basic authentication since
   2024-09-16, so Outlook's road is Microsoft's OAuth, a later point release.
   Cells: MC2 (text, size, acceptance, open decisions); V9b; §5.0; the MCP note
   §6.1.
2. **Calendar reads: the private ICS address**, pasted once, read-only, no
   OAuth. The address is a secret (whoever has it reads the calendar) and is
   held like the password. Cells: MC2; V9b; §5.0; the MCP note §6.1.
3. **Calendar writes: Folio's own OAuth client in Google's unverified *In
   production* state.** The unverified-app screen at sign-in; refresh tokens
   with no fixed expiry, unlike *Testing*'s seven days (the pages list what
   still ends one); 100 new users over the project's lifetime; the calendar
   scopes sensitive, their verification (about ten business days, no security
   assessment) submitted only when the preview approaches the cap. Which
   scopes, and their class as Google's console shows it, are pinned at the
   ticket. Cells: MC2; §6 Q32; the MCP note §6.1, §8.
4. **Q32 closed** (made moot, not answered), marked *Closed 2026-12-01: Folio
   does not use the Gmail API; see MC2*, its earlier text kept as history; the
   verify item "through a third-party server" goes with it and would return
   only if Folio ever asked for a restricted scope. Cells: §6's intro and Q32;
   §3 row 34; §9 (the earlier Google row annotated, two rows added); the MCP
   note §12.

Cells: header paragraph (k); §2.N (MC2); §2.V (V9b); §3 row 34; §5.0 (0.5.0's
row, the paragraph on shipping 0.5.0 in two, the acceptance); §6's intro and
Q32; §9 (three rows); the MCP note.

### Revision (l) — the contracts after Codex's reviews (2026-12-03)

Ticket 2 of the 0.5.0 ticket plan (`trace/tickets-05/00-PLAN-05-TICKETS.md`
§C.2, the coordinator's records) ran the reviews this plan owed on C4, C5 and
C6, read-only, at this tree's commit `20e522be8`; they are kept in
`trace/tickets-05/reviews/` as `CODEX-REVIEW-C4-2026-12-03.md`,
`CODEX-REVIEW-C5-2026-12-03.md` and `CODEX-REVIEW-C6-2026-12-03.md`. All three
returned **rework**; none reopened Q33–Q37 or revision (k). **Every finding is
adopted.** A finding that is a product choice is not decided here: it is a
question of the owner's packet for 0.5.0
(`trace/tickets-05/00-OWNER-PACKET-0.5.0.md`, the coordinator's records),
written in the notes as *open: the owner's packet Q<n>*, with the recommended
answer as the default the tickets assume until he rules. Each item: the
finding, what changed, the cells. *BMI* is the browser note, *MCN* the MCP
note.

**C4 (twelve findings).**

1. *One creation call in flight* was stronger than the slot gives: a `forget`
   and retry overlap two native calls. Now one current, adoptable request per
   key; a retry while an earlier call is outstanding is refused; a late
   completion is matched by the entry's lifetime as well as its ticket. BMI
   §3, §10; C4.
2. *One owner per environment*: the environment's record, not a pane or a
   host, holds the COM reference, the exit subscription, the state and the
   cleanup; a crash or a runtime update invalidates it once; an earlier exit
   never invalidates a replacement. BMI §3, §9, §10; C4.
3. *The delayed kill*: a process handle opened and checked when the browser
   starts, kept until cleanup, the only road to `TerminateProcess`; no kill
   without established identity; `TerminateProcess` only starts the end, and
   only `BrowserProcessExited` authorises the deletion. BMI §3, §8, §10; C4;
   B1b's acceptance.
4. *Folio's own crash*: an idempotent close resumable at every step; a cleanup
   record per Blank pane; the next start ends a still-running browser whose
   identity checks and deletes the folder, and touches nothing no record
   names. "Does not outlive its pane" holds while Folio runs; after a crash,
   until the next start. BMI §3, §7, §10; C4; B1b.
5. *Endpoint publication*: tied to the profile entry, the environment's
   lifetime and the kept browser identity, checked again when the result
   commits; bounded parsing; no record from a found file. BMI §3, §10; C4.
6. *Overrides from outside* (**open: the owner's packet Q4**): the complete
   list from Microsoft's *Globals* page (read 2026-12-03) — four environment
   variables and two script-debugger ones, the registry's values under `HKLM`
   then `HKCU`, named for the program or `*` — the variables removed at
   process entry, the registry read and never changed. Default: an agent's
   Blank refused for added arguments, every profile but Folio's own for a
   folder override, no folder deleted that is not verified as Folio's; if
   refused, the guarantees gain "unless a policy on this machine says
   otherwise". The coordinator's brief named a channel-preference variable;
   the page's names are `WEBVIEW2_RELEASE_CHANNELS` and
   `WEBVIEW2_CHANNEL_SEARCH_KIND`, and the notes use those. BMI §3, §7, §11;
   C4; B1b.
7. *The CDP road's guarantees* (**open: Q3**): Folio gates the pane's own
   navigations and mediates no other CDP action; a Blank profile starts with
   none of the person's sign-ins, which is not a lifetime promise; downloads
   promised only after S-8, and only for files saved into the pane's folder;
   the WebSocket refusal stated as measured, not as "web pages cannot reach
   it". If refused, no endpoint until a separately reviewed enforcement
   exists. BMI §3, §6, §7, §11; B1b; C5.
8. *Entry-time sanitation*: once at process entry, required on every route
   (the spare, the warm-up, a preview, a test host), tested in fresh
   processes; no ENV-DOORS row or exception. BMI §3, §10.
9. *The A4 edge*: C4's platform slice may precede A4; `ControllerSlots` stays
   per host; anything minting or moving a session or controller generation
   waits for A4. BMI §3; C4's dependency cell; §4.2. The ticket plan's line
   naming `ControllerSlots` as the generations' owner is the coordinator's to
   correct.
10. *Zero dependency*: the WinHTTP features are already on; a loopback path of
    its own (no proxy, no redirects, bounded), the upgrade then the CDP
    `Browser.close`, off the COM thread. BMI §8; C4.
11. *The cap* (**open: Q5**): a count with refusal at admission, not eviction
    and not a memory bound; creating and closing environments counted,
    globally. Default N = 4, measured before release; 2 if that measurement
    fails. BMI §2, §10, §11; B1b.
12. *Literal statements*: the endpoint is in the runtime's own file and in no
    file of Folio's; Q33's "non-persistent" Blank store marked superseded by
    revision (j). BMI §5; §6 Q33.

**C5 (nine findings).**

1. *The card's rules* (**open: Q2**, D-8's *grant request* row): ruled before
   ticket 15 builds it, which may then land that row ahead of the rest of A2;
   default as the packet recommends; Folio's statement apart from the agent's
   reason. MCN §5, §12; C5's dependency cell.
2. *Program identity* (**open: Q7**): consent recorded under the program path
   and configuration root the record names; a copied program is the same
   program; the credential a bearer; "cannot be copied into a file" withdrawn.
   MCN §2, §3, §5; C5.
3. *Frozen payloads*: a fixed execution record per write, rendered and
   executed as recorded, per tool; a hosted server's write frozen only to its
   outgoing arguments (**open: Q8**; default: accepted for hosted servers
   only, said on the card; if refused, hosted servers expose reads only). MCN
   §5, §6.3; BMI §6; C5; MC2.
4. *Precedence*: deny > never-always > always-allow > ask, at the
   effect-admission point; hints and class edits never reach never-always;
   every tool of a social-marked hosted server asked. MCN §5, §6.3; C5; MC2.
5. *Revoke* (**open: Q10**): generation first, queued work `not_executed`,
   running work *cancelled; the other side may already have acted*, never
   retried; per-agent instances stopped, a shared one left to its other
   callers; the panes the grant opened closed wherever they moved. MCN §5;
   BMI §6; C5.
6. *Lifetimes* (**open: Q9**): one resource-by-answer table; default: a
   connector's reads for the agent run, a named profile for the pane it opens
   (read, click and type together), a write for the call, Revoke not
   overriding the master switch and saying so. MCN §5; BMI §6; C5.
7. *The root*: a fallible resolver; aliases share a key, distinct roots never
   do; an unresolvable root matches nothing; resolved again at admission.
   MCN §5, §11.
8. *One-use answers*: atomic *pending → answered → consumed*; a replacement
   invalidates an ask before its execution or its persistent grant. MCN §5,
   §11.
9. *Ids and failures*: typed resource ids with generations; `grants.json`
   written atomically, a corrupt file kept and every grant refused; log
   records with operation ids and outcomes. MCN §5, §9.

**C6 (twelve findings).**

1. *Effect admission*: one point, serialised with the session registry's
   lifecycle, where the gone or replaced session, the agent run, the grants
   and the view-dependent scope are checked again; a hosted start, a secret's
   provisioning and a connector's dispatch are effects. MCN §3, §11; C6.
2. *The envelope*: an exact grammar, escaping after MCP's decoding, bounds
   before serialising, every MCP result form mapped and none forwarded raw;
   structural separation claimed, nothing more. MCN §3, §3.1, §11; C6.
3. *The log's fields*: an allowlisted record from typed fields, refusals
   included; the frozen account's id. MCN §3, §11; C6.
4. *Retention*: named constants, oldest complete records evicted; L2 removed
   by purge only, as ruled. MCN §3, §9.
5. *The endpoint*: Windows's logon session, Unix's user; the client's check
   before the credential, a name check and no more. MCN §2, §11; MC1.
6. *Identity sources*: the admitted hook message's three facts, each from its
   own source; calls bound to their epoch; "cannot be copied" withdrawn. MCN
   §2, §3.
7. *Reserved variables*: removed and reinserted at the final composition;
   "verifier held centrally". MCN §3, §11.
8. *Outcomes*: `not_executed`, admitted, completed, `outcome_unknown`; a
   timeout never `not_executed`; operation ids and retained outcomes. MCN §3;
   C6.
9. *`folio mcp`'s loop*: stdin read while replies wait, ids kept and never
   reused, notifications unanswered, no tools list invented in `initialize`.
   MCN §2, §11; MC1.
10. *The namespace*: a hosted server's id without underscores, so the first
    `__` ends it; duplicates without case not exported; an explicit route
    map. MCN §3, §6.3, §11; C6.
11. *Class and tier*: two fields; `card_ask` *operate* under *notify*,
    `pane_send` *write* under *send*. MCN §3, §4; MC1.
12. *When the log cannot be written* (**open: Q11**): default, a record
    reserved before admission and the call refused when it cannot be;
    "logged" is accepted into the file. MCN §3, §12; C6.

Cells: header paragraph (l); §2.C (C4, C5, C6); §2.B (B1b); §2.N (MC1, MC2);
§4.2 (the A4 edge); §6 Q33 (the superseded wording); the two design notes.

### Revision (m) — downloads under a CDP client (2026-12-04)

Spike S-8 ran on 2026-12-03 on the owner's desktop, in a signed-in session,
on WebView2 runtime 158.0.4370.45 with Playwright 1.65.1 and a loopback test
site (`trace/tickets-05/spikes/SPIKE-S8-DOWNLOADS-2026-12-03.md`, the
coordinator's records). It measured three triggers, each from a user gesture:
a navigation to an attachment, an `<a download>`, and a `fetch` turned into a
blob and saved through `<a download>`. The coordinator ruled on its facts the
same day. *BMI* is the browser note.

1. **The facts.** Folio's `DownloadStarting` handler cancels every download
   today, but it is **not raised** once any CDP client has set
   `Browser.setDownloadBehavior` — Playwright's default connection does, on
   connect. The setting is **one per browser, and the last caller wins**: a
   client can undo Folio's at any time, and when the connection that made the
   current setting closes, the browser returns to the default.
   `Page.setDownloadBehavior` shares the same slot. The host's own DevTools
   call is refused both methods ("Not allowed"), and the profile's
   `DefaultDownloadFolderPath` is ignored under a client's setting, so no
   host-side lock exists. **Folio's own CDP connection**, opened with
   `{ behavior: "default", eventsEnabled: true }`, is told of every download
   in the browser, before the handler in the default state, and
   `Browser.cancelDownload` stops it at 0 bytes with no bubble, even against a
   Playwright client (a 64 MiB file included). The downloads bubble, when it
   opens, **takes the foreground**, and closing it does not give it back.
   With nothing set, files land in the account's Downloads folder, or in the
   profile's `DefaultDownloadFolderPath` when that is set. A page in the pane
   cannot read `/json/list`: the endpoint sends no
   `Access-Control-Allow-Origin`. BMI §3, §7; C4; B1b.
2. **The rule for 0.5.0** (rule A, the coordinator's ruling of 2026-12-03):
   an agent's Blank pane allows **no downloads at all**. The handler cancels,
   and Folio's own connection — held from before the endpoint is told to
   anyone until `BrowserProcessExited`, the same one that sends
   `Browser.close` — cancels every download it is told of, so a client that
   sets `allow` still gets nothing. Folio never sets `allow` or
   `allowAndName` itself. A download that completes before its cancel is
   deleted and logged; a lost connection closes the pane. A person's browser
   pane, and every pane without an endpoint, keeps today's handler alone
   (ticket 25 of the 0.5.0 ticket plan later). BMI §3, §8, §9; C4; C5; B1b.
3. **Rule B, open** (since 2026-12-03): ticket 20's per-pane download folder
   becomes a later rule, for once a filtering proxy in front of the endpoint
   or an engine change lets Folio keep the folder authoritative; on S-8's
   facts a client's own setting always wins over it. BMI §11; B1b.
4. **Acceptance for tickets 6, 20 and 25.** In an agent's Blank pane, a
   Playwright client that calls `setDownloadBehavior` with `allow` (and
   again with Playwright's default connection) and triggers the three
   downloads: no file anywhere, no bubble, no change of foreground, and the
   client sees each download cancelled. Ticket 6 opens Folio's connection
   with the default behaviour and events before the endpoint is told; ticket
   20 adds the client setting it after Folio, reconnecting, the Page-level
   call, popups and `newPage` windows, the race, and a dropped connection;
   ticket 25, with no client, the handler's cancel with no file and no
   bubble. BMI §10; §5.0's acceptance; B1b.
5. **Not measured**, so tested at the tickets: an older runtime, a download
   Chromium marks dangerous, `data:` URLs, downloads from a popup or a
   `newPage` window, service-worker downloads, the multiple-downloads prompt,
   and the cancel racing a tiny file. BMI §10, §11; B1b.

Cells: header paragraph (m); §2.C (C4, C5); §2.B (B1b); §5.0 (the
acceptance); §9 (one row); the browser note.
