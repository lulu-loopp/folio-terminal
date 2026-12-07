# Folio — the architecture

This file is the shape of the program: what runs, who owns what, where work is
allowed to happen, and which of those are facts about today and which are
decisions about tomorrow. It is written to be a ticket's first read, so it is
short on purpose.

Three documents, three jobs:

- **`docs/ARCHITECTURE.md`** (this file) — the structure, as it **is** and as it
  is **ruled to become**. Every sentence names a crate, module, type or
  function. A sentence that describes a decision not yet built says so.
- **`docs/RULES.md`** — the rules **in force**, by subsystem.
- **`docs/DESIGN.md`** — the **history** of how those rules were decided. It is
  append-only and it is evidence, not instruction.
- **[`docs/ARCHITECTURE-GUARDS.md`](ARCHITECTURE-GUARDS.md)** — the live map from
  each architectural tripwire to its rule, enforcement point, and red action.

Nothing here carries a line number. `crates/bt-app/src/main.rs` is being split;
a line number written today is wrong within the week.

---

## 0. The map

Two pictures of what the sections below say in prose. They are drawn by hand
from the code and from this file, so a commit that changes a lane, a thread, a
door or a ruling redraws them in the same commit (`docs/architecture/PROVENANCE.md`).

- **[Today](architecture/today.svg)** — every production thread by name, the lane
  it serves and the `AppEvent` it answers with; the processes that talk to
  Folio, the children it starts, the owners as §4.1 finds them, and the crates.
- **[After the ruled migration](architecture/after-the-ruled-migration.svg)** —
  the same frame after §5.4 steps 2–5, §4.1 and §12, each move carrying the
  version this file rules for it; what this file leaves open says *not ruled*.

### 0.1 The census behind them

Counted on 2026-09-23 at `b6ca4329`, product code only: `#[cfg(test)]` and
`#[cfg(all(test, …))]` items, `tests/`, `src/bin/`, `*tests.rs` files and
`build.rs` are left out. The thread rows were recounted on 2026-09-26 at
`78a3699a` (the thread-door note, §5), and no spawn site changed up to `5effa23b`: one site more, `taskbar_lane`'s
`taskbar-state` (ticket 62). One more since, found by A1b on `4a8a8f3f`: `install_channel::begin`'s
`bt-install-channel` (ticket U-1), through the door. A1c (on `f2b31952`) moved the eighteen bare sites of `bt-app`
and `bt-platform` through the door without adding or removing one. And one more after it: `update_trial::begin_watch`'s
`folio-trial-watch` (0.4.6 U-13), through the door, started only in an update's trial. T-PROBE-CHILD adds one
probe-output reader site, called once for each pipe, through the door. To re-count, grep the patterns in the last column and
drop the test items; a number that moves edits this table and the pictures.

| what | count | pattern |
|---|---|---|
| thread-spawn sites | **65** — `bt-app` 45, `bt-platform` 16, `bt-pty` 4 (T-05-MCP-PANE-TOOLS adds the tool endpoint's opener `folio-tool-open` and each connection's reader `folio-tool-link` and writer `folio-tool-say`, and opens the endpoint; T-05-MCP-SERVER adds the tool endpoint's listener, one per real arm, and `folio mcp`'s three: its loop's writer, its link worker and its link reader; T-PROGRAMS-REFRESH adds `program-walk`, T-RECOVERED-FOLDER `bt-recovered`, T-DIRWATCH-LIFECYCLE `watch-steward`, T-OS-SIGNALS-MAC `locale-reading`, S-3 the seam's `lane::Executor::start_worker`, whose thread the lane that calls it names) — plus **one** rayon pool, `bt-term::inline_image::resample_pool` (`bt-image-resample-{index}`) | `spawn_at_priority(_with_stack)?\(`, `thread::spawn\(`, `thread::Builder::new\(\)`, `ThreadPoolBuilder::new\(\)` |
| through the thread door | **61** — `bt-app` 45, `bt-platform` 16; each is a `Worker` by its name and its body is lent a `WorkerCtx` (A1b, A1c; T-05-MCP-PANE-TOOLS adds `folio-tool-open`, `folio-tool-link` and `folio-tool-say`; T-05-MCP-SERVER adds `folio-tool-endpoint`'s two sites and `mcp_server`'s three; T-PROBE-CHILD adds the probe-output reader site; T-ENV-REFRESH round 4 removes the launch-snapshot worker; T-DIRWATCH-LIFECYCLE adds `watch-steward`; T-OS-SIGNALS-MAC adds `locale-reading`; S-3 adds `lane::Executor::start_worker`). A source guard holds both crates to it, and holds `bt-effects`, the vocabulary the door lends from, to starting none (the assertion `every_thread_bt_app_and_bt_platform_start_comes_through_the_thread_door` of `hang_watch::window_waits_tests::every_door_is_where_the_registry_says`, since A1e) | `spawn_at_priority` |
| bare spawns | **4**, all in `bt-pty` and `Unset` by design: the reader, the writer, the dump publisher (unnamed) and `pty-retirement` | `thread::spawn\(`, `thread::Builder::new\(\)` |
| of those through the door, in a door process rather than the window process | **7**: `folio mcp`'s three sites (T-05-MCP-SERVER: `serve_tools` starts `folio-mcp-link`, `connect` starts each link's `folio-mcp-pipe`, and `Spawner`, the loop's way to start a thread, starts the `folio-mcp-writer` it names), `folio-attention-stdin` (`attention_wire::payload_on_stdin`), `folio-explorer-removal` (`explorer_menu::remove_from_explorer_menu`), `folio-explorer-cleanup` (`explorer_menu::cleanup_registrations`), and `folio-remover-ready` (`deferred_removal::schedule`'s readiness pipe); each process's main thread waits as a worker, entered once through `enter_standalone_main`. The uninstaller and copied-remover doors enter once for their whole runs, so their process waits and retry backoff through `wait::sleep_within` are workers' waits too | `enter_standalone_main\(` |
| named sites / distinct names | **61 / 56**, besides the pool (T-05-MCP-PANE-TOOLS adds `folio-tool-open`, `folio-tool-link` and `folio-tool-say`; T-OS-SIGNALS-MAC adds `locale-reading`; T-05-MCP-SERVER adds `folio-tool-endpoint` at two sites and `mcp_server`'s three, which name `folio-mcp-link`, `folio-mcp-pipe` and, through `Spawner`, `folio-mcp-writer`) | the first argument, or `.name(…)` |
| `spawn_blocking` | **0** — there is no async runtime | `spawn_blocking` |
| channel constructions | **36** — 30 `mpsc::channel`, 6 `mpsc::sync_channel`; `bt-app` 29 (T-05-MCP-PANE-TOOLS adds each tool connection's writer channel; T-05-MCP-SERVER adds `folio mcp`'s link orders; T-KEYBOARD-CTRLALT adds the layout-table request and answer pair), `bt-platform` 7 (T-UNINSTALL-UX adds the remover readiness pipe) — and **9** `Condvar::new` (`bt-pty` 3, `bt-platform` 2, `bt-app` 4 — T-PROGRAMS-REFRESH adds the program walk's requests and git's place, T-DIRWATCH-LIFECYCLE the watch steward's requests); no other channel crate | `(sync_)?channel(::<…>)?\(`, `Condvar::new\(` |
| `AppEvent` variants | **48** — T-05-MCP-PANE-TOOLS adds `ToolSpoke`; **47** — T-STORAGE-WORKER-REQUEST adds `DocumentsAnswered` (recounted: the enum had 46 before it while the row said 45); **45** — T-OS-SIGNALS-MAC adds `LocaleChanged` and `LocaleAnswered`; **43**, recounted at T-OS-SIGNALS-WIN (it adds `VolumesChanged` and `PathDirectoryChanged`; T-DIRWATCH-LIFECYCLE adds `WatchStewardAnswered`; T-RECOVERED-FOLDER adds `RecoveredEditsListed`; the row said 34 before it while the enum had 36; T-PROGRAMS-REFRESH added `ProgramsAnswered`; T-FRESH-FACTS added `DisplayChanged` and `InputLanguageChanged`; T-KEYBOARD-CTRLALT added `LayoutTablesReady`; U-3 added `InstallChannelRead`, U-13 `TrialWritesReleased`, U-18 `UpdateJobOffer` and `UpdateJobProgress`, §5, §10) | `enum AppEvent` in `main.rs` |
| child-process construction | **one** `Command::new`, inside the doors `bt_platform::quiet_command` and `quiet_breakaway_command`, with **17** product callers — the existing probe, shell, Git, update, rescue and trial callers; `bt_platform::foreground_program` starts the private console-membership helper; `uninstall::leave_armed` starts `--uninstall [--remove-data] --after-pid <pid>`; and `bt_platform::deferred_removal::schedule` starts the internal native copy as `--uninstall-remove`. Both uninstall starts request `CREATE_BREAKAWAY_FROM_JOB` on Windows; a containing job that disallows breakaway makes creation fail and the caller reports failure instead of claiming a detached child exists. No command interpreter or mutable removal script is involved; besides this door, `bt-pty::PtySession::spawn`'s `spawn_command`, the one `ShellExecuteW` in `bt_platform::handoff` and the one `ShellExecuteExW` in `bt_platform::elevated_pipe` (verb `runas`, the elevated host, T-ADMIN-2) remain | `quiet_command(_named)?\(`, `quiet_breakaway_command\(`, `Command::new\(`, `spawn_command\(`, `ShellExecuteW\(`, `ShellExecuteExW\(` |
| `Runtime` methods | **1,520** — 1,317 in the 28 `runtime/*.rs` topics, 203 still in `main.rs` (§13; recounted at T-RECOVERED-FOLDER round 2, 2026-10-09 — the per-topic cells of §13 other than `attention.rs` keep their 2026-09-23 counts) | a four-space-indented `fn` in an `impl Runtime<'_>` block |

---

## 1. How to read this file, and where to stop

**The reading rule: a subsystem's contract is the stopping point for a caller.**
An implementer reads this file, the contract of the subsystem the ticket names,
that subsystem's implementation, and its behavioural tests. Reading the history
that produced the contract is *evidence gathering* — it is what an investigator
does when the contract and the behaviour disagree — and it is not the price of
an ordinary change.

This exists because of one governing principle: the developers are agents with
bounded context, so **what must be read to finish one ticket must not grow with
the number of features.** Every rule below is a rule because it keeps that
true. A change that makes some other subsystem's history required reading has
broken the principle even if it ships correctly.

Consequences that are themselves rules:

- When a dated `DESIGN.md` entry overrides a rule, `docs/RULES.md` changes in
  the same commit. The dated entry is not the rule.
- A guard that outlives the understanding of its rule becomes superstition. The
  source-reading pins under `crates/bt-app/src/tests.rs`, `scripts/check-*.ps1`
  and the layer-shape tests enforce rules; the rules they enforce are stated in
  prose here or in `docs/RULES.md`, not only in the pin.

---

## 2. Processes

### 2.1 One binary, twelve argv doors

The only shipped binary is `folio` (`crates/bt-app/Cargo.toml`'s `[[bin]]`,
`crates/bt-app/src/main.rs`). `bt-record`, `bt-replay`, `bt-zoom-perf`,
`render-info-plist`, `bt-conpty-width-probe` and `bt-repaint-oracle` are
development tools and are not packaged.

`fn main` checks twelve argv doors in a fixed order, each headless and each ending
in `process::exit`; everything else is grammar for the ordinary window launch.

| door | parser | handler |
|---|---|---|
| `--console-members <shell-pid>` — exact private word, checked first | `cli::console_members` | one standalone worker main calls `bt_platform::foreground_program::write_console_members`, then exits; Windows only, no window or resident-process console attachment |
| `--elevated-host <wire-version> <pipe-name> <parent-pid> <parent-start-id> <capability>` — the exact private line of an elevated pane's host (T-ADMIN-2), checked second, before console adoption, the panic hook, any claim, endpoint, settings or diagnostics | `bt_platform::elevated_protocol::HostLine::parse` (the grammar's one spelling; the parent writes it with `HostLine::arguments`) | `elevated_host::serve`: one standalone worker main runs `bt_platform::elevated_pipe::connect_to_parent` within the 15-second launch deadline — the kernel's server pid must be the line's parent pid, then `Hello`, then an `Authenticate` that repeats the capability and the parent start identity — and exits 0 authenticated, 1 refused, 2 for a malformed line; Windows only (elsewhere `Unsupported`, exit 1); the ConPTY relay that keeps it running is T-ADMIN-4's |
| `--uninstall-remove` — the exact internal, undocumented word accepted by a copied executable, checked third before console adoption and every path that can construct a window; exact grammar is routing, not authentication of the caller or inherited plan | `cli::uninstall_remove` | `bt_platform::deferred_removal::run_from_environment`, on the remover's standalone main; its waits and retries run on that worker, and final failure writes `result.txt` and raises `standalone_alert` |
| `mcp` — exact, nothing after it (2026-12-04, T-05-MCP-SERVER); checked fourth, before console adoption, because its standard input and output are an agent's pipes and carry nothing but MCP messages | `cli::mcp` | `mcp_server::run_verb`: one standalone main serves MCP over stdio (`bt_mcp::serve_mcp`) and carries `tools/list` and `tools/call` to the running Folio over the pane's tool endpoint (`bt_platform::tool_pipe`) named by `FOLIO_TOOL_PIPE`, saying `FOLIO_TOOL_CAP` once in its hello after the peer check; no window, no instance claim, no listening socket, never starts Folio; exit 0 when standard input ends, 2 for a malformed line |
| `--uninstall-cleanup [--purge]` (the package managers' hook: the cleanup, in English) and `--uninstall [--remove-data] [--after-pid <pid>]` (a person's uninstall, 0.4.7 T-UNINSTALL-UX: with `--after-pid`, the asker's end waited for first; the cleanup in the settings' language; then, after a cleanup that completed, the program's own files handed to `bt_platform::deferred_removal`) — checked fifth, after the three private doors and `mcp`; the two public verbs' words never share a line | `cli::uninstall_cleanup` → `cli::UninstallDoor` | `uninstall::run`, on one standalone main (`uninstall::standalone`) |
| `browser open [--json]`, `browser list [--json]`, `browser close <pane> [--json]` (2026-12-05, T-05-AGENT-BLANK-ENDPOINT) — checked sixth, above the panic hook; `--json` at most once, anywhere after the verb | `cli::browser` | `browser_verb::run_verb`: one standalone main (`folio-browser`) says the pane's tool credential (`FOLIO_TOOL_CAP`, over `FOLIO_TOOL_PIPE`, read as `folio mcp` reads them) in its hello, sends one `call` frame of `browser_open`, `browser_list` or `browser_close` and prints the answer — Folio's own object on one line with `--json`, lines for a person otherwise; the endpoint an open answers goes to standard output and nowhere else; no window, no instance claim, never starts Folio; exit 0 done, 1 refused or unreachable (one line on standard error), 2 for a line outside the grammar |
| `attention <family>:<event>` — checked seventh, above the panic hook | `cli::attention` | `attention_wire::run_verb` |
| `--explorer-command` | `cli::explorer_command` | `explorer_menu::serve` |
| `--remove-shell-integration` | `cli::remove_shell_integration` | `shell_integration::remove_shell_integration` |
| `--remove-explorer-menu` | `cli::remove_explorer_menu` | `explorer_menu::remove_from_explorer_menu` |
| `--update-recover [<home>] [--from-trial <pid>:<started>:<ready\|unready> \| --then-launch <argument>…]` (the home: named by the macOS LaunchAgent, derived from the rescue build's own path on Windows, U-26), `--update-apply <home> <txn> <nonce>` (U-28: the home named as `--update-recover` names it) — the rescue build's, first word only | `cli::update_door` | `--update-apply`: on macOS `update_apply_macos::run_here` (U-28), on Windows `update_apply_windows::run_here` (U-23), each main thread entering through `enter_standalone_main`; elsewhere one line. `--update-recover`: `update_recover::run_here` (U-22) — the home and the installed program from its own path, one read of the journal's frozen header, one line on stderr and appended to the data directory's `diagnostics.log` (else `recover.log` in the home), and with `--then-launch` the installed `folio.exe` started with the handed arguments unless the class is `destructive`. Since U-29 its main thread enters through `enter_standalone_main`, and over a macOS bundle whose header is `destructive` with a decided outcome it holds the transaction lock and performs M9–M11 as R (`update_apply_macos::recover`: the trial stopped, the swap back, `RolledBack` or `Stuck`, the retirement; `Committed`'s retirement too), every line also appended to the log; a `rolled_back` outcome then starts the installed build with `--update-failed <journal>` before the handed arguments, past a `destructive` class too, and at login after a rollback it finished. Since U-29b it recovers a `destructive` header of **any** outcome — every phase a dead applier can leave (`Handoff`/`Armed` back to `Prepared`, `Moving` decided by the live identity and by a trial it starts, `Trial` waited for and committed or rolled back) — and then starts exactly one build (`update_apply_macos::Recovered::opens`): the new build before `Committed` only as a trial (`--update-trial`), the old one with `--update-failed` while the header is `destructive`, the live one by that rule when recovery itself fails; on macOS the ordinary start's own program runs this door when the rescue clone cannot be started. **On Windows since U-23**, on the same standalone main, the recovery of what a dead applier left, by the applier's own code (`update_apply_windows::recover`), every line also appended to the log; **since U-24** each step `update_txn::decide`'s answer for `Asker::Rescue` — `Handoff`/`Armed` → `Prepared`, `Moving` and an unanswered `Trial` rolled back from what is on disk, `RollbackIntent`/`Stuck`/`RolledBack` rolled back and retired (W9–W11: the trial stopped by pid, creation time and image, the new files to `rolledout\`, the old ones back from `backup\`, `RolledBack`, the `Run` value removed, `Retired{RolledBack}`; a failure `Stuck`, three attempts at most), `Committed` retired — and then exactly one start by U-29b's rules (`update_apply::Opens`): the old build plainly, or with `--update-failed <journal>` after a rollback or while `destructive`; the new set before `Committed` only as a trial (over a `Stuck` with the new set installed, one it starts, records as `RetrialBegan` and waits for); the rescue copy with `--update-failed` only where the install holds neither whole set (the fallback; U-23's rescue-copy opening for every `destructive` journal is retired). **On both platforms a `Handoff` while a process of the rescue executable that started no later than R runs is left to it** (`update_apply::an_earlier_holder`): nothing written, nothing waited for (U-23's 180 s wait is removed), nothing started. **Since U-34 every way out of both doors leaves through one exit guard** (`update_apply::ExitGuard`, a `Drop`; the doors' unwinding panic hook is installed on the first word, before the line is parsed; the recovery build's first statement is an outer guard): a successor still running by pid and start instant — the trial it started, the window mark's holder found at `Handoff` — opens Folio, otherwise one start of what the disk names (the rules above), counted only when a Folio acknowledges it by holding the data directory within 20 s (`update_apply::claimed_within`), else the next program (on Windows the rescue copy), else the failure window shown by the process itself; who has the duty to open is one mark, `H\<txn>\owner`, taken by the applier before it waits for the old build's lock and by the old build at its end, never inferred from who is alive (`update_apply::OWNER_FILE`), and the recovery build leaves a `Handoff` only to the mark's live holder; since 0.4.8 E2 the applier has the duty only by a mark that lands — one whose mark cannot be written stands aside, and its exit guard (`ExitGuard::contender`) owes no window before it has the duty, a panic included — the old build keeps the duty when it finds no mark of its applier at the end of its wait or the election still held, whether it then leaves at once or lingers holding the transaction lock, and the recovery build waits up to `update_apply::ELECTION_WITHIN` for an election in flight before it decides (`update_apply::window_holder`); the one exception is the run at logon that did nothing a person is owed a window for. The applier retries a journal write refused because another program holds `journal.json` open for up to ten seconds (`update_apply::write_journal`, `JOURNAL_HELD_WITHIN`, 0.4.8 E4), and, since T-UPDATE-MOVE-HELD-RETRY, each move of the flip and of its rollback that another program's hold of the member refuses, for the same window per move (`update_apply::move_held_within`), each refused round one line. **Since 0.4.8 E1 a journal the rescue build cannot read whole — or whose file cannot be read at all; only one that is not there is absent (`update_txn::sight_of_read`) — is left as it is** (`update_txn::sight`, each reader's row of `update_txn::Role::beyond`): a lock holder stands aside (`Ended::StoodAside`: nothing recorded, removed or ended, the lock let go; at logon no window owed), and the start it leaves with is what an unknown live set opens — on Windows the rescue copy with `--update-failed`, on macOS a held-writes trial of the transaction the envelope names (the installed build with `--update-failed` when not even the envelope reads), over a home it does not recover the installed build with `--update-failed` — never the installed build plainly. **Since 0.4.8 E3 a person's start a recovery defers is carried**: where it starts nothing because another process opens the window (`Recovered::deferred_to`, an `update_apply::Ahead`: the applier the mark names, an election in flight, a holder that kept the lock through its wait, a trial that runs, a Folio that holds the data directory), the door waits while that party is on its way — no longer than its road's `old_within` and trial deadline — and hands the `--then-launch` line's request (`launch_wire::carried`: folder, profile, switches, origin, no report) over the launch wire to the Folio that holds the data directory (`update_apply::carry_the_start`, through the world's `carry`; `launch_wire::hand_over_carried`, the client's one conversation, from the door's worker); not taken within 20 s, the window stands as it is; no Folio 20 s after the party is done, the guard starts what the disk names with the line (`ExitGuard::owed_a_start`); taken, it leaves `Left::Carried`. A malformed line, and `--update-apply` where there is no applier: one line from `cli::update_door_refusal`, exit 2 |
| `--help` / `--version` / any parse fault | `cli::parse` | `report_at_the_front_door` |

**The update's frozen words** (`docs/plans/design/self-update-2026-09-16.md`
(b).1 F-8; v1 from 0.4.6, read by builds other than the one that wrote them;
none is in the usage block):

| word | where | written by | read by |
|---|---|---|---|
| `--update-trial <txn> <nonce>` — exact, two values, no `=` form | the ordinary grammar: `cli::parse` → `CliRequest::update_trial`, the values kept as text | the applier, starting the new build as the trial; since U-35, also the exit guard's one last trial after `TrialStarting` is durable | `update_startup::pass`, which makes it this start's trial when the journal's header names that transaction; a U-35 `TrialStarting` additionally requires its exact reserved nonce, with or without `--update-failed` |
| `--update-recover` | the rescue door above; spelled once, as `bt_platform::logon_hook::RECOVER_FLAG` | the logon entrance (`logon_hook::command`, U-22), and `--then-launch`'s writer | the rescue build (`update_recover`, U-22) |
| `--from-trial <pid>:<started>:<ready\|unready>` — after `--update-recover` (and its home) only, last, and never with `--then-launch`: the line is logon-shaped (0.4.7 U-37, design revision (h) H.4; the mixed line is refused) | `cli::update_door` (`UpdateDoor::Recover::handed_back`, `cli::HandedBack`) | a trial's watch handing its transaction back (`update_trial::hand_back`), only to a rescue build of 0.4.7 or later — an older one refuses the line | the rescue build, which ends that exact instance when it is unready, and counts it a candidate when it is ready (H.3) |
| `--then-launch <argument>…` — after `--update-recover` only, and last; everything after it is another start's command line, verbatim | `cli::update_door` (`UpdateDoor::Recover::then_launch`); in the ordinary grammar it is an unknown flag | an ordinary start that meets a destructive transaction (`cli::recover_command_line`, from `update_startup`; on macOS with the home named before it, U-29) | the rescue build, which starts the installed `folio.exe` with those arguments once the transaction is finished, so that start never sees the word (U-22); where it leaves the window to another process, it hands their request over the launch wire to the Folio that opens it (0.4.8 E3) |
| `--update-failed <journal>` — exact, one value, written first (U-29) | the ordinary grammar: `cli::parse` → `CliRequest::update_failed`, kept as a path | the macOS applier after a rollback, finished or not (`update_apply::failed_words`, through `open -n -a`), and the rescue build before a handed command line whenever the header's outcome is `rolled_back`; **on Windows since U-24** the applier and the recovery after a rollback, finished or not (`<install>\folio.exe --update-failed <journal>`), before a trial started over `Stuck`, and before the rescue copy they fall back to | `update_startup::pass`: the card from the header alone (`update_txn::after_rollback` → `update_job::Failure::RolledBack`, or `Incomplete` with the journal's folder; `Job::after_rollback`), read before a retirement removes the journal; past a `destructive` header whose outcome is `rolled_back` the start continues instead of handing itself back (`StartView::sent_by_rollback`); since U-29b past a `destructive` header of any outcome, with *Update incomplete.* (the recovery sends the word on its failure roads too), a trial's start included; since 0.4.8 E1 past a journal it cannot read whole, with the card of a newer Folio's unfinished update (`update_job::Failure::Newer`: the later build the header's `written_by` names, else *The update record cannot be read.*) |
| `--update-journal-held <error>` (0.4.8 E4) and `--update-held-file <name>` (T-UPDATE-MOVE-HELD-RETRY) — exact, one value each, after `--update-failed`; the second only with the first — alone it is refused by name (`CliFault::Unpaired`) | the ordinary grammar: `cli::parse` → `CliRequest::update_journal_held` and `CliRequest::update_held_file`, kept as given | the Windows applier and recovery's exit guard (`update_apply_windows::WindowsLeave`, `update_apply::HeldPast::words`) on a start sent to report, when another program held a file past the window: the journal (`journal.json`, its write given up) — the first word alone — or a member the flip or its rollback moves (its move given up) — both, the second naming the member. The writer and the build it starts are one build (the applier's own image, or the rescue copy, which is the old build's); a build that predates a word refuses it by name (`CliFault::UnknownFlag`) and is never sent it | `update_startup::pass` (`Start::journal_held`, `update_startup::HeldTold`): `update_job::Failure::JournalHeld { error, file, then }` over the journal's own failure — the card's heading *Another program held the update record open: <error>*, or, with a file, *Another program held <name> open: <error>*; across the launch wire as the keys `failed_journal_held` and `failed_held_file` |
| `--update-feed <file-URL>` — exact, one value (U-30b); typed by a person rehearsing an update, never written by a build | the ordinary grammar: `cli::parse` → `CliRequest::update_feed`, kept as text; the rescue build's doors, `attention` and `--uninstall-cleanup` refuse it (their grammars have no room for it) | the person running the clean-VM checklist (`docs/plans/release/clean-vm.md` §4.4, precondition 3; `scripts/release/cleanvm/updater/guest/keys.ps1`, its `launchfeed` step) | `main`, once the log is open: `update::use_feed` — the diagnostics line `update feed: <url>`; the check reads the feed's `releases.json` (`update::Feed` through `update::check_source`) and a press copies the offer's two files (`update_job::FeedCopy` through `update_job::transport_for`), both through `file_reads` on `Lane::Update`, never github.com. For this process only: no environment variable, no setting; what it writes is only whose answer it is, `update-check.json`'s `local_stamp` and `local_tag` beside the stamp and the tag its check wrote (U-42e), which the first ordinary start (no flag) reads to forget exactly those; a hand-over to a running Folio does not carry it. The checksum and the signer checks are unchanged, so a feed delivers only a build the same signer signed |

**U-35's pre-launch row (Windows).** `update_apply::ExitGuard` distinguishes an
OS process-creation refusal from a process that was created but never
acknowledged. Only when the primary new-image opening and the previous build's
rescue opening both return an OS error does `reserve_last_trial` take the
transaction lock and record `Moving → TrialStarting { nonce, began_ms }`; only
then is the same new image requested once more with both frozen words. The
reserved nonce (`update_txn::Phase::reserved_trial`) is then the one owner of
what is started: `update_apply_windows::opens_now` names it
(`Opens::LastTrial`), `update_startup::run_by` admits only it, and a start whose
rescue build is refused continues as it. That trial commits itself once ready
(`update_apply::commit_last_trial`: `TrialStarting → Committed` by
`LastTrialReady`, its own receipt read back under the transaction lock, naming
its pid and start instant); a recovery surveys the row before deciding — an
exact receipt/process becomes `Trial`, an unready handed-back instance is
ended, otherwise `RollbackIntent`. Since only `Moving` accepts `TrialPlanned`,
this exit road cannot reserve a second last trial. macOS holders never reserve
(`/usr/bin/open` reports no LaunchServices refusal).

**After the doors and the parse, the update pass** (`update_startup::pass`,
0.4.6 U-12): on the window thread in `Starting`, before `persist::storage_dir`,
settings, sidecars and `launch_wire::hand_over` (which takes the pass's
`Admitted`), a start holds its installation's `admission` shared for its
lifetime and reads the update journal's frozen header once (§5.1).

`attention` is checked seventh, above the panic-log hook and above anything that
could build a window, because the caller that matters most is an agent holding
an approval open. **One instance owns the data directory**
(`bt_platform::instance::claim_data_directory`, a named mutex or a file lock
keyed by that directory, held for the life of the process in `persist`'s claim
table; on Unix a `flock` on `<runtime>/<tag>.lock`, whose file the claim's drop
unlinks under the lock, and whose leftovers — empty, unheld, older than an hour —
each start sweeps on its `folio-claim-sweep` worker
(`instance::sweep_stale_claims`); the claim holds `sweep.guard` shared and the
sweep holds it exclusive one file at a time, so a claim never meets a file the
sweep is holding, U-43). Both guard locks are non-blocking: a sweep stops its
pass while a claim holds the guard, and a claim answers the transient
`ClaimRefusal::Sweeping` while the sweep holds it, so there is no owner-thread
wait. The table has two writers: `persist::is_writer_of`, which takes the claim
on the first ask and remembers a settled answer, but never `Sweeping`; and
`persist::adopt_claim`, which puts a claim already taken with
`persist::try_claim` (asks now, remembers nothing) into the same row before
anything asks — the updated build's road (`docs/plans/design/self-update-2026-09-16.md`
§C.7, R-3). A process that never has a window never writes the table (§4.2, *who may
take the data directory's claim*). A second process hands its argv down the launch pipe
(`launch_wire::hand_over`) and leaves through `bt_platform::leave_process`; what its
update pass sent it to report crosses with it (`launch_wire::Report`, U-36) and is told
to the running process's update job where the launch lands (`Job::told_by_a_launch`). The
running process may be another installed copy sharing the data directory: the
endpoint is keyed by the directory, and each end asks the kernel who the other is and
takes any process of this user whose image has Folio's file name (0.4.8 D3; on Windows
the client asks, on Unix both ends). The client asks first, before it writes a byte, in
one order for both arms (`bt_platform::launch_conversation`); on Unix a server that
refuses its peer holds the connection until the peer's first move, because Darwin
names a peer's pid only while the connection stands (T-LAUNCH-WIRE-PEER-READ). A hand-over that gives up — the wire's OS error,
the running Folio's answer, no endpoint — leaves one line in `diagnostics.log`
(`launch_wire::gave_up_line`, written by `main` once the resident run has opened the
log) and the start opens its own window.

### 2.2 The twenty-five kinds of child process

| kind | started by | note |
|---|---|---|
| `folio.exe --elevated-host <wire-version> <pipe-name> <parent-pid> <parent-start-id> <capability>`, elevated | `bt_platform::elevated_pipe::launch_elevated_host(&WorkerCtx, program, &ElevatedEndpoint)` — `ShellExecuteExW`, verb `runas`, `SEE_MASK_NOCLOSEPROCESS \| SEE_MASK_NOASYNC \| SEE_MASK_FLAG_NO_UI`, hidden, on a worker, after the attempt's pipe exists (T-ADMIN-2; no product caller until T-ADMIN-5) | Windows; one per elevated pane, headless; the launch keeps its pid and process handle, and the attempt's pipe admits only the client the kernel names with that pid (`ElevatedEndpoint::accept`, which also ends at once if that process ends); only `ERROR_CANCELLED` (1223) is a cancellation, every other launch failure is couldn't-start with the system's reason (`LaunchRefusal`); today the host authenticates and exits |
| `folio.exe --console-members <shell-pid>` | `bt_platform::foreground_program::foreground_program`, through `spawn_probe`, on `bt-foreground-program-worker` | Windows; waited for on that worker within the foreground observation's five-second bound; its per-probe kill-on-close job ends the helper tree on timeout, drop, panic or Folio exit; attaches only to the named pane shell's console, prints its member pids, detaches, and exits; failure is non-zero with empty stdout |
| `OpenConsole.exe`, the ConPTY host | the DLL's `ConptyCreatePseudoConsole`; extracted at build time by `crates/bt-pty/build.rs` | Folio never spawns it and holds no handle to it |
| the pane child — the shell or agent | `PtySession::spawn` → `CreateProcessW` with the pseudoconsole attribute | program chosen by `bt_pty::shell::resolve_default_shell` |
| the pane's grandchildren | whatever the shell leaves running | held in an unnamed job object by `Job::holding`, so closing the pane kills them |
| WebView2 browser, renderer, GPU, utility | the Edge runtime, from the one `CreateCoreWebView2EnvironmentWithOptions` (`bt_platform::webview::create_environment`), asked for by a page's `WebHost::request_environment` or, once per process on an idle turn after startup, by `bt_platform::warm_web_environment` (ticket 54) | nothing in that module blocks; that is its stated contract; at most one creation call in flight (`bt_platform::EnvironmentSlot`) |
| `com.apple.WebKit.WebContent` | `bt_platform::macos_webview::WebHost::request_controller` | main thread only, one per seat, never pooled |
| `folio.exe --from-explorer --cwd <folder>` | Folio's own COM server, in `explorer_menu::serve` | detached, never reaped — the one deliberately orphaned child in production |
| the rescue build, `<H>\<txn>\rescue\folio.exe --update-recover --then-launch <argv>` (macOS: the rescue clone's executable, with the home named after `--update-recover` since U-29; when it cannot be started, the start's own program with the same line since U-29b) | `update_startup`, through `quiet_command`, when a start meets a destructive update transaction (0.4.6 U-12) | detached, never waited on: the start that started it leaves at once; inert until a build writes such a transaction |
| the applier, `<H>\<txn>\rescue\folio.exe --update-apply <home> <txn> <nonce>` (macOS: the rescue clone's executable; the home named since U-28) | the quit's way out, on the storage worker (`update_handoff::perform`, through `quiet_command` by the absolute path the journal's header names), after `Handoff{nonce}` is durable and only after the quit's session landed (0.4.6 U-21) | detached, never waited on: O leaves by the ordinary path, still holding the transaction lock until it exits; a start that fails journals `Abandoned` and O leaves anyway; the `--update-apply` grammar is U-28's, for both platforms (on Windows its door is U-23's); inert until offers are on (U-31/U-32) |
| the installed `folio.exe` with the arguments an ordinary start handed over (after a rollback on macOS, `--update-failed <journal>` first; at login, that word alone once a rollback finished, U-29; since U-29b on macOS exactly one start after any recovery — the new build before `Committed` only after `--update-trial <txn> <nonce>`, the word whenever the header is still `destructive`) | `update_recover::run`, through `quiet_command`, when `--update-recover --then-launch` meets a transaction an ordinary start would not hand back (0.4.6 U-22) | detached, never waited on; never while the class is `destructive`, so it cannot hand itself back. Since U-23 also the Windows applier's start of the old build again, with no argument, after a revert (`update_apply_windows::apply`); since U-24 the Windows applier's and recovery's start of the old build after a rollback, with `--update-failed <journal>` first (and the handed arguments, for a person's start), by `update_apply::Opens` |
| the rescue copy, `<H>\<txn>\rescue\folio.exe --update-failed <journal>` and the arguments an ordinary start handed over — the old build, as an ordinary Folio | `update_recover::run_windows` and `update_apply_windows::apply`, through `quiet_command` — since U-24 only the fallback: the journal still `destructive` and the install folder holding neither whole set (a rollback that could not finish, or a layout that cannot be read); U-23 opened it for every still-`destructive` journal (0.4.6 U-23, U-24) | Windows; detached, never waited on; its own home (inside `rescue\`) holds no journal, so it cannot hand itself back; while it runs, `H\<txn>` cannot be deleted, which the next ordinary start retries |
| the trial, `<install>\folio.exe --update-trial <txn> <nonce>` | the Windows applier (`update_apply_windows`'s `Machine::launch_trial`, through `quiet_command` by absolute path, 0.4.6 U-23), once per transaction after the moves; since U-24 also either Windows holder over a `Stuck` whose new set is installed (`--update-trial <txn> <nonce> --update-failed <journal>` and the handed command line, recorded as `RetrialBegan`) | Windows; detached, never waited on: its pid comes from the child and its start time from `GetProcessTimes`, both recorded in `Trial` (or `Stuck.trial`); a rollback stops it only through `install_flip::ask` |
| the uninstaller, `folio.exe --uninstall [--remove-data] --after-pid <pid>` (macOS: the bundle's executable) | a Folio's very last act after *Uninstall* on the Settings card, `uninstall::leave_armed`, through `quiet_breakaway_command` by `current_exe` (0.4.7 T-UNINSTALL-UX) | detached and not reaped, with all three standard streams the null device (`quiet_breakaway_command`), so it holds nothing in the data folder it may remove; it waits for the exact pid/start identity it is given (60 s) before cleanup. On Windows it asks for `CREATE_BREAKAWAY_FROM_JOB`; if the containing job disallows that, creation fails, the leaving Folio shows `standalone_alert`, and no uninstall is claimed |
| the remover — a native copy of the running executable checked as a regular, single-link file with the expected size and SHA-256, in a random account-owned directory below `%LOCALAPPDATA%\Folio-uninstall\` on Windows or a mode-0700 directory below `~/Library/Application Support/Folio-uninstall/` on macOS (`uninstall::REMOVER_HOME`, beside the data folders and inside none of them; the remover and a refused schedule both remove it once empty, `deferred_removal::retire_private`, and a purge takes what an ended remover left), run through the internal, undocumented `--uninstall-remove` door | `bt_platform::deferred_removal::schedule`, from `uninstall::remove_the_program` (0.4.7 T-UNINSTALL-UX rounds 2 and 6) | the scheduler waits only for a readiness-pipe acknowledgement and then returns “scheduled”; the remover outlives the door, waits at most five minutes for every `(pid,start time)` in the explicit list plus every process whose image identity is the installed `folio.exe`, retries held files with bounded backoff, and checks each named file's single-link size and SHA-256 by path immediately before each deletion attempt. Final accounting uses a fallible existence read: only confirmed absence is success, and the last error for every uninspectable remaining path is written to `result.txt` and shown through bounded `standalone_alert`. The path-based check/delete instant is not defended against a deliberately racing same-account process. It removes the install folder only if empty and its copied executable last. On Windows it also requests breakaway; a job that refuses it makes scheduling fail synchronously. If the remover is ended or power is lost, deletion can be partial and no final reporter survives |
| `powershell.exe` — the `$PROFILE` probe | `shell_integration::run_profile_path_probe` through `run_powershell_probe` and `spawn_probe`, in the current logon environment inside Folio (this process's own for the command-line removal verbs) | once per distinct program until an answer is held, which the edition observation then replaces at each Profiles-page visit; `POWERSHELL_PROBE_PATIENCE` — ended after five seconds without life, two minutes in all (a fixed sixty seconds for a removal); the whole contained tree ends with it |
| the resolved `powershell.exe` or `pwsh.exe` — the command-row parser probe | `shell_integration::run_parse_probe`, through `spawn_probe` on the existing `powershell-script-prepare` below-normal worker, in the current logon environment | at most three attempts per exact resolved executable and argv; the command text travels on UTF-8 stdin to a fixed `Parser::ParseInput` command, never on the probe's command line or environment; `POWERSHELL_PROBE_PATIENCE` ends the contained tree after five seconds without life or two minutes in all (a cold module analysis cache takes 22–46 s, working), and only a clean parse admits injection. Pending, invalid, failed and timed-out questions leave the row unchanged. A failure is unknown: a later birth may schedule the next background attempt but never waits for it; the per-key attempt limit prevents one child per birth |
| `cmd.exe /c "<copilot> --version"` | `attention_copilot::run_probe`, through `probe_output_with_raw_tail` (the `/c` string is passed as written), in the current logon environment | the first time the Agents page or the first-run card needs it, at every open of the Agents page, and when the program walk finds copilot elsewhere; one at a time, the requests made while one is out answered by one more, stopped at a 10 s deadline (T-FRESH-FACTS); the contained tree ends with the probe or Folio |
| `git` | `git::git_command`, always from `bt-git-worker`; `clean`, `diff`, `for-each-ref`, `log`, `rev-list`, `rev-parse`, `show` and `status` use `spawn_probe`; `add`, `branch`, `checkout`, `restore` and `tag` retain only the direct child | never from the window thread; one status costs three threads. The contained commands invoke no Git hook (`status` also forces `core.fsmonitor=false` and forbids optional index locks), so their whole process tree shares the deadline. `add` and `restore` can invoke `post-index-change`, `checkout` can invoke `post-checkout`, and ref updates can invoke `reference-transaction`; a process deliberately backgrounded by those hooks is a hand-off and may outlive Git. The closed subcommand policy refuses a new verb until its hook lifetime is decided |
| `explorer.exe`, the registered handler, Finder | `bt_platform::handoff` | fully detached: no handle, no wait, no kill |
| `defaults read -g AppleLocale`, `locale -a` | `bt_platform::read_system_locale_declaration`, through `probe_outputs_within`, on the locale cell's `locale-reading` worker only (`locale_declaration::LocaleCell`, T-OS-SIGNALS-MAC) | macOS; at launch, when the system says the locale changed (`NSCurrentLocaleDidChangeNotification`), and at a pane's birth while the newest reading failed and none is out; one reading at a time, requests made meanwhile answered by one more; both commands together within one 10 s budget (`LOCALE_PROBE_BUDGET`), the one still running then ended with its contained process group and the later one not started |
| `/usr/bin/codesign --verify` / `-d -r-`, `/usr/sbin/spctl --status` / `--assess` | `bt_platform::macos_identity` (0.4.6 U-16), through `spawn_probe`, for the updater's check of a copied bundle | macOS; worker only; each under a deadline (10 s to 120 s) and its whole process group is ended past it; called by the macOS Prepare (`update_prepare_macos::System::verify`, U-27) on the `bt-update-job` worker, for the mounted bundle and again for its copy in `stage/`; inert until offers are on (U-32) |
| `/usr/bin/codesign --display` / `--verify`, `/usr/bin/ditto` | `bt_platform::macos_update::rescue_clone`, through `spawn_probe` by absolute path (0.4.6 U-26) | macOS, worker only; each waited for within a deadline (60 s signing, 120 s copy) and its whole process group ended if it overruns, the refusal carrying the last 4 KiB of what it had said (0.4.8 E6); `ditto` only where `clonefile` cannot clone; since U-27 also `macos_update::copy_bundle` (`ditto <mounted bundle> <H>/<txn>/stage/<Bundle>.app`, 120 s) and `code_identity` (`codesign --display`); both called by the macOS Prepare on the `bt-update-job` worker |
| `/usr/bin/hdiutil attach -nobrowse -readonly -noautoopen -mountrandom <H>/<txn>/mnt <image>`, `hdiutil detach [-force] <mount point>` | `bt_platform::macos_update::{attach, detach, detach_all_under, with_image}`, through `spawn_probe` by absolute path, both paths resolved to absolute ones (0.4.6 U-17) | macOS, on the update job's worker only (each takes `&WorkerCtx`); attach within 120 s, detach within 30 s, each whole process group ended if it overruns; a detach refused as busy (exit 16) waits 2 s and forces once; every refused attach first detaches what the mount table lists under its mount directory; called by the macOS Prepare (`with_image`, U-27) and, for `detach_all_under`, by every road that deletes `H/<txn>` or the home: the Prepare's own abandonment and the job owner's sweep (`update_prepare_macos::clear`), a start's retirement or discard (on a `bt-update-sweep` worker the start does not wait for), and `--uninstall-cleanup`'s home row (a `folio-update-home-detach` worker it waits for) |
| `/usr/bin/open -n -a <parent>/<Bundle>.app --args --update-trial <txn> <nonce>` — the trial, through LaunchServices; and since U-29 the same `open -n -a` of the installed bundle again after a rollback (`--args --update-failed <journal>`) or a revert (no arguments) | the macOS applier (`update_apply_macos`'s `Machine::launch_trial`, through `quiet_command` by absolute path, 0.4.6 U-28), once per transaction after the exchange; since U-29b also the rescue build as recovery (`update_recover`'s `Machine::launch_trial`) over an exchange a dead applier left with the new bundle live, and either holder over a `Stuck` whose new bundle is live (`--args --update-trial <txn> <nonce> --update-failed <journal>` and the handed command line) | macOS; the relaunches are detached and never waited on; **the trial's launch is `open -n -W -a` since 0.4.7 U-38** (`update_apply_macos::open_trial`, held as a `Launch`): `open -W` returns when the application it opened ends, so a launch that exited with nothing seen ends the applier's wait at once; one ended by a signal is unknown and dropped (design revision (h) H.5); **`open` is a hand-off, deliberately not a contained probe** — what it starts must outlive the applier, so it is never in a group a deadline or the applier's exit ends, and a held `open -W` is bounded by the trial's watch, not a probe deadline (0.4.8 E6); the helper is ended by its own handle when the watch lets it go — an applier ended from outside leaves it waiting until that application ends; the trial's own pid is then found by the process list (`bt_platform::install_flip::running_from`) — **since 0.4.7 U-40 only the process whose arguments carry that launch's own words** (`install_flip::arguments_of`), or the one its receipt names, never one only because it started after the launch (`update_apply::launched_trial`) |
| the rescue build, `<H>\<txn>\rescue\folio.exe --update-recover --from-trial <pid>:<started>:<ready\|unready>` (macOS: the rescue clone's executable, with the home named after `--update-recover`) | a trial's watch, `update_trial::hand_back`, through `quiet_command` on `folio-trial-watch` (0.4.7 U-37, design revision (h) H.2 and H.4) — at 110, 220, 440 and 880 s of an undecided transaction, never while the recovery it started before still runs, only to a rescue build whose version (`VERSIONINFO`; `CFBundleShortVersionString`) is 0.4.7 or later | detached, never waited on; the trial never ends itself — the recovery that holds the transaction ends an unready one by its pid and start instant |
| `/usr/bin/plutil -extract CFBundleShortVersionString raw -o - <bundle>/Contents/Info.plist` | `bt_platform::macos_update::short_version`, through `quiet_command` by absolute path (0.4.6 U-27) | macOS, worker only (`&WorkerCtx`); within 10 s, ended by the pid it was started with if it overruns; the macOS Prepare's version check of the mounted bundle, its copy, and the running bundle; since 0.4.7 U-37 also `update_trial::rescue_version`, on the trial's `folio-trial-watch` worker, reading the rescue clone's version before a hand-back (H.4 A2) |

Children reached through `bt_platform::quiet_command_named` are named by an
absolute path resolved by `handoff::program_on_path`, never a bare name, so a
program sitting in the working directory can never run.

Machine probes then cross `bt_platform::spawn_probe`. On Windows the door
creates a per-probe job with `KILL_ON_JOB_CLOSE` first and then the child
already inside it (`PROC_THREAD_ATTRIBUTE_JOB_LIST` in an extended startup
information, Windows 10 1703; Folio's minimum is 1809), through its own
`CreateProcessW`: no process object of a probe ever exists outside its job.
Windows refuses the job list for a packaged app's executable (PowerShell 7 from
the Microsoft Store) when Folio is not packaged (`0xC0070005`; only that refusal,
any other start failure is returned as it is). That probe is created suspended in
a fresh job — the refused attempt leaves its job unassignable — then assigned and
resumed through the primary thread `CreateProcess` returned; if the assignment or
the resume is refused, the suspended child is ended and the start fails.
The door takes the program (an absolute path, as every door above resolves it;
a relative one is refused), the arguments (quoted as `std` quotes them, a raw
`cmd /c` tail given separately through `probe_output_with_raw_tail`), the
environment changes and the working directory from the caller's `Command`, and
the three standard streams from an explicit `ProbeStdio`. The child inherits
exactly those three handles (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`). Nested jobs
have been supported since Windows 8. **A probe that cannot be contained is
refused, never run uncontained** (0.4.8 E6): a job creation or configuration
refusal — for the first job or for the fresh one a refused job list needs —
fails the start before any process is created, and the caller's road says it as
that step's failure; the first refusal of a process is also said once in
`diagnostics.log` with its reason. macOS and Linux put the
child in a new process group before `exec`; a group that cannot be registered
for its guard is ended and reaped at once, and the start refused. Their guard observes the leader with
`waitid(WNOWAIT)`, signals and unregisters the group under the registry's one
lock, and only then reaps the leader, so a reused process-group id is never
signalled. A probe settles once: whichever of `try_wait`, `wait` or `kill` first
sees the leader exit does that and keeps the status, and every later wait
answers from it, as `std::process::Child` does, so poll-then-collect and
kill-then-collect are legal on every platform. Deliberate hand-offs above keep
using `Command::spawn` and are never given a probe guard.

**A probe's deadline has one owner** (G-SWEEP-048): `ProbeChild::wait_within` with a
`ProbePatience` — how long the probe may show no life (`quiet`) and how long it may run at all
(`budget`); a fixed deadline is the two equal. Life is the probe's processor time advancing
(`ProbeChild::processor_time`: its job's accounting on Windows, its immediate child's otherwise,
read on each 20 ms look the owner already made), so a PowerShell analysing a cold module cache is
waited for while it works, and one another program holds suspended is ended after the quiet period
with its contained tree. `ProbeWatch::look` is the rule as a function of the looks. When the probe
was silent and a thread of it is held suspended (`ProbeChild::suspended`: a suspend count above
zero on Windows, a stopped leader on Unix) the answer is `ProbeOverdue::Suspended`, and the
PowerShell probe owner writes "suspended by another program" to `diagnostics.log` — only when the
probe is suspended at two reads a fifth of a second apart (`ProbeChild::held_suspended`), so a
momentary suspension while a security product inspects it is not named. What life does not cover:
a probe stalled in I/O shows no processor time either — a module loaded from a network
`PSModulePath` that has stopped answering — and is ended after the five quiet seconds, as the fixed
deadline of 0.4.7 ended it.

**Not a child: the Windows identity check.** `bt_platform::trust` (0.4.6 U-15)
asks `WinVerifyTrust`, the time-stamp and chain calls and the package reader in
process; unlike the macOS check (`codesign`, `spctl` above) it starts nothing.

### 2.3 What is allowed to be orphaned

Each is a deliberate decision with a good local reason; stated together they are
a policy. The console host is outside the job object on purpose; grandchildren
are orphaned when `Job::holding` fails; the PTY writer thread is dropped and
never joined; a PTY reader past `READER_EXIT_BUDGET` is detached; teardowns
still running past `bt_pty::wait_for_retirements` are left running; the
`--from-explorer` child is never waited on; a browser that misses its exit
notification is ended by `leave_process`. **Anything allowed to outlive its
owner is counted by a ledger** — `Retirements::outstanding`, `Readers::inside`,
the video engines' outstanding count — so that "this may never come back" is a
number rather than a silence.

A machine probe is not in that set: no descendant may outlive its probe owner.
`ProbeChild` ends the Windows job or Unix process group on deadline, successful
wait, early drop and unwind. Output readers drain both pipes concurrently; once
the direct child exits, the owner ends descendants before collecting those readers,
so an inherited pipe cannot hold a no-deadline probe open. On Windows a probe's
child ends are inheritable while it is created, so a `Command::spawn` elsewhere in
Folio at that moment may inherit them; a probe's output pipe therefore ends when
its direct child has exited and the pipe is drained, never when the last holder of
its write end lets go. Windows closes job handles at process exit, a hard
termination included, and no child inherits one; a probe is born inside its job,
so there is no moment at which that close could miss it (but see below).
The Unix non-unwinding exit door holds the same registry
lock while it signals every group, then clears the registry before releasing it.

Two ends of Folio are outside that promise, and both are named rather than
counted. On Windows, a probe whose program is a packaged app's executable cannot
be born in its job, and a termination while `CreateProcess` is still returning it
leaves it suspended outside every job. On Unix, a `SIGKILL` or crash takes no exit
door, so the groups run to their own end; no Unix handle ends a process group when
it closes.

---

## 3. Crates and the layering rule

### 3.1 The graph

Twenty-two first-party crates under `crates/`, plus `vendor/alacritty_terminal`.
Three of them arrived on 2026-10-08: `bt-testpath`, which no shipped build
contains: it is every tested crate's dev-dependency and the optional dependency
of the two test-support features, `bt-pty`'s `test-shell` and `bt-platform`'s
`trust-harness`, and it depends on nothing; `bt-effects` (CC-3), layer 0; and
`bt-compose` (CC-6a), layer 6. `bt-render-probe` arrived on 2026-10-21 (A2p, the
thread-door note's revision (l)4), also layer 6: the headless render probe and the
read-back, whose GPU submissions are a tool's and not the product library's. Normal and
target-specific edges as the manifests declare them (2026-09-23; `bt-workbench`
2026-09-25; `bt-effects` and `bt-compose` 2026-10-08; `bt-compose`'s math edges
and `bt-term`'s last `bt-math` edge gone 2026-10-09):

```
bt-unicode      ← bt-transcript, bt-platform, bt-viewport, bt-render, bt-detect
bt-effects      ← bt-platform, bt-render, bt-math, bt-term, bt-mcp (itself: std and
                  web-time only; bt-app, bt-persist and bt-lint-probe name
                  it through bt-platform's re-exports)
bt-transcript   ← bt-doc, bt-detect, bt-viewport, bt-render, bt-term, bt-pty,
                  bt-platform
bt-doc          ← bt-detect, bt-viewport, bt-render, bt-term, bt-math, bt-compose
bt-layout       ← bt-app (itself: no dependencies at all; pure solver)
bt-workbench    ← bt-app (itself: no dependencies at all; its `bt-layout` edge,
                  §3.3's shrink-only exception, went with A4 on 2026-12-04)
bt-mcp          ← bt-app (itself: bt-effects and serde_json; MCP's JSON-RPC wire
                  and its loop, 2026-12-04, T-05-MCP-SERVER; layer 1 since its
                  reader took the worker's context, 2026-12-05)
bt-platform     ← bt-persist, bt-app, bt-lint-probe
bt-viewport     ← bt-render, bt-term, bt-compose, bt-render-probe
bt-detect       ← bt-term, bt-compose, bt-app (the preview reads `fence`, `table` and
                  `delimiter_is_escaped`: one grammar for a pane and a preview)
bt-math         ← bt-compose (not bt-term since CC-7: the host installs the
                  SVG codec into it)
bt-term         ← bt-compose, bt-app (bt-pty only as a dev-dependency, since
                  2026-09-21; bt-term's own tests name bt-compose as one, for
                  a real typesetter, since 2026-10-09 — the engine and its em
                  key through bt-compose's re-export)
bt-render       ← bt-compose, bt-app, bt-render-probe
bt-render-probe ← bt-corpus (bt-app only as a dev-dependency; itself: bt-render,
                  bt-viewport, wgpu and web-time)
bt-compose      ← bt-app, bt-corpus (itself: bt-term, bt-viewport, bt-render,
                  bt-doc, bt-detect, bt-math, unicode-width and web-time)
bt-pty          ← bt-app
bt-app          ← (nothing; the top)
```

`bt-winres` ← `bt-app` for SHA-256 alone (`bt_winres::digest`, the update pass's
image check, 0.4.6 U-12; it is also a build dependency, which is what it is for
everywhere else). `bt-corpus` and `bt-render-probe` are tools (no product crate depends on the
second; `window_waits_tests::the_probe_crate_is_outside_the_product_closure`); `bt-source` is read by tests only
(a dev-dependency of `bt-app`, `bt-layout` and `bt-render`). `bt-app` is the only crate that may ask
what platform it is on, and only in the files named by
`FILES_THAT_MAY_NAME_A_PLATFORM` in `main.rs`.

**`bt-effects` is the effect vocabulary every layer shares** (CC-3, design
T-COMPOSE-CRATE §2.3): `admission` — a thread's role, the window thread's phase,
the door registry as types, the admission and its `WaitToken`, the `WorkerCtx`
capability — and `file_reads`, the process-wide file-read ledger, both moved
whole from `bt-platform`. It is standard-library code with no platform `cfg` and
no first-party dependency, so it sits at layer 0; `bt-render`'s public API names
`WaitToken`, which is why the vocabulary has to live below `bt-render` rather than
behind an adapter. **What `bt-platform` still owns of it:** the thread door
(`spawn_at_priority`, `spawn_at_priority_with_stack`), which sets the platform's
scheduling band and then calls `bt_effects::admission::lend_worker`, the one
role-entering function, public for the door alone; and the re-exports
`bt_platform::admission` (the vocabulary and the door) and `bt_platform::file_reads`,
so every path through `bt-platform` still resolves. `bt-render` and `bt-math` have
no `bt-platform` edge since CC-3, and `bt-term` none since CC-4 (§3.2). The
window-waits source guard holds `bt-effects` to starting no thread, waiting on
nothing, naming the file system and the environment only inside `file_reads`, no
standard-library clock and no `bt_platform` (§5.1).

**`bt-compose` is the order a pane's frame is made in** (CC-6a, design
T-COMPOSE-CRATE §3.2): `project` (refresh the projection, build the frame, file
the paths it printed — it schedules nothing), the hold's request read beside
it, `schedule` for a frame that is not held, `deadlines` and `advance` (a
synchronized update that ran out is committed, then live rows that settled are
advanced), `acknowledge` at the publish boundary, and `seat_frames`, the draw
list a present is handed. It sits at layer 6, above every crate it orders
(`bt-term` 4, `bt-render` 5) and below the host that lends it sessions and
views; `bt-app` and the tools moved up to 7. It has no direct effects: it reads
no file, environment or clock, waits on nothing and starts no thread
(`bt-app`'s window-waits guard reads it, §5.1). **What `bt-app` still owns of
the frame path:** the pending slot and the unchanged-frame skip, the "a picture
is already on the glass" half of the hold, the decoration lane and its
dispatch, present admission and the GPU context, the retry that files a frame
back after a failed present (without acknowledging it again), the perf traces,
hover marks, notices and the IME, and the synchronized-update loop's title
evidence.

**Composition owns math execution** (CC-6b, design §3.4 D-15). `typeset` — with
`render_detection_task` and `render_live_detection_task` beneath it — is the one
place a terminal formula becomes a raster: the render key at the pane's em, the
inline composite with each run fitted to its row or left at its source, and the
empty raster a proven table comes back with. It moved out of `bt-term`
verbatim; `bt-term` files the task, settles a live task's band
(`extend_live_task_band`) and reads its logical line
(`live_snapshot_logical_line_text`), and judges the answer, and runs no engine
for a formula any more; since CC-7 it names `bt-math` nowhere (§3.2,
structural-debt D-15). **`pump`** is the bounded step for
a host with no lane of its own: it takes at most `Budget::tasks` decoration
tasks and answers each through the host's `Executor` (`math`, `table`, `image`,
`scale`, `verify`), giving every task taken one terminal completion — the
executor's answer, or for an `Outcome::Declined` the declined completion of its
kind (`MathRenderError::HostDeclined`, `InlineImageDecodeError::HostDeclined`,
`decline_inline_image_scale`, `decline_path_verification`), which is final: the
session shows the source text. It never blocks and never spawns; its
`PumpReport::more_pending` reads `DualPlaneSession::outstanding_decoration_work`.
`bt-app` does not call it: its lane is its executor (§5.1).

**`bt-math` owns its Typst font book, and the book is a per-target policy** (CC-9,
design T-COMPOSE-CRATE §4). Measured 2026-10-15 on typst-assets 0.15.1: Typst sets
every run of every formula in New Computer Modern Math **Book** (weight 450), and that
face alone draws the README's transform and the corpus pixel for pixel as the
seventeen-face book does (`the_math_book_face_alone_draws_the_corpus_as_the_desktop_floor_does`);
the Regular (400) and Bold (700) faces of the same family are never selected. A render
costs 9–14 ms in the test profile with either book.

| | Desktop (Windows, macOS) | Browser (`wasm32-unknown-unknown`) |
|---|---|---|
| Constructor | `MathEngine::new()` | `MathEngine::with_faces(faces)` (also on the desktop, where tests use it); a list without New Computer Modern Math — an empty one included — is refused with `NoMathFace`, never built into an engine that sets blank formulas |
| Faces compiled in | typst-assets' seventeen: Libertinus Serif ×6, New Computer Modern Math ×3, New Computer Modern ×4, DejaVu Sans Mono ×4 — 9,683,068 bytes (`typst-kit-embed-fonts`) | none: `typst-as-lib` is taken without `typst-kit-fonts`/`typst-kit-embed-fonts` for wasm32 (`crates/bt-math/Cargo.toml`); the wasm32 gate refuses a graph that turns typst-assets' `fonts` on |
| Faces at run time | the seventeen, then every face the machine has installed (one scan, on the file-read ledger's `Fonts` lane) | exactly the faces the host hands in, in its order; the website hands New Computer Modern Math Book (1,432,068 bytes) |
| The floor | kept: the math family is on every machine, and the other sixteen faces claim characters the math face lacks before any installed face is asked — DejaVu Sans Mono draws ☃ and Ж (`a_character_no_face_draws_is_refused_by_name_never_drawn_as_tofu`) | removed: the host's faces are the whole book |
| Fallback order | the math family first (the template names it); for the characters it lacks, `covering_families`' cover of every family in the book — embedded and installed — that claims one | the same rule over the host's faces |
| A character no face draws | the formula is refused by name — `MissingCjkGlyph` for an ideograph, `MissingGlyph(c)` otherwise — and stays as the text the terminal printed; never a `.notdef` box, never a dropped symbol (`a_character_no_face_draws_is_refused_by_name_never_drawn_as_tofu`) | the same refusal; with the math face alone that is every CJK, Cyrillic, dingbat and emoji character in a formula |
| SVG documents (`rasterize_svg_document`) | resvg with the machine's installed faces | no faces: a browser has none to scan, so an SVG's text draws nothing; the host decides which codec it installs (CC-7) |
| Depth limit and stack | `MAX_NESTING_DEPTH` 256 against `MATH_WORKER_STACK_BYTES` (16 MiB), the stack of the one thread the renderer runs on (`bt-math-worker`); the deepest admitted formula of the eighteen shapes needs at most 1.88 MiB in release (environments in environments), 1.76 MiB in the test profile and 6.16 MiB unoptimised, and the suite holds the test profile to a quarter of the stack (`MATH_STACK_HEADROOM`) and every build, an unoptimised one included, to the whole stack, each shape in a child process (the Mac gate and every typst / mitex bump run it at `opt-level = 0`, which is what `cargo run` builds) | the same limit; the glue links with `-zstack-size` equal to `MATH_WORKER_STACK_BYTES` for the shadow stack, and the browser's own call stack is the browser smoke's measurement — if it overflows, a Web Worker or a smaller wasm limit is the owner's choice |

The library crates below `bt-app` that a browser build will reference —
`bt-unicode`, `bt-transcript`, `bt-doc`, `bt-layout`, `bt-viewport`,
`bt-detect`, `bt-effects`, `bt-math`, `bt-render`, `bt-term` and `bt-compose` —
check for `wasm32-unknown-unknown` in CI (`wasm-lib-check`, `scripts/ci/check-wasm-lib.ps1`,
which holds the list).

### 3.2 The three questioned edges, and their disposition

**`bt-pty → bt-term` — hygiene, not an inverted layer.** Production `bt-pty`
never names `bt_term`; the uses are `#[cfg(test)]` oracles and the development
binary `crates/bt-pty/src/bin/bt-conpty-width-probe.rs`. It cannot simply be
demoted, because a `src/bin/` target links against the package's *normal*
dependencies and deleting the edge leaves a broken target.
`docs/plans/bt-app-split-prep.md` §8.1 lists three faithful alternatives — move
the probe into `bt-corpus`, which already depends on both; make the need a
feature; or accept and record the edge — and rules the choice a ticket of its
own, outside the preparation and outside the relocation commit. **Done
2026-09-21** (`21cf1ef8`): the probe lives in `bt-corpus`, and `bt-pty`'s
manifest names `bt-term` only under `[dev-dependencies]`.

**`bt-term → bt-platform` — gone (D-14, repaid by CC-4).** `bt-term` builds
without the platform layer (the owner's ruling of 2026-09-21), and since CC-4 its
manifest names `bt-platform` nowhere, not as a dev-dependency either:
`cargo tree -p bt-term -i bt-platform` prints nothing. Its four former product
surfaces are answered from outside. The read ledger is `bt-effects`' (CC-3,
§3.1). The other three are the host's, and so is the SVG codec that replaced
`bt-term`'s last `bt-math` call (CC-7, below):

- **The machine's names** (`bt_term::install_host_names`, read by
  `bt_term::local_host_names` when a working-directory report names a host) — a
  process-wide fact, one answer per process: the same names again are a no-op,
  different ones a panic, and a read before any installation panics in every
  build profile, release included ("host names read before the host installed
  them").
- **What a resample-pool thread runs first** (`bt_term::install_pool_thread_start`)
  — a process-wide hook, installed once; a host that installs no hook (a browser)
  gets a pool whose threads run none. This answer alone is optional: every host,
  a browser included, installs the names and the codec below.
- **The SVG codec** (`bt_term::install_svg_rasterizer`, a
  `bt_term::SvgRasterizer` — `fn(&[u8]) -> Result<SvgRaster, SvgRasterError>`,
  the two types `bt_doc::svg`'s) — what an inline picture whose bytes no raster
  container claims is handed to; `bt-app` installs
  `bt_math::rasterize_svg_document`. One answer per process: the same codec
  again is a no-op, a different one a panic, and a read before any installation
  panics in every build profile, release included ("the SVG rasterizer read
  before the host installed it").
- **The name a hand-off door would open** — not installed: `bt_term::verify_path`
  takes the resolver as a parameter, and its one product caller,
  `run_path_verify_worker`, hands it `bt_platform::resolved_for_a_door`.

`bt-app` installs the other three in one place, `host_answers::install`, called by
`main` right after the window thread is entered and before the event loop that
makes every session exists (pinned by
`host_answers::tests::the_host_answers_are_installed_before_the_first_session_can_exist`).
The development tools in `bt-corpus` that replay a pane's bytes install the same
answers first (`bt_corpus::install_host_answers`). A test process installs
`bt_term::TEST_HOST_NAMES` (`bt_term::install_test_host_names`): `bt-term`'s own
unit tests in the reader itself, every other test binary in the one function that
makes its sessions. Its unit tests install the test codec the same way, in the
codec's reader (`bt_term::test_svg_rasterizer`: one known document is one known
raster, every other payload is not a document); `bt-app`'s tests install the
desktop codec with the names (`host_answers::install_the_repeatable_answers`),
and `bt-compose`'s pump tests in the function that makes their panes. The tests that start a real shell through `bt_pty::test_shell`
— whose door reaches the platform layer — live in `bt-pty/tests`, beside the
transport they run on.

**`bt-term → bt-math` — gone (D-15, repaid by CC-7).** `bt-term`'s manifest
names `bt-math` nowhere, as a normal or a dev-dependency:
`cargo tree -p bt-term -i bt-math -e normal,build` prints nothing. The math data
types — `MathRenderKey`, `MathRaster`, `MathRenderError` and `MathFailureStage` —
are `bt-doc`'s (`bt_doc::math`, since CC-5): renderer-neutral, standard-library
types only, so `bt-term` files a render, carries its raster and records its
failure without naming the engine. `bt-math` re-exports the four at its root, so
every `bt_math::MathRaster`-style path still resolves; the two limits their
messages name (`MAX_NESTING_DEPTH`, `MAX_LAYOUT_CELLS`) are `bt_doc::math`
constants that `bt-math` asserts at compile time equal the limits it enforces.
Math execution is `bt-compose`'s (`typeset`, CC-6b), and the SVG raster is the
host's installed codec (CC-7, above), whose two types are `bt_doc::svg`'s and
re-exported by `bt-math` the same way. `bt-term`'s session tests that need real
rasters typeset through its dev-dependency on `bt-compose`, which names
`bt-math`: the default `cargo tree -p bt-term -i bt-math` (dev edges included)
prints that one path, and nothing else.

### 3.3 The dependency policy — this file is now its address

`docs/DESIGN.md`'s `## 8` heading was overwritten by commit `3d46a3e7`; its
one-paragraph body now dangles at the end of §7 and describes the vendored
terminal seam rather than the bar. Sixteen comment lines in four manifests —
the workspace `Cargo.toml`, `bt-app`, `bt-platform` and `bt-winres` — cite
"`docs/DESIGN.md` §8's bar" for a rule that has had no address since. The rule
those manifests actually practise, restated here from what they say:

1. **A dependency is a line somebody reads** — one in `Cargo.lock` and one in
   `THIRD-PARTY-NOTICES.md`. That line is the cost a new edge is weighed against.
2. **A dependency has to be worth more than the code it replaces.** `bt-winres`
   exists because two documented layouts of about two hundred lines were worth
   less than six packages and a build that has to find `rc.exe`.
3. **"No new package" is the strongest form of the bar** — naming a crate
   already in the lock file transitively costs nothing new, and that is the
   ground several dependencies were admitted on.
4. **Every version is pinned exactly**, with `default-features = false` and a
   named feature set, so that what is compiled is what somebody chose.
5. **The vendored terminal is a member, not a patch.** It stays in
   `workspace.members` at an exact version, checked by `cargo metadata` rather
   than by grep, because its upstream tests are the regression line for the
   patches.

**The layering rule, restated from what enforces it:**

- **`scripts/check-portable-core.ps1`** — twenty named crates (`bt-source`,
  `bt-testpath`, `bt-effects`, `bt-compose`, `bt-unicode`, `bt-doc`, `bt-detect`, `bt-layout`,
  `bt-persist`, `bt-winres`, `bt-math`, `bt-transcript`, `bt-viewport`, `bt-render`,
  `bt-render-probe`, `bt-term`, `bt-pty`, `bt-corpus`, `bt-workbench`, `bt-mcp`) name no Win32 outside a `#[cfg(windows)]` gate. Platform-specific code lives
  behind `bt-platform`'s interface. This is the cheap local substitute for a
  non-Windows compile; CI proves the same property by compiling on macOS and
  Linux. `bt_app::platform_gate_tests` alone owns the separate rule that only
  the files in `FILES_THAT_MAY_NAME_A_PLATFORM` may select a platform.
- **`bt_term::adapter_boundary_tests`** — `bt-term`'s `adapter` and
  `cell_capture` module trees may not name `bt_doc`, `bt_detect` or
  `bt_viewport`. The vendor seam answers "what did the terminal do", never
  "what shall we do about it". Its CI canary points the already-built test at
  a temporary copy of `bt-term`'s sources and plants the forbidden import there,
  so proving the guard can fail does not rebuild the crate it guards.
- **Adding an edge edits this file.** The direction is enforced by
  **`scripts/ci/check-crate-edges.ps1`** over
  `cargo metadata --no-deps --locked --offline`: every normal and build
  dependency between first-party crates, target-specific tables included, goes
  from a higher layer of `scripts/ci/crate-layers.tsv` to a lower one, and a
  crate missing from that table fails. The exemptions live in
  `scripts/ci/crate-edge-exemptions.tsv`, one row per edge with its
  `docs/plans/structural-debt.md` row; the list only shrinks against the merge
  base, and a row whose edge is gone or now goes down fails. It has no rows:
  the last, `bt-term → bt-math` (D-15), went with CC-7.
  Dev-dependencies are not layer edges: Cargo allows them in both directions,
  and `bt-platform`/`bt-pty` each name the other as one (`bt-pty` naming
  `bt-term` only as one is §3.2's repair of D-13).
- **`bt-workbench`'s entry, for that guard** (D-27 lands it; census-3 wrote it
  here because the guard does not exist yet —
  `docs/plans/design/ownership-census-2026-09-25.md` §5.4):

  ```
  bt-workbench   normal: none (the exception `Site.seat: SeatId` went when `Site`
                         named a session's child — D-1, A4, 2026-12-04)
                 build: none      dev: none
                 dependents: bt-app only
                 never: bt-app, bt-platform, bt-render, bt-term, bt-pty, winit,
                        any platform crate
  ```

  Tests that join the ledger to `bt-term`'s parser therefore live in `bt-app`
  (`tests::the_bytes_of_a_standing_request_become_one_episode_charged_to_the_osc_lane`
  and its two neighbours), not beside the ledger.
- **`bt-mcp`'s place** (T-05-MCP-SERVER, 2026-12-05): layer 1 of
  `scripts/ci/crate-layers.tsv`, beside `bt-transcript`. Its one first-party edge
  goes down to `bt-effects` (layer 0) for `admission::WorkerCtx`: `serve_mcp`'s
  reader waits at the end for its writer, and that wait is a worker's door body,
  so the reader takes the worker's context. It names no platform crate and no
  `#[cfg]` arm, and starts no thread: the writer comes from the caller's spawner.
  Its one dependent is `bt-app`.

---

## 4. Ownership

### 4.1 Three owners — the ruled direction

**A session survives the disappearance or replacement of a view.** Today it does
not: `bt-app::main::ShellSession` holds process identity, launch profile, the
terminal session and the attention ledger *and* the viewport projection, the
fade clocks, `last_presented_frame` and `frame_image_references`.
`bt-app::main::create_leaf_session` resolves the shell, mints its capability,
starts the PTY, creates the `DualPlaneSession`, reads renderer metrics and
builds a viewport projection in one function, so a headless backend cannot reuse
the entry without answering questions that belong to a renderer.

The ruled split, preserving the existing implementations:

| owner | owns | today's anchor |
|---|---|---|
| **Session** | stable session identity and incarnation; PTY lifecycle; the actual launch profile, program, directory and namespace; the terminal parser and transcript; attention credentials, episodes, ordering and expiry | `bt-app::main::ShellSession`, `bt-term::session::DualPlaneSession`, `bt-pty::PtySession` |
| **Document** | editable content, revision, undo state, encoding, dirty status, disk baseline, recovery obligations | `bt-app::preview::PreviewBuffer` — already recognisably this |
| **View** | selection, scrolling, focus, layout, native resources, render caches, the last successfully presented picture | `bt-app::main::PreviewPane` — already closer to this than `ShellSession` is |

A view's inputs to a session are explicit: input commands, resize proposals,
seen observations, and actions that answer an attention request. **A view
disappearing must not implicitly mean the session ended.**

**Composition borrows both halves and owns neither.** The session
(`DualPlaneSession`) and the view (`ViewportProjection`, with the cell metrics a
frame is drawn at and the last presented picture) are owned by the host —
`bt-app`'s `ShellSession` today — and lent to `bt-compose` for one call
(`bt_compose::Pane`); nothing is kept across calls, so the session/view split
above can be made without touching it.

The entry that replaces `create_leaf_session` accepts these narrower objects.
If it accepts another wrapper holding `&mut App` and `&mut WindowRuntime`, the
must-read set has acquired a new name and nothing else.

### 4.2 The five ownership classes, one rule each

The process/thread survey lists twenty-two facts with more than one owner across
threads. They are **five different problems**, and treating them as one would
remove several sound designs. Each class has one rule.

| class | the one rule | anchors |
|---|---|---|
| **Observations of external state** | One service owns the accepted observation and its refresh policy, and nobody mistakes it for timeless external truth. | `DualPlaneSession::ask_about_reprinted_path` (a "yes" is deliberately retained) and `re_ask_about_link_target`; `profiles::title`'s cache; the legacy PSReadLine copy's one observation (`psreadline::legacy_copy_present`), published by its worker and read by the dialog, never asked of the disk by it |
| **Asynchronous publication and competing operations** | The target's owner allocates the operation identity and alone accepts a result against the current request; supersession is checked before one result can displace another. | `schemes::rescan`, `settings::MonospaceFamilySlot`, `explorer_menu::run_request`/`finish_job`, `profile_runtime::begin_enable`/`begin_removal` — four independent implementations. Standardise the contract; keep the differing operation policies |
| **Durability and external transactions** | Desired state, submitted state and durably acknowledged state are separately named facts, and one transaction owner advances each resource. | `persist::SessionWriter`, which already distinguishes sent from landed; `quit::Quit`, the quit transaction, whose two triggers are a person asking and the update's Restart (`quit::Reason`, U-21) and whose update's quit is answered only by the receipt for its own generation (`SessionStore::landing_of`); `profile_runtime::install_recorded`, which holds the marks lock across read, change and write; `update::begin`; `update_job::Job` (U-18), the one update job per process, whose immutable offer carries the transaction it becomes and whose progress is accepted only under that transaction; `update_prepare_macos` (U-27) and `update_prepare_windows` (U-20), the job's two drivers, which journal `Allocated` before they acquire anything, `Prepared` only after the staged copy is checked again where it lies, and clear whatever they gave up in the protocol's order (detach on macOS, `H/<txn>`, journal — `update_prepare::abandon`, shared) |
| **Identity, admission and lifecycle** | The lifecycle owner issues an epoch or an admission reservation; observers may advise but cannot prove future liveness. | `launch_wire::admit` and `hang_watch::window_thread_can_serve` — neither proves the next turn will happen — against the two that work, `LeafWake::rebind` and `WebMachine::on_controller` |
| **Projections, delivery and loss** | Every publication declares whether it is a latest value, a receipt, an observation or a loss-bearing stream, and the consumer may not promote it into another kind of fact. | `video::engine::Shared` (depth 1, newest wins), `file_reads::Ledger::rotate`, `attention_wire::park` (bounded, oldest dropped, counted), `trace_sink::Queue::offer` (drop on full and on contention, counted), `present_gate::PresentGate::presented` (a record of acknowledged presentation, not a rival authority over the renderer) |

Generations solve supersession. They do not solve durable writes, freshness
policy, lost messages or admission guarantees — which is why this is five rules
and not one.

**A single-owner observation born after the survey: how this copy was
installed** (ticket U-1, 2026-09-26). Owner `bt-app::install_channel`, which
derives it once at start on the `bt-install-channel` worker from the marker
(`folio-install.json` beside `folio.exe`; the attribute
`io.github.lulu-loopp.folio.install` on the macOS bundle), scoop's receipt
(`install.json` + `manifest.json`), the folder's owner, and on macOS Homebrew's
own Caskroom record — and holds
it in `install_channel::FACT`, never refreshed within a run. `classify` is the
one judgement: every failed read is `Channel::Unknown`. Two readers today,
both through the one accessor `install_channel::channel()`: the
`diagnostics.log` line, and `first_run` (U-3), whose Explorer row arrives on
exactly where the fact is `Managed { uninstall_hook: true }`
(`first_run::explorer_arrives_on`). The card is built on the window thread and
never waits on the worker: it waits one turn for a fact that has not landed —
the worker wakes the loop with `AppEvent::InstallChannelRead` after publishing
it — and then builds a missing fact as `Unknown`. The update job's
eligibility reads the same `FACT` (U-18, `update_job::Gathered::now`), and
waits for it rather than reading a missing fact as anything. Since 0.4.8 D2,
Homebrew's own record is sufficient to make a macOS copy Homebrew-managed:
`Fact::homebrew` / `install_channel::homebrew_record` use the Caskroom
attribute when it exists, otherwise the fixed
`/opt/homebrew/Caskroom/folio` and `/usr/local/Caskroom/folio` defaults, and
the installed version's `Folio.app` link must lead to the bundle. The job reads
it beside the channel through `install_channel::at_recorded_target()`
(`update_job::Gathered::recorded`), and the macOS Prepare asks again before
`Allocated`. The diagnostics line names `Homebrew record (attribute)` or
`Homebrew record (default prefix)`. No environment variable or `brew` process
is involved.

**The quit transaction gained a reason and a trigger: the update's Restart**
(ticket U-21, 2026-09-26; `docs/plans/design/self-update-2026-09-16.md` §C.3).
Owner `bt-app::quit::Quit`, unchanged; `quit::Reason` is `Asked` (the chord,
the menu bar's Quit, the system's quit) or `UpdateRestart { txn }`, written by
`App::restart_for_update` through the one door `App::ask_to_quit` and spent in
`FolioApp::begin_quit_if_asked` (`Quit::begin_for`). Every cancelable step runs
unchanged, the documents phase among them (T-QUIT-DOCUMENTS: a quit it cancels
gives the update up, `update_job::Abandon::DocumentsUnsaved`, and the quit the
card's choice asks for is a person's). What the reason changes: the write is a named generation the loop
waits for across turns (`SessionStore::hand_over_final` / `landing_of`, bounded
by `quit::UPDATE_RECEIPT_DEADLINE` as a clock on the turn, never a wait); a
Cancel, an incomplete save or a refused write gives the update up with the
quit, and a receipt that does not come in time gives up the update and not
the quit; only a landing hands the transaction on, at `QuitStep::Exit`, through
`update_handoff` on the storage worker; the job hears each answer on the window
thread (`FolioApp::deliver_the_quits_update_report`). **The readers that assumed
only a person quits**, now that a quit keeps its windows up and the loop turning
after the photograph: `launch_wire::admit`, refused from the photograph's own
arm (`launch_wire::set_admitting(false)`) and at every turn's head through
`Quit::admits_launches`, with parked requests left unopened while the document
is fixed (`FolioApp::settle_launch_requests`); and the restore card, neither up
(`Runtime::restore_card_is_up`) nor answered (`FolioApp::settle_restore_answer`)
while `Quit::document_is_frozen`, which is also the one door onto the session
document's rule (`App::record_session`) from the photograph on.

**Fact 10, the Explorer registration, gained a trigger: the start's renewal**
(ticket U-25, 2026-09-26; D-52 touched, not widened). Its writers were the
switch (`explorer_menu::request` → `run_request`) and the launch's move repair;
now every start of every copy also registers the `folio.msix` beside it again
when the registration it reads serves **this** folder (`same_path`,
canonicalised) and its version (`msix::PackageRegistration::version`) is older
than this build's four-part package version
(`explorer_menu::this_package_version`) — `explorer_menu::renewal_wanted`. It is
the same probe on the same `folio-explorer-probe` worker, under the same `BUSY`
latch as a press (a press holding it wins; the next start asks again), behind
the same trial gate (`explorer_menu::probe_at_start` asks
`update_trial::defer(Writer::ExplorerRepair)`), and it never creates or
retargets a registration. Readers that assumed the old set of triggers: the
Explorer row (`explorer_menu::row_description`), which now also shows a refused
renewal in the words a refused registration has (`renewal_line`), and the
cached `PackageState` (`state()`), which the probe writes after a renewal as it
did after a repair; `diagnostics.log` gets one `BT_EXPLORER_PACKAGE renewal:`
line per start.

**Who may take the data directory's claim** (ticket B-EXPLORER-CLAIM,
2026-09-27; class *identity, admission and lifecycle*). The claim table
(`persist::is_writer_of`, `persist::adopt_claim`) is written only by the
process that will be the resident Folio: `main`'s `is_writer_of(&storage)`,
and before it `update_trial::take_the_claim` for an update's trial.
`is_writer_of` asks the kernel without waiting; `ClaimRefusal::Sweeping` is
transient, follows the existing hand-over road, and is not written into the
table, so the next writer question asks again. A process
with no window never asks it: `--explorer-command` (`explorer_menu::serve`) and
the front door's refusal (`say_at_the_front_door`, which carries `--version`
and `--help`) read their language through `explorer_menu::door_language` →
`persist::SettingsStore::peek_language` over
`persist::storage_dir_as_it_stands()` — bytes on the settings lane, no claim,
no folder made or moved, no refused file kept. `--uninstall-cleanup` takes the
kernel claim outside the table (to refuse while a Folio runs) and lets it go
when it exits, and so does `--uninstall`, which reads its language through the
same `peek_language` over its own data roots (0.4.7 T-UNINSTALL-UX); the update doors (`--update-apply`, and `--update-recover`
through the macOS applier's steps) ask only through `persist::try_claim`,
which remembers nothing, and let go at once. `attention`,
`--remove-shell-integration` and `--remove-explorer-menu` never ask.

### 4.3 The `Deref` trap

`main.rs` declares `impl Deref for Runtime<'_>` and `impl DerefMut for Runtime<'_>`
with `type Target = TabState`, resolving through `active_item`/`active_item_mut`
on the active tab. **Any method may therefore reach the active tab with no
`self.window.` prefix at all.** Two consequences a ticket must respect:

- A census or grep that reads `self.foo` inside an `impl Runtime` method as a
  field of `Runtime` or `WindowRuntime` is wrong for every field that belongs to
  `TabState`, and wrong in the direction that makes `Runtime` look like the
  owner of state it only borrows. Every `self.` access must be resolved to
  `Runtime`, to `WindowRuntime`, or through `Deref` to `TabState`. Since
  0.4.6 census-1 that resolution is `bt_source::FieldCensus`. The query writes
  its inventory and sites reports under `target/`; the committed surfaces are
  only `docs/plans/design/ownership-census-unknowns.tsv` (unresolved sites,
  whose whole rows only shrink, with multiplicity, against the merge base) and
  the hand-edited `-annotations.tsv` (the class and proposed owner of every
  proven multi-writer fact). `bt-source`'s `census` test refuses a new unknown
  and a multi-writer fact with no annotation row;
  `scripts/ci/check-census-unknowns.ps1` refuses an unknown row added against
  the merge base and an annotation row added there that names no owner or says
  "proposed". Which module writes a fact, once it is single-writer or already
  annotated, is report data: a second writer in the same module, or a sole
  writer that moves, changes no committed file.
- `Runtime` grants every one of its methods mutable access to both `App` and
  `WindowRuntime`. Moving those methods into `runtime/*.rs` does not narrow
  that access. The file move is navigation and merge relief; it is **not** an
  ownership change and must not be reported as one.

The three hub fields — `tabs`, `active_tab`, `window` — are the document model.
No boundary that leaves them on the far side of an interface will hold, and no
interface that hands a subsystem `&mut tabs` is a boundary.

### 4.4 Facts born with one owner (0.4.6)

A fact a ticket creates is written here with its owner, so the census of §4.2
does not have to find it later.

| fact | owner | who writes it | class (§4.2) | status |
|---|---|---|---|---|
| **PowerShell command-row parse answers** — `Pending{attempt}`, `Valid`, `Invalid` or `Failed{attempts,failure}`, keyed by the already-resolved executable and exact argv | `shell_integration::PARSE_ANSWERS`, one process-owned mutex/map | Startup and every `ProfilePrograms` refresh enumerate the current profile rows and admit new questions; the existing `powershell-script-prepare` below-normal worker installs the script and asks each target host. A birth reads the cache and, after a failure, may atomically claim the next of three attempts and hand it to that worker; it never waits or runs the probe itself. Settings only reads. Editing a row makes a new key and question, while the old answer may still serve an unchanged row | process cache: one worker writer, read by birth workers and the window thread | 0.4.7 T-INTEGRATION-INJECT-3 round 2; no new spawn site or window wait |
| **the update check's state** (fact 11: its memory, file and claim) — `update-check.json` v2 (`checked_at_ms` — the last answer — and T-UPDATE-DAILY's `attempted_at_ms` — the last request that got none, written only when non-zero —, `latest_tag`, `seen_tag`, `skipped_tag`, and U-42e's `local_stamp` / `local_tag`: whether the stamp and the tag came from an `--update-feed` check, each on its own, written only when true), this process's copy, and `update-check.lock` | `bt-app::update::OfferState`, one per process (`update::OWNER`); every change is `OfferState::transact`, one mutex held across read, change, atomic write and publication; the first open window's application-clock turn alone calls `update::advance_schedule`, which asks the same owner and books the next look | the check's `bt-update-check` worker (after the request: an answer with its stamp, or a refusal's `attempted_at_ms` — never holding the lock across the request); the window thread's `answer_mark` (`seen_tag`); **Skip** (`OfferState::skip`: `skipped_tag` and `seen_tag`), a new writer with no caller until U-19; **an ordinary start** (`OfferState::load_for` without the feed: `forget_a_local_answer` clears a feed's stamp and tag, in memory at load and on the disk at its first write — U-42e, a new writer). Readers: the automatic schedule (`OfferState::schedule`, whose daily decision remains `due`), the gear (`gear_mark_is_lit`), the General row and — while an update is offered — the About page's `Version` row (`update::offer`, T-GEAR-MARK-LANDS), all through `should_offer`, which compares a skipped tag by precedence and reads the switch the owner is told of | durability and external transactions | 0.4.6 U-6: one owner in this process; another process on the same data directory is kept from *asking* by the claim, not from writing. T-UPDATE-DAILY: the check is owed when both stamps are a day old (`update::owed`), so a refusal is the day's attempt across processes without moving the answer's stamp; this process also bounds its retry in memory for a write that did not land |
| **the installation's transaction** — the update journal `H\journal.json`, its frozen header `{v, txn, rescue, class, outcome}` (`outcome` — `none`, `committed`, `rolled_back` — added before v1 shipped, coordinator ruling 2026-09-27, U-13) and, since 0.4.8 E1, the writer's version `written_by` (every writer stamps its own; optional on read, still v1, ignored by 0.4.6 and 0.4.7; attribution only — it words the card of a journal a build cannot read whole and changes no action; `txn`, `rescue` and `written_by` are the envelope every later header keeps, and every production read goes through `update_txn::sight` or `receipt_sight`; since 0.4.8 E1-a2 every product read of either is made by its `update_txn::Role` and is a row of the call-site registry `update_txn::parse_sites`, a guard over `bt-source`'s product view, so a read outside it fails the tests), the trial's receipt, and the member inventories; the body's `RolledBack { untried }` and `Retired { outcome, untried }` (U-42a: no trial of the new build was ever begun; written only when true, so a journal of an earlier build reads as `false`) | `bt-app::update_txn` (pure: `Header`, `Phase` and `next`, `JOURNAL_WRITERS` and `EFFECT_RIGHTS`, `decide`, `at_start`, `Receipt`, `Inventories`, and `Home`, the locator — `Home::of` from the running executable, and on macOS `Home::for_bundle` from the bundle's path alone, `<parent>/.<Bundle>.folio-update/` with each transaction's `stage/<Bundle>`, `rescue/<Bundle>` and `mnt/`, U-12 and U-26) | O (the running build and its in-app job) writes `Allocated`, `Prepared`, `Handoff` and O's `Abandoned`; only the transaction-lock holder (the rescue copy of O, as applier or recovery) writes every later phase, and `Committed` only on N's receipt while the journal says `Trial`; N writes only its receipt (`docs/plans/design/self-update-2026-09-16.md` revision (b), §(b).2), and only while the journal, read whole at the write, is its transaction's in a phase the rights table grants it — `Moving`, `TrialStarting`, `Trial` or `Stuck` (0.4.8 E6, `update_trial::write_receipt`). **Since 0.4.7 U-37** (revision (h)): the receipt carries the optional `started` (still v1; a 0.4.6 reader ignores it), and N writes it through two writers of the same bytes, create-new — the storage worker, and after a refusal the trial's watch again (`update_trial::Gate::write_owed_receipt`); a lock holder may record a trial it did not start (`TrialBegan`/`RetrialBegan`), only one whose receipt names it exactly by pid and start instant (`update_apply::survey`, `adopting`), and before `decide` — in `settle` and before a `Stuck` retrial, whose deferral is then the road's end — it defers (`Ended::Deferred`) beside any other process of the new build, a held or unaskable data claim, a process list it cannot read, or a transaction folder `H\<txn>` whose receipts it cannot list (`update_apply::before_deciding`) | durability and external transactions | 0.4.6 U-20: the Windows Prepare (`update_prepare_windows`, the job's Windows driver, on the `bt-update-job` worker) is O's writer of `Allocated` (the old shipped list, `Layout::Members`, and the rescue path `H\<txn>\rescue\folio.exe`), `Prepared` (the inventories O measured under the lock — old shipped, present by digest, new — through `Journal::prepare_with`) and its own `Abandoned`; its staged set is `H\<txn>\set\` and its rescue a copy of the running executable (`Home::members_folder`, `Home::rescue_copy`), everything inside the install folder; the launch pass (`update_prepare::at_launch`, W1's sweep, W2's count and its discard at 2) is now shared with macOS, and the Windows resume's revalidation is `update_prepare_windows::revalidate`. 0.4.6 U-27: the macOS Prepare (`update_prepare_macos`, the job's macOS driver, on the `bt-update-job` worker) is O's writer of `Allocated` (the running bundle's identity and the offer's version, `Layout::BundleIntent`), `Prepared` (both identities, `Layout::Bundle`, through `Journal::prepare_with`; since 0.4.8 E6 only after the staged bundle and the rescue clone are on the medium, every file and folder `F_FULLFSYNC`'d in post-order by `bt_platform::macos_update::make_durable`'s exhaustive walk, every listing, entry or flush failure refusing the step) and its own `Abandoned`; it clears what it gave up — every image under `H/<txn>` detached, then `H/<txn>`, then the journal — and so do the job owner's launch pass (`at_launch`: M1's sweep, M2's count and its discard at 2) and the resume's revalidation; the rights table grants O `DetachMount`/`DeleteTxnDir`/`DeleteJournal` in `Allocated` and `Abandoned`, and an ordinary start `DetachMount` wherever it deletes `H/<txn>` (`StartAction::Retire`/`Discard`). 0.4.6 U-21: O's `Handoff{applier}` is written at the quit's way out, durably through `install_txn::durable_write` on the storage worker, before the applier starts (`update_handoff`); the O-authored event `ApplierNotStarted` (`Handoff` → `Abandoned`, terminal, outcome `none`) records a start that failed. 0.4.6 U-28: the macOS applier (`update_apply_macos`, the rescue clone as `Actor::Applier`, holding the lock from O's exit on) writes `Armed`, `Moving`, `Trial`, `Committed`, `Retired{Committed}` (the journal then kept for the trial's watch), `Reverted` (→ `Prepared`), `RollbackIntent`, and its own `Abandoned` through the new applier event `OldStayed` (`Handoff` → `Abandoned`: the old build did not let go of its claim within the wait); each through `Journal::advance`, `may_record` and `install_txn::durable_write`, each effect through `may`. 0.4.6 U-29: **(c′) the rollback** — the applier after `RollbackIntent`, and the rescue build as recovery (`update_recover` → `update_apply_macos::recover`, `Actor::Recovery`, from the LaunchAgent at login or from an ordinary start's hand-over) — writes `RolledBack`, `Stuck` (now `Stuck{trial, last_error, attempts}`: at `STUCK_ATTEMPT_LIMIT` = 3 `decide` answers `GiveUp` and nothing more is tried) and `Retired{RolledBack}`, the journal then kept for the relaunched build, which reads its header (`--update-failed`, `update_txn::after_rollback`) and retires it; recovery also finishes a `Committed` retirement (M11). 0.4.6 U-29b: **(c′) the recovery finishes every phase** — the rescue build as `update_txn::Asker::Rescue` writes `Reverted` over `Handoff`/`Armed` (as `Actor::Applier`) and `Moving`, **writes `Trial`** (`TrialBegan`'s authors and `JOURNAL_WRITERS` gain `Actor::Recovery`) over an exchange a dead applier left with the new bundle live, `Committed` on a found receipt, and — as the applier does — the new `RetrialBegan` (`Stuck` → `Stuck`, `Stuck.retrial`) when it starts the new build as a trial over a `Stuck` whose new bundle is live; `next` takes that trial's receipt from `Stuck` to `Committed` (the one road besides `Trial`'s). Readers that assumed the old sources: the ordinary start (the word `--update-failed` now continues past any `destructive` header, and `after_rollback` answers *Update incomplete.* for all of them) and the trial's watch (`trial_sight` reads a `destructive` rollback as undecided; only a `terminal` class without `committed` ends it). Readers that assumed recovery wrote nothing: the ordinary start (a `destructive`, `rolled_back` header is continued past by a start sent with `--update-failed`, `StartView::sent_by_rollback`) and the trial's watch (unchanged: `rolled_back` ends it). 0.4.6 U-23: the Windows applier (`update_apply_windows`, the rescue copy `H\<txn>\rescue\folio.exe` as `Actor::Applier`, holding the lock from O's exit on) writes `Armed`, `Moving` (durable before the first move), `Trial`, `Committed`, `Retired{Committed}`, `Reverted`, `RollbackIntent`, and its own `Abandoned` through `OldStayed` and the new applier event `Unverified` (`Handoff` → `Abandoned`: the staged set is no longer what was verified, `update_prepare_windows::staged_as_verified`, before the entrance); the Windows recovery (`update_apply_windows::recover`, the same code as R) writes `Reverted` from `Handoff`/`Armed`, `RollbackIntent` from `Moving` and from an unanswered `Trial`, `Committed` and `Retired{Committed}`; the journal's recording, the claim wait and the wait from `Trial` to an outcome are shared with macOS in `update_apply`. 0.4.6 U-24: **(c′) the Windows rollback** — the applier (`Actor::Applier`, after it declared the rollback) and the Windows recovery (`update_apply_windows::recover`, now `Asker::Rescue` through `decide`, as `Actor::Recovery`) write `RollbackIntent` (from `Moving` and an unanswered `Trial`), `RolledBack` (the old inventory verified by digest), `Stuck{attempts}` (any failed step; at 3 nothing more is tried), `Retired{RolledBack}`, and — over a `Stuck` whose new set is installed — `RetrialBegan`, and `Committed` on that trial's receipt; the trial's wait (`update_apply::watch_trial`, `Trial` and `Stuck.retrial`) and stop (`update_apply::stop_trial`) are both platforms' now. Readers that assumed only a macOS holder wrote them: the ordinary start (a Windows start sent with `--update-failed` continues past the `destructive` header and raises the card, as on macOS) and the trial's watch (unchanged). 0.4.6 U-10: protocol only, no product caller; the journal, lock and entrance effects arrive behind their own doors in U-11, U-22 and U-26; since U-22 the event `Armed` carries `bt_platform::logon_hook::Armed`, made only after the entrance is written, flushed and read back, and refused when made for another transaction |
| **the transaction's adapter** (0.4.7 U-41a1) — whose road a transaction takes: the journal body's `adapter` (`update_txn::Adapter`: `Ours`, `Homebrew`, `Scoop`, `Winget`; written only when it is not `Ours`, so an ordinary copy's journal is 0.4.6's bytes and a body without it reads as `Ours`), and whether each adapter's road is built (`update_adapter::HOMEBREW_ROAD`, `SCOOP_ROAD`, `WINGET_ROAD`: Homebrew's on since 0.4.8 D1, scoop's and winget's off; `built_on`); and the manager's marks a transaction carries — the body's `marker` (`update_txn::Carried`: optional install-marker and Caskroom-attribute bytes; D2 records both, one or neither and carries only what existed) | `bt-app::update_txn` (the field, pure) and `bt-app::update_adapter` (the choice from the channel, `of_channel`, and the constants); each road finds the layout a journal names through `update_adapter::Layouts` and calls its points — `update_prepare_windows::PreparePoint` / `update_prepare_macos::PreparePoint` (Prepare), `update_apply_windows::ApplyPoints` / `update_apply_macos::ApplyPoints` (Activate forward and back, Prove) — each road's `Ours` today's code moved | O's Prepare alone, once, at `Allocated` (`Journal::naming`, from the channel the press read, `update_prepare_*::eligible`); every later phase carries it unchanged (`Journal::advance`, `prepare_with`); the applier, the recovery and the resume's revalidation read it from the journal, never from the channel (managed-update R2), and a journal naming an adapter this build has not built is refused before any point is called (`update_adapter::NotBuilt`) | a process fact of the transaction: one writer, set once | eligibility reads the constants (`update_job::Evidence::eligibility`: a managed copy whose adapter's road is not built on this platform keeps `NotEligible::Managed` and the row's **Copy**; the Prepares' road checks refuse it before `Allocated`), so a journal names `Ours`, or `Homebrew` on macOS (whose press records the attributes that exist, carried by every later phase and read by Homebrew's `Activate` and the resume's revalidation from the journal they already read); no door, phase, transition or writer right changes (`docs/plans/design/managed-update-2026-09-29.md` §1.1, revision (f)) |
| **the installed bundle (macOS)** — the `.app` at `<parent>/<Bundle>.app` that Launch Services and the Dock start, and what is in it | `bt_platform::install_flip` (the exchange) under `bt-app::update_apply_macos` (the applier) | the package manager or the person who put it there; **(c′) since 0.4.6 U-28, the applier**: one `renamex_np(RENAME_SWAP)` with `H/<txn>/stage/<Bundle>.app`, only while the journal durably says `Moving` (`update_txn::may(Applier, Swap, Moving)`), both bundles' identities checked against the journal first; **since U-29 the swap back** — the same exchange, by the applier or the rescue build as recovery, only while the journal says `RollbackIntent` or `Stuck` (`may(_, Swap, _)`), only while the live identity is the new one and `stage/` holds the old one (`update_txn::decide`), under exclusive admission, after the trial is stopped; the restored bundle is then checked against the rescue clone's own requirement before `RolledBack`. Readers that assumed only an installer changes it: a process running from it keeps its image (E-12: the kernel names it at `stage/` afterwards); `Home::for_bundle` and the ordinary start's admission read the path, not the contents | durability and external transactions | 0.4.6 U-28 |
| **the installed file set (Windows)** — the files `<install>\folio.exe`, `conpty.dll`, `OpenConsole.exe`, the command files and the rest the release manifest names, that a start runs | `bt_platform::install_txn::durable_move` (one `MoveFileExW(…, MOVEFILE_WRITE_THROUGH)` per file, never over a file, each folder flushed) under `bt-app::update_apply_windows` (the applier); `bt_platform::install_flip::held_open` is its process check | the package manager or the person who put it there; **(c′) since 0.4.6 U-23, the applier**: only while the journal durably says `Moving` (`update_txn::may(Applier, MoveOldOut / MoveNewIn, Moving)`), under exclusive admission, after every old file was found a regular file at its name and none held open; every old file present to `H\<txn>\backup\`, then every new file from `set\` in (`Inventories::forward_moves`), so after every move each old file is in exactly one of install and `backup\` and each new file in exactly one of `set\` and install (I1′); **since U-24 the rollback** is the second writer, by P or R only while the journal durably says `RollbackIntent` or `Stuck` (`may(Applier | Recovery, MoveNewOut / MoveOldBack, …)`), under exclusive admission, after the trial is stopped: every install file whose digest is a new member's to `H\<txn>\rolledout\`, then every old file back from `backup\` (`update_txn::rollback_moves`, reconciled by digest, never by the phase; a file at neither digest is never moved and the rollback is `Stuck`), so after every move each old file is in exactly one of install and `backup\` and each new file in exactly one of `set\`, install and `rolledout\`. Readers that assumed only an installer changes it: the ordinary start's admission and the trial read the path; a process running from an old file keeps its image, which is why the process check refuses one before any move | durability and external transactions | 0.4.6 U-23, U-24 |
| **this build may update itself** — the eligibility half of the owner's 2026-09-25 rule (signed *and* built with the flag); the signature half is not a stored fact but a read of the running file, `bt_platform::trust::running_capability(flagged)` (U-15), asked by the Windows Prepare | `crates/bt-app/build.rs` (`updater_flag`, deciding by `update_eligibility::decide`), read through `bt-app::update::eligible` | the build invocation only: `FOLIO_UPDATER=on` emits the cfg `folio_updater`, unset or empty emits nothing, any other value stops the build; set by `build-release.yml` on a `v*` tag or its `updater` dispatch input and by the macOS release build (`docs/RELEASING.md`), by nothing else | a compile-time constant: one writer, no runtime change | 0.4.6 U-8: read by `diagnostics::run_header` (`updater on`/`off`, checked by `smoke.ps1 -Updater` / `-ExpectSigned`); the update job (U-18) is its reader to come |
| **this start's trial** — the transaction and nonce of `--update-trial`, when the journal's header says the start is that transaction's trial (a destructive class naming the same transaction); and, since 0.4.8 E1, **this start's held writes** — the transaction a Windows start continued past because its rescue build could not be started | `bt-app::update_startup` (`TRIAL`, read through `update_startup::trial()`; `HELD`, read through `update_startup::is_held()` and `held()`) | `update_startup::pass` alone, once, at start, from the command line and the header; never changes in a run | a process fact: one writer, set once | 0.4.6 U-12 wrote it; U-13 made `update_trial` its reader (the write gate, the watch, the claim and the receipt), with the trial's installation home beside it (`update_startup::trial_home()`); 0.4.8 E1: the write gate also holds a held start's writes (no trial, no receipt, no watch, no release), and `shell_integration`'s trial script folder is named by the held transaction too |
| **the trial's held-back writes** — whether this process may write anything durable yet, which writers it held back, the copies of refused documents it owes, whether its claim was adopted and whether its receipt was handed over | `bt-app::update_trial` (`GATE`; every writer asks `update_trial::defer(Writer)`, a read asks `update_trial::keeping()`) | the writers themselves record what they held back; the trial's watch (`folio-trial-watch`, reading `H\journal.json`'s frozen header — `class` and `outcome` only — on `Lane::UpdateJournal`, and writing it never, **except U-35's reserved trial**, whose `update_apply::commit_last_trial` reads the whole journal under `H\lock` as `Role::LastTrialCommit` and records `LastTrialReady` from its receipt; since 0.4.7 U-37 also its receipt's retry — since T-TRIAL-RECEIPT-RETRY one ask at each of its turns, until the watchdog is spent (the reserved trial: while it asks to commit itself) — and its watchdog, which hands an undecided transaction back at most four times, never on an unreadable journal, and never ends its own process) decides it once — `Committed` releases the writers to the window thread (`AppEvent::TrialWritesReleased` → `App::release_trial_writes`, which runs each again), any other end drops them and keeps the gate shut. **Since 0.4.8 E1 the gate also holds a held start's writes** (`update_startup::is_held`): no watch reads its transaction, so nothing it held back is released, and its pending writes are dropped when it ends. **Inert outside a trial and a held start**: `update_trial::defer` answers `false` and records nothing. **(c′) — the gate is a new condition on each of these writers**, and every reader of their files meets it: `persist::storage_dir`'s move of the data folder (`Writer::DataFolderMove`), the stores' `create_dir_all` (`persist::make_data_folder`, `DataFolder`), `bt_persist`'s copy of a refused document (read with `Keeping::Owed`, `RefusedCopies`) and the carry pass's retirement of the older copies (`rejected_copies::run_rejected_copies_step`, the same writer, since 0.4.10 row 68f; and the window's copy-back card, which `FolioApp::adopt_carried` holds while the trial holds `RefusedCopies` — its Bring back and Keep current are writes — so the writer's release runs the member again and offers it then, since row 68d), `SessionStore`'s sentinel and hand-over (`Session`), the four document stores' request door, `document_request::DocumentState::send_owed` (`Settings`, `Keybindings`, `Profiles`, `Pins`; a released writer hands its document over conditional on the revision, so a hand edit made during the trial is not written over), `update::begin` and `OfferState::transact` (`UpdateCheck`), the carry pass's `$PROFILE` member `shell_integration::run_profile_lines_step` (the integration marks, `ProfileMigration`, since 0.4.10 row 68c; `begin_startup_migration` before it), `script_path` and `zdotdir_path` (`BashScript`, `ZshScripts`), `shell_integration::psreadline_module_for_birth` (`PsReadLineModule`), `explorer_menu::begin_probe`'s repair and renewal, the gate asked in `explorer_menu::probe_at_start` on the probe's worker (`ExplorerRepair`, U-25), and the toast identity in the desk's door, `<NotificationDesk as ToastDoor>::show` (`Notifier::register_identity`, `ToastIdentity`). Exempt, as F-7 says: `diagnostics.log` and the run's other accounts of itself (a hang report, the panic log); the data directory's claim and endpoints live in the runtime directory for the process's life | a process fact with one owner; its one decision is made once | 0.4.6 U-13 |
| **the update job** — this process's one offer (`{txn, tag, asset, hash_doc, to_version}`, minted once and never re-derived), its state (`Pending` until both the check has settled and the channel is read — and, since U-33, until the job owner's pass over a transaction an earlier launch left has landed — then `Idle`, `Available`, `Downloading`, `Staged`, `Verified`, `Quitting`, `Committing`, `Failed`, `Updated`), whether this launch has raised its one card, the window it is raised in, and the last eligibility answer | the application: `App::update_job` (`bt-app::update_job::Job`), not a window | the window thread only: `FolioApp::consider_update_offer` on `AppEvent::UpdateJobOffer` (sent when the check settles — `update::begin`, every road — when `install_channel`'s worker has read the channel, and when the launch pass lands); `Job::drain_progress` on `AppEvent::UpdateJobProgress` (a driver's reports, each named by the offer's `txn`; a report for another transaction or a cancelled job is dropped); `Runtime::apply_update_check` (the switch turned off puts an offer away and cancels a download); the card's verbs (`Job::answer_verb`, from `Runtime::answer_update_card`); the card moving to the next ordinary window when its own closes (`Job::hand_over`, from `FolioApp::settle_update_card` once a turn); the General row's `Restart to update` (`Job::reopen`); a trial's commit read by its watch (`Job::after_commit` on `AppEvent::TrialWritesReleased`, U-32). **Restart** (`Job::restart` through `App::restart_for_update`, U-21) and the quit's two answers, delivered on the window thread in the turn the quit moved (`FolioApp::deliver_the_quits_update_report` → `Job::apply`: `QuitAbandoned(Abandon)` back to `Verified` with the reason kept for the card, `SessionLanded` on to `Committing`); a driver's `Verified` report hands the job the staged transaction — home, journal at `Prepared`, the transaction lock — through `Poster::verified` (U-21's seam for U-20/U-27), held until the process leaves. It reads, never writes, the check's state (`update::job_evidence`, `None` until this launch's check settles), `install_channel::channel()`, `update::eligible()` and `update_startup::trial()`; eligibility is pure (`update_job::Evidence::eligibility`) | durability and external transactions (§4.2) | 0.4.6 U-32: **the macOS gate is on** (`OFFERS_ENABLED_MACOS`); and **a third writer of the card's state** — a launch sent with `--update-failed` whose card says *Update incomplete.* (`Job::after_rollback`, remembered) moves to `Updated` when this process's trial watch reads `Committed` (a trial over `Stuck` committed forward by its receipt); its readers, `update_card::paint`, `Job::card_window` and `Job::hand_over`, draw and seat it like a failed card. 0.4.6 U-33: **a second source of `Verified`** — the start names the home whose `preparing`/`deferred` transaction it continued past (`update_startup::waiting`), `Job::after_start` holds it, and the first `consider` once the channel is known runs the job owner's pass on the `bt-update-job` worker (`update_prepare::settle_at_launch`: sweep, count, the platform's revalidating resume, discard); its answer (`update_job::Landed`) is read in `consider`, and a resumed set puts the job at `Verified` with the offer rebuilt from the set's own version and the staged transaction held, as a driver's `Verified` report does; `Busy` spends the launch's offer. The launch entry (`update::begin`) is started by the job after the pass lands and not when it resumed; T-UPDATE-DAILY's application clock independently starts any due periodic check while the pass or a resumed transaction stands, without changing its captured offer. 0.4.6 U-27: a press reaches `update_job::driver_for_this_copy` — on macOS `update_prepare_macos::MacPrepare` and, since U-20, on Windows `update_prepare_windows::WinPrepare`, each with the download door (`update_job::ReleaseDownload`), which report `Step::Received`, `Staged`, `Verified` (through `Poster::verified`) or `Stopped(Stop)` with a named reason (U-20 adds `Stop::Space { short_by }`, which the failed card names in megabytes), and stop at their next step once the job's Cancel or the switch sets the poster's cancel flag; elsewhere `Unsupported`. 0.4.6 U-19: its readers are the update card (`update_card::paint`, drawn by `restore::update_card_build` in `Job::card_window`) and the General row (`update_card::row_foot` through `SettingsValues::update_row`); neither holds a copy, and `App::update_shown` is only last turn's drawing, for the repaint comparison. 0.4.6 U-31: the gate is per platform (`Job::offers_enabled_on`, a build fact) — on for Windows, off for macOS until U-32, so a Windows build's job raises the card. 0.4.6 U-18: headless — offers were off (`Job::offers_enabled` was `false` until U-31/U-32), the only driver is `update_job::Unsupported` (refuses before any network, staging, flush or wait), and the decision is one `diagnostics.log` line per launch |
| **what this release contains** — the Windows archive's members other than `folio.exe` and `folio.msix`, each by name, SHA-256 and size, with the version, architecture, archive root, update protocol and oldest updater (`FOLIO_RELEASE_MANIFEST`, v1) | `crates/bt-app/build.rs` (`release_manifest`), from the one member list `scripts/release/archive-members.txt`; the format, `PROTOCOL` and `MIN_UPDATER` are `bt_winres::release_manifest` | the build only: for a Windows target it hashes the list's members (the ConPTY sidecar from `bt-pty`'s `links` metadata, the rest from the checkout) into an `RCDATA` resource of `folio.exe`, which the executable's signature signs; on macOS `render-info-plist` writes `PROTOCOL` and `MIN_UPDATER` as `Info.plist` keys (`FolioUpdateProtocol`, `FolioMinUpdater`), both read by the macOS Prepare (`update_prepare_macos::check`, `FolioMinUpdater` since 0.4.7 U-42c, `FolioUpdateProtocol` since 0.4.8 E1-a2) | a compile-time constant: one writer, no runtime change | 0.4.6 U-9: read, never by running the executable, by `package.ps1` (refuses to pack a member that differs) and `smoke.ps1` (checks the packed archive); the updater's archive reader (U-14) is its reader to come |
| **the topology and pane scans of a live capture** (0.4.7, T-PANE-COLUMNS) — the ordered pane rectangles, excluded edge status row, screen-owned fence state (R9), compact foreground-program identity, and each pane's capture-bound rows/checkpoint (R7) | `bt_detect::LiveCapture`: its `CaptureInner` owns the original input allocation, checkpoint and options; its `OnceLock<Arc<CaptureFrame>>` owns one `Arc<ScreenFrame>` topology plus capture-local `PaneScan`s. `ScreenFrame` owns no input row or process tree | the first caller of `LiveCapture::frame` or `pane_scans` measures both once. Tasks, records and callers keep the `LiveCapture` and therefore its input allocation and pane scans; they die when the last capture holder drops. `DualPlaneSession::current_frame` may retain only the topology `Arc`. Readers: live resolution and ledgers in `bt-detect`; arming, completion and reconstruction in `bt-term` read `PaneScan`; frame comparison reads only `ScreenFrame` | a derived fact: one initialiser, write-once | 0.4.7 69a: the topology/input split is pinned by `the_sessions_frame_topology_does_not_retain_capture_rows`, `a_capture_measures_its_frame_once`, and `a_capture_shares_its_frame_between_the_tasks_that_hold_it`; the 30-screen unknown-provenance corpus remains byte exact |
| **a live block's pane, and the extent and identity derived from it** (0.4.7, T-PANE-COLUMNS / T-PANE-IDENTITY — **an ownership split recorded under RULES §55** in this table and in the reviewed design note `docs/plans/design/pane-columns-2026-09-29.md`) — the rectangle a live block was proven in, and so its horizontal extent, fit width, source width, fold width, drawing limits, hit area and identity, which until now were the terminal pane's or the screen row's | the record: `DualPlaneSession::live_decorations`, keyed by `(start row, PaneRect)`, with `LiveDecorationRecord::pane` beside its `capture`; the task's `LiveDetectionTask::pane` beside its `capture`; derived at each projection by `bt-term` (`math_band_for`, `live_block_columns`, `live_block_limits`, `live_pane_narrower_than_marks`, `frame_rows_width_cells_in`), carried by `bt-viewport` (`ProjectedLiveMathArtifact::{left,right}_limit_columns`, `pane_narrower_than_marks`; `MathBlockPlacement::{left,right}_limit_columns`) and drawn by `bt-render` (`math_block_left_edge_px`, `math_block_right_px`) | `bt_detect::apply_live_detected_block` writes `task.pane` beside `start` and `end`; `DualPlaneSession::apply_live_worker_completion` alone installs the `(start row, pane)` resident identity. Projection/re-anchor keeps or re-derives the same pane identity and applies source equality, occupancy, refusal retirement and displacement within it. **(c′)** every reader that assumed "band = pane width" takes the pane as a second input; two panes' live height entries on one row combine with `max`, hidden top first (`ViewportProjection::sync_live_math_artifacts`) | projections (§4.2): derived each frame from the record's pane; resident identity has one window-thread owner | 0.4.7 69b closes B-4. On a screen no frame cut, the key's pane is the whole screen and behavior is unchanged |
| **the session's current frame** (0.4.7, T-PANE-IDENTITY) — the topology of the capture the last scheduling read | `DualPlaneSession::current_frame` (`Option<Arc<ScreenFrame>>`), its own topology `Arc`, never an `Arc<LiveCapture>` | `DualPlaneSession::observe_frame` is the one writer. Scheduling supplies each new capture's frame; unowned-row damage also asks it to refresh the adjacent screen-fence tier. `frames_agree` compares topology by value (pane rectangles, excluded status row and compact foreground-program identity), never pointer identity. It retains no capture row, pane scan, checkpoint or process tree. A difference clears every pane's math and refuses a completion read against the prior frame | a single writer on the window thread | 0.4.7 69b: any frame change clears candidates, signatures, slice clocks, in-flight tasks, repaint holds and resident/off-band records, including records in an unchanged rectangle |
| **global row freshness and pane math stability** (0.4.7, T-PANE-IDENTITY — ownership change: math identity/stability moves from per screen row to per `(row, pane)`; non-math freshness does not move) | `DualPlaneSession::live_rows` / `LiveRowStability` retains `revision`, `content_fingerprint`, `last_damage_at`, `settled_revision`, `path_pass_revision`; `DualPlaneSession::pane_math_rows`, keyed by `(u32, PaneRect)` and present only for a multi-pane frame, owns the pane slice fingerprint, `math_revision`, `last_math_damage_at`, `settled_math_revision`, and math-only `candidate_signature`. `unframed_candidate_signatures` preserves the one-pane path without populating the pane map | the session's damage/stability pass on the window thread is the one writer: `observe_live_damage` captures each damaged row once, advances the global tier as before, and advances/re-arms only pane slices that changed; `advance_live_stability` settles the clocks; scheduling writes candidate signatures in that same owned tier. Printed paths and image placeholders read only the unchanged global tier | one session owner and one window-thread writer; no worker writes either tier | 0.4.7 69b; the controlled-clock spinner pins distinguish global revision from pane math revision, and unframed screens retain byte-for-byte behavior |
| **the session's screen-owned fence state** (0.4.7, T-PANE-IDENTITY) — which pane rows a fence opened by the incoming checkpoint or an excluded status row covers, together with the frame identity it was computed for | `DualPlaneSession::screen_fence_state` (`Option<SessionScreenFenceState>`) beside `current_frame` | `DualPlaneSession::observe_frame` is the one value writer, from the incoming capture's checkpoint and `ScreenFrame::screen_fence_state`; scheduling recomputes it when the checkpoint changes and unowned-row damage recomputes it when that row's revision advances. A difference invokes the same full-pane invalidation as a frame change. Completion compares the task's value, the current capture's value and the stored frame identity | a single writer on the window thread | 0.4.7 69b; the excluded-status-row open/close pin and its pre-opening in-flight task pin the transition and completion fence |
| **the pane's foreground program** (0.4.7, T-PANE-COLUMNS E8) — `Unknown` or one canonical local image name, never a process tree | `DualPlaneSession::foreground_program`, one fact per pane session | the addressed foreground-program worker answer, after window/tab/seat and shell-incarnation routing, is the only writer. `DualPlaneSession::live_capture` snapshots it into `ScreenFrame`; the detector classifies trust only through `multiplexer_allowlist.txt` | one window-thread writer; worker observation delivered by address | every OSC 133 command start is dispatched at once or retained as one pending successor behind the in-flight probe; a frame candidate asks every five seconds; WSL/ssh boundaries store `Unknown`; every identity change invalidates the full pane tier |
| **each window's seat in the git watch** (0.4.8, T-WINDOWS-ALL — **an ownership split recorded under RULES §55**: the repositories a window's drawn Git pages show, and the kernel news it has been told and not yet acted on, were the first window's alone) — per window: the roots it wants and the roots it is owed | `bt-app::window_news::WindowSeats`, held inside the application's `git_watch::GitWatch` (`App::git_watch`), one seat per window keyed by `WindowId`; the kernel subscriptions and their clocks stay the application's, one per root, over the union of every seat | three writers on the window thread: the window directory's walk (`FolioApp::publish_window_directory` → `window_news::seat_every_holder`, which levels every `SeatedByDirectory` holder in one walk — today the git watch) seats every window the directory names and releases every other, with the subscriptions only it wanted (the walk only ever drops subscriptions); the window's own turn (`Runtime::advance_git_watch` → `GitWatch::want`, then `take`) says what it draws (`git_roots_on_glass`, R31's drawn rule) and takes its news; `FolioApp::ripen_git_news` (`GitWatch::ripen`), once a pass before the window turns, files each ripened root under every seat that wants it | one window-thread owner per window, filled by the application; the directory is the only registrar, so news reaches only a window the directory names | B2 and B3 reuse the `WindowSeats` shape through a separately owned `WindowSeats<WindowId, FreshnessSubject>`, leveled by the same directory walk; an all-seats broadcast operation (`WindowSeats::tell_all`, every current seat told once, whatever it wants) is added for Environment news, while accepted fact values remain with their fact owners; a preview's file watch is already one per window (`WindowRuntime::preview_watch`) and is not part of it |
| **what this machine can start** (0.4.8, T-PROGRAMS-REFRESH; T-OS-SIGNALS-WIN) — each profile row's program, **known or unknown**, with the number of the walk that answered it and the program source it answered; WSL's installation; where git is; the exact `PATH`/`PATHEXT` frozen for the walk and its eligible directory set | the application: `App::profile_programs` (`profiles::ProfilePrograms`), `wsl::INSTALLATION`, `git::GIT_LOCATION`, and `App::programs_ear`; asked on the program-walk lane (`bt-app::programs_lane`, one `program-walk` worker) | the worker publishes row by row into the lane's mailbox (newest per row), then the machine facts and `ProgramEnvironmentSnapshot`; the window thread is the one adopter (`adopt_program_answers`, read without waiting at the launch and in `FolioApp::adopt_program_walk` on `AppEvent::ProgramsAnswered`), which refuses an answer older than the one held for its row and an answer about a source the row no longer has, then diffs the PATH ear against that walk's snapshot. A table edit keeps the answers of the rows it did not change (`carried_into_live_table`) and asks again. Asked at the launch, on a table edit, when a menu that lists programs or the Profiles, Agents or a Git page opens, on `WM_SETTINGCHANGE` (`SystemPreferencesChanged`, the one listener), when a pane's birth needs an unknown row, and when the event-driven PATH clock lands (`Trigger::PathDirectory`) — never on a poll | observation of external state; one window-thread owner for the application, told to every window through `App::program_news` (`WindowSeats::tell_all`); each PATH watch is owned by the steward | built. **The invariant** (T-LAUNCH-PROBE's, re-implemented here): an unknown row is never "not here" — no fallback, banner, saved-pane rewrite, default, hidden agent or "git not found" is decided from unknown (`profiles::decided_from_answers`); a pane whose program depends on an unknown row is born **in birth** (`ShellSession::shell_life` in its `InBirth` phase, no process, its typed bytes held) and made again when the answer lands (`Runtime::land_births`), asking for its shell like every other pane (T-BIRTH-OFF-WINDOW); a late answer is always used and nothing has a deadline |
| **the locale a new pane is told** (0.4.8, T-OS-SIGNALS-MAC; B5 note §3.3, revisions (b)11, (c)4, (c)5) — on macOS, the `LANG`/`LC_CTYPE` declaration chosen from `AppleLocale` and the installed locales, with the request it answers | `locale_declaration::CELL` (`LocaleCell`): the newest completed reading, the newest reading, the reading out and the request waiting | one writer, the `locale-reading` worker (`LocaleCell::serve`), which refuses a reading older than the one held; read by the window thread (`at_birth`, in `create_leaf_session`; `held`, in `shell_integration::shell_command`) and by the birth worker (`held`, in `derive_environment_for_birth`); asked at the launch, on `NSCurrentLocaleDidChangeNotification` (`SystemNews::Locale` → `AppEvent::LocaleChanged`), and by a birth while the newest reading failed and none is out — never on a poll | observation of external state; a process cell | built. Window-waits row 7 is done: no pane's birth reads the locale itself (`locale_declaration::tests::row_7_no_birth_reads_the_locale_itself`). New panes only (owner Q4): nothing rewrites a running shell's environment. A cold first pane waits in birth for the first reading (owner Q5), bounded by its budget |
| **the machine facts frozen at launch, re-asked when the machine changes** (0.4.8, T-FRESH-FACTS; B1's survey row 15) — one owner per fact, each re-asked on its own signal, no timer, no window-thread wait | **git location, WSL** — the program walk (row above). **Copilot's version** — `attention_copilot::CopilotProbe` (`PROBE`): last answer + request number, one probe out, merged requests, a failure not kept as a verdict; asked at the Agents page's open edge, at the first ask, and when the walk moves the `copilot` row; looked up and run in the current logon environment. **the display's refresh rate** — each window's `frame_clock`, read again on `AppEvent::DisplayChanged` (`WM_DISPLAYCHANGE` / `NSApplicationDidChangeScreenParametersNotification`, heard by the window's `SystemSettingsWatch`, `bt_platform::SystemNews::Display`) besides a move and a scale change. **the summon's virtual key** — `quake::Quake::claimed_key`, asked of the layout again on `AppEvent::InputLanguageChanged` (`WM_INPUTLANGCHANGE`, the same ear); re-claimed only when it moved (macOS: a key position, no layout question). **`CLAUDE_CONFIG_DIR` / `CODEX_HOME` / `COPILOT_HOME` and the home variable** — `attention_hooks::AGENT_HOMES`, the newest program walk's reading of the logon block (the launch environment until the first walk answers). **macOS font files** — each CoreText row carries its faces' files (`kCTFontURLAttribute`), so `set_terminal_font` loads a family installed after the renderer's database was built. **the palette's files under folded folders** — `palette_index::FileIndexes::reopened`: every palette open walks its roots again (an open while a walk is out is merged into it). **a hover peek of a file that failed** — `peek_reads_the_file`: a `Failed` entry for a named file is read again by the next settled hover | one writer each: the window thread (`adopt_program_answers` for `AGENT_HOMES`, the `DisplayChanged` / `InputLanguageChanged` arms, the palette's open, the peek's settle), the probe worker for its own answer, the font lane for its rows | process cells (`PROBE`, `AGENT_HOMES`), per-window values (`frame_clock`, `peek_cache`), the application's `Quake` and `file_indexes` | 0.4.8 T-FRESH-FACTS; `window_waits.tsv` unchanged (233); no spawn site added |
| **the one-shot PowerShell answers, a failure no longer kept for the process** (0.4.8, T-PROBE-NO-CACHED-FAILURE; census #32) — every probe child in the current logon environment (`shell_integration::ProbeEnvironment`: the account's block from `fresh_logon_environment`, the door the births, the program walk and the copilot probe read; Folio's own environment less `PSModulePath` only off Windows, when the block cannot be read — said — and for the command-line verbs); a failure is *unknown*, never "absent" or "not integrated"; no timer | **each PowerShell's `$PROFILE` path** — `shell_integration::PROFILE_ANSWERS`: one slot per program, only an answer kept; the edition observation's path replaces it (`file_profile_answer`), so a removal reads the newest. **the edition observation** — `PROFILE_OBSERVATIONS` (unchanged owner), now also the edition's language mode (`Language=`): Constrained Language Mode is `PowerShellProfileFallback::Constrained`, which claims nothing and offers nothing. **the parse answers** — `PARSE_ANSWERS` (unchanged owner); a background ask that backed off after three failures is said in `diagnostics.log`. **the integration scripts written** — `script_path`, `zdotdir_path`, `powershell_script_for_birth`: only a path is kept; a failed write is tried again by the next pane and its cause said once (`WriteNotice`) | the probe worker for its own answer; the observation, install and removal workers for the profile slots and observations; the preparation and observation workers for the parse answers; the pane's birth (bash/zsh, on the window thread at the leaf's creation as before) and the birth/preparation workers (`folio.ps1`) for the scripts | process cells (`PROBE`, `PROFILE_ANSWERS`, `PROFILE_OBSERVATIONS`, `PARSE_ANSWERS`, the scripts' `OnceLock<PathBuf>`) | 0.4.8 T-PROBE-NO-CACHED-FAILURE; `window_waits.tsv` unchanged; no spawn site added |
| **the storage documents named since the last folder pass** (0.4.8, T-STORAGE-EAR-NAMED) — the latest `Instant` for each of `settings.json`, `keybindings.json`, `profiles.json` and `pins.json` | `App::storage_watch` (`StorageWatch::news`), one four-slot mailbox beside the ear's one `WatchClock` | one writer, the storage ear's listener on the watcher thread, after `documents_named` admits a name or overflow; the window thread only drains it (`StorageWatch::advance`) into its own `pending` set and `WatchClock`, and clears `pending` with the pass | a process mailbox: one watcher-thread writer, one window-thread drainer | named shallow reports only; temporaries, kept copies, `session.json` and the schemes subtree never enter it. The first `Armed`'s pass over all four is a window-thread fact: `hear_the_steward` puts it in `pending` and the clock, never in the mailbox (`storage_watch::tests::hearing_armed_leaves_the_mailbox_to_the_listener`). Beside it, each of the four stores' `DocumentWrites::generation` (one writer, the store, when it accepts a write the reader asked for) is compared once per turn by `StorageWatch::advance`, after the steward's reports are heard: a moved generation while the folder is `Failed` retries the member, never a clock |
| **what each hand-editable document's file is known to hold** (0.4.8, T-STORE-REVISION; settings-reread note §3.1, revision (b)10) — the bytes Folio last read from or wrote to `settings.json`, `keybindings.json`, `profiles.json` and `pins.json`, and the document they parse to (`None` when there was no file or its bytes were not obtained — an I/O error, a file refused on its size; a file refused at start on its content is its refused bytes beside the default document) | `persist::Revision<T>`, one per store: `SettingsStore`, `KeybindingsStore`, `ProfilesStore`, `pins::PinsStore` (each held by `App`) | one writer, the store on the window thread: at open (`Revision::opened`, from `bt_persist::DocumentBytes`), on the storage worker's answers taken on `AppEvent::DocumentsAnswered` (`Revision::landed` on `Landed` and `Displaced`, the bytes the worker put at the target), and by a merge's fold (`DocumentState::fold`, the file the merge read; all four documents). Read by the same store's re-read (`is_folios_own_write`): a file whose bytes equal the revision's or the write in flight is no change (and no file is no change against `None`), a re-read that obtained no bytes is never Folio's own write, and the in-memory document is never the comparison | a per-store fact with one writer | built for the four stores, all four re-read live (T-STORE-MERGE-SETTINGS). The ownership census covers `App`'s fields and sees the stores (`App.profiles_store`, `App.pins_store`, …) as whole facts, not inside them, so the revision's one writer is pinned by `persist::revision_tests` rather than by the census |
| **what a preview buffer's file is known to hold, and its save on the storage worker** (0.4.8, S-6a T-PREVIEW-ON-THE-STORAGE-LANE; side-effects contract (c)3) — the **disk revision**: the file's exact bytes as the buffer last read them (a read that held the whole file) or as a save placed them, before decoding (`None`: no file, as far as the buffer knows, and what a head cut short leaves); the kept files an exchange left because it was not known to be durable, each with the save whose durable landing removes it; the one save out (its ticket, the body revision it carries, its bytes), the pending slot (a press while it is out) and whether a conflict the pane said is still unanswered by a press; in the undo log, the position the body on its way was taken at (`UndoLog::mark_sent`), which a landing makes the saved one; beside them the watcher's stamp, change detection only, and the bit saying the read owed is the watcher's question rather than a request for a body | `preview::OnDisk`, one per `PreviewBuffer`, in the tab's `PreviewPool`; the requests' answer channels, each with the buffer (its incarnation) and the surface it is owed to, in `preview::PreviewSaves`, one for the process (`App::preview_saves`) | one writer, the buffer's own doors on the window thread: its reads (`accept`, `decline`, `land_read`: the bytes a whole read carried), its save door (`request_save`, for a press, a shut's `Save all`, the quit and a stop) and the answer (`hear_save`, on `AppEvent::DocumentsAnswered` through `PreviewPool::hear_save`): `Landed` makes the revision the bytes written and cleans the buffer only for the body revision it holds, `Moved` and `Conflict` make it the other writer's bytes and keep the buffer dirty, `Refused` changes nothing; nothing is sent again until the person presses save. `PreviewSaves` is written only in `runtime/preview.rs` (`save_preview_on`, `hear_preview_saves`, `App::preview_save_answers_below` (the desk's part of the one storage drain, `App::storage_answers`), `App::sink_preview_save_answers`, and, after a stop, `App::keep_what_the_stop_did_not_save`, which also takes the buffers a stop held, `App::stop_keeps`, written there and in `Runtime::keep_unsaved_edits`) | a per-buffer fact with one writer | built (S-6a). Pinned by `preview::tests::a_preview_save_is_a_request_the_window_thread_does_not_write`, `…::a_landed_save_for_the_current_body_clears_dirty_and_says_saved`, `…::a_landed_save_for_an_older_body_keeps_dirty_and_the_newer_body_is_sent`, `…::a_save_over_a_file_someone_else_changed_puts_their_bytes_back_and_reports_a_conflict`, `…::a_second_press_while_a_save_is_out_is_the_pending_slot_not_a_second_write`, `…::a_closed_buffers_answer_reaches_the_ignoring_sink_not_the_floor` and `…::the_quit_and_stop_saves_use_the_same_byte_precondition`; the census holds `PreviewBuffer`'s fields and `App::preview_saves` whole |
| **what each hand-editable document owes the disk** (0.4.8, T-STORAGE-WORKER-REQUEST; settings-reread note (b)4, (b)6, (d)1) — `desired`, the document Folio wants on disk, with its **version** (one higher at every press that changed it and every merge); the requests on the storage worker in the order they were sent (one write in flight, the pending slot being `desired` itself); the file bytes stored for the merge (`PendingMerge`: a `Moved` or `Displaced` answer, or any re-read that found the file changed); the request's `Mode` (every store sends `Merge`; `Restore` is the preview save's, J5 S-6a); the **kept-file obligations** `(kept, m)` | `document_request::DocumentState<T>`, one per store inside `SettingsStore`, `KeybindingsStore`, `ProfilesStore`, `pins::PinsStore` (each held by `App`) | one writer, the store on the window thread: a press (`DocumentState::store`, the unit delta of `StoredDocument::apply_press`), the request doors (`send_owed`, `ask_read`), the `AppEvent::DocumentsAnswered` handler (the one storage drain `App::storage_answers` → `answered` below the lane's mark, then `hear`, every answer in the order the lane admitted it), and the merge (`DocumentState::merge_stored` → `fold`, called by the four stores' `begin_merge` from `Runtime::merge_documents` on the same handler turn; while its doors run, a settings store moves only the projection, and the keybindings door — the table rebuilt from the merged document — runs after the merge and moves only the projection (`KeybindingsStore::project`); the profile and pin doors run after their folds (`table_merge::run_pass`); a quit's documents phase folds without a door, says what it merged in one `diagnostics.log` line (`QuitDocument::quit_turn`, written by the documents turn), and keeps the merge's account, `merged_at_quit`, inside the store for the next pass to put in force and name on its card, uncounted in its line, should the quit be cancelled — T-STORE-NOTICE). **Owed** ⇔ the process writes the file and `desired` differs from the revision's document; a kept file is removed by the worker on a durable landing of a version at or after its `m`, and by nothing else | a per-store fact with one writer | built; all four send `Merge` and merge every changed re-read (T-STORE-MERGE-SETTINGS, T-STORE-MERGE-KEYBINDINGS, T-STORE-MERGE-PROFILES-PINS). Pinned by `persist::conditional_write_tests`, `persist::owed_tests` and `persist::stable_read_tests`, as the revision's are, not by the census |
| **what one batch of re-reads' merges replaced, until its card is raised** (0.4.8, T-STORE-NOTICE; settings-reread note §3.6, (b)11) — the `MergeNotice` the storage passes of one batch made: one entry per file, each value the file won and each value not applied named once, in the pass's order (settings, keybindings, profiles, pins) | `App::merge_notice` | one writer, `MergeNotice::gather` on the window thread, called once per `DocumentsAnswered` turn by `Runtime::merge_documents` (`storage_pass::take_merges` through the turn's `merge_notice_due`): the turn's notice joins it, and it is taken whole — and its one Info card raised on the window that ran the pass (`Runtime::raise_merge_notice`) — once no store has a read still to answer (`persist::documents_reading`) and it holds something. Read by nothing else | a per-application fact with one writer | built. Pinned by `storage_reread_tests::a_checkout_of_all_four_files_is_four_merges_and_one_notice` and `app_configuration_tests::a_clean_hand_edit_raises_no_card`, and seen by the ownership census |
| **this window's animations and its records of questions** (S-8 round 6; T-ANIMATION-RECORDS-BOUND; T-ANIMATION-ANSWER-IDENTITY) — per file key: a playback (`Ready`), a decode in flight (`Pending`, under the computation lane's id of the open it awaits), a refusal (`Refused`) or an open that never answered (`Unanswered { asked_again }`: its work failed, its thread could not be started, or another program held the file — T-HELD-FILE-IN-THE-OTHER-PICTURE-LANES); and per surface, the file it shows (`presence`), which tells an open from a reveal | `WindowRuntime::animations` (`AnimationCache`: a `bt_term::BoundedCache` of `MAX_ANIMATION_CACHE_BYTES` = 240 MiB, and `presence`) | one writer per state, on the window thread: `ask_for_showing` writes `Pending` (with `once_more` over an `Unanswered { asked_again: false }`, its one more ask; and `Unanswered { asked_again: true }` for an open whose thread could not be started), `opened` writes `Ready`, `Refused` and, for a held file, `Unanswered` (`asked_again` the awaited `Pending`'s `once_more`), `open_unanswered` writes `Unanswered { asked_again: true }` — the last two file only the answer to the open the record awaits (`awaits`: an answer under any other id is superseded and never filed) and nothing for a file no surface names (`answered_for_nobody`, which lets that file's `Pending` go); removed by `let_go_on_open` (`Ready`, `Unanswered`), `let_go_unnamed` (`Ready`, `Unanswered`, `Refused` — when no surface names the file: `forget_surface`, a surface handed another file, `forget_surfaces_gone` over the surfaces no tab holds a view for, `animation_surface_exists`), `let_go_changed_file` (`Ready`, `Refused`, `Pending`, `Unanswered` — the preview's file-change news, `Runtime::refresh_preview_file`), `adopt_fill` (a playback whose file changed under the loop) and weight (`Ready` only). A playback is reached into only by `send_fill`, `release_failed_fill`, `adopt_fill`, `advance_drawn` and `present_drawn`, each of which takes the entry out and puts it back, so the map re-weighs it | a per-window fact with one owner | built. Everything held for a file is kept exactly as long as some surface names it, and a decode in flight until its answer: at most one record per `presence` entry (each `ENTRY_OVERHEAD_BYTES` = 128 B plus its key) plus the decodes in flight, which the computation lane bounds; only playbacks reach the budget, and eviction governs them. At most two opens per look of a file another program holds: one more by the next walk, then a new look (DESIGN 2026-11-02, T-HELD-FILE-IN-THE-OTHER-PICTURE-LANES). Its answers conform to §4.2's asynchronous-publication rule: the window owns the record, the lane mints the open's id, and an answer is filed only against the id the record awaits — a file changed under its decode is asked again, the older open waiting in line ends `Superseded { by }` (`MathWorkerRequest::relate`) and one already run is set aside. Pinned by the `app_preview_tests` named in DESIGN (2026-10-13, T-ANIMATION-RECORDS-BOUND and its round 2; T-ANIMATION-ANSWER-IDENTITY) |
| **this window's peek cache and its records of questions** (T-PEEK-CACHE-QUESTION-RECORDS; T-PEEK-ANSWER-IDENTITY; T-FIRST-FRAME-RUN-OUT-IS-NOT-A-REFUSAL; T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE) — per file key (a normalized path, or a stream payload's content key): a native decode (`Ready`), a decode in flight (`Pending`, under the computation lane's id of the read it awaits, and `once_more`: whether it is an unanswered read's one more ask), a failed decode with its reason (`Failed`) or a read not answered (`Unanswered { asked_again, said }`, which says nothing about the file: a video's first frame that ran out of its budget, a picture or a video another program holds, or a read whose thread could not be started; `said` is a picture pane's reason) | `WindowRuntime::peek_cache` (`PeekCache`: a `bt_term::BoundedCache` of `MAX_PEEK_CACHE_BYTES` = 192 MiB) | the window thread: the one door `ask_for_peek_pixels` (through `Runtime::request_peek_pixels`) writes `Pending` under the id the lane minted and, for a read whose thread could not be started, `Unanswered { asked_again: true, said: None }`, for every surface's resolve (the picture pane's refit, a markdown page's `answer_one_picture` through `resolve_document_pictures`, the glance card's `file_peek_fitted_pixels`, the flyout's `show_or_request_peek`); `complete_peek_image` writes `Ready`, `Failed` and `Unanswered` (a held picture) through `file_peek_answer`, and `complete_peek_video_frame` writes `Ready`, `Failed` and `Unanswered` (a run-out, a held video) through `file_peek_video_answer` (`asked_again` the awaited `Pending`'s `once_more`, by `unanswered_record` on both roads; the door's `ask_for_peek_pixels` sets `once_more` only over an `Unanswered { asked_again: false }`), both by `file_peek_record`, which files only the answer to the read the record awaits (`peek_awaits`: an answer under any other id is set aside, never filed) and no `Failed` for a file no surface names (it lets that file's `Pending` go); `remember_decode_for_peek` (`remember_decode`) writes `Ready` — never over a read in flight, whose own answer is the one that tells the surfaces waiting on it. Removed by `let_go_unnamed_peek_records` (`Failed` and `Unanswered` whose file `peek_files_named` does not name — run at the end of `refresh_preview_for_layout`, at a new flyout peek, at the card's teardown, and when a flyout that was up comes down by a dismiss gesture — by the other roads that hide the flyout, at the next walk), `forget_a_picture` (anything, on the file-change road), the card's teardown (through `let_go_unnamed_peek_records`: its file's and its page's `Failed` or `Unanswered`, only when no other surface names the file), a new card's opening (`peek_card_opened`: its file's `Failed` or `Unanswered`, the card's new input), a new hover's read over a `Failed` or an `Unanswered` (`peek_reads_the_file`: a settled hover, or a re-entry over an `Unanswered` not yet asked again) and weight (`Ready` only: `PeekCacheEntry::evictable`) | a per-window fact with one owner | built. At most one `Failed` or `Unanswered` per file the window's surfaces name (each the flat `ENTRY_OVERHEAD_BYTES` = 128 B) plus the decodes in flight, which the computation lane bounds; and at most two reads per look of a file whose read was not answered: a run-out or a held file is asked again once with no new input, and a second one waits for a new look; a read whose thread could not be started waits for a new look at once (DESIGN 2026-11-02, T-FIRST-FRAME-RUN-OUT-IS-NOT-A-REFUSAL and T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE). Only decodes reach the budget, and eviction governs them. Its answers conform to §4.2's asynchronous-publication rule: the window owns the record, the lane mints the read's id, and an answer is filed only against the id the record awaits — a file changed under its read is asked again, the older read waiting in line ends `Superseded { by }` (`MathWorkerRequest::relate`) and one already run is set aside. Pinned by the `app_peek_tests` named in DESIGN (2026-10-13, T-PEEK-CACHE-QUESTION-RECORDS; T-PEEK-ANSWER-IDENTITY; 2026-11-02, T-FIRST-FRAME-RUN-OUT-IS-NOT-A-REFUSAL and T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE) |
| **whether this window's input method context is enabled** (T-DISPATCHER-WRITES-INTO-DOORS) — the bit `offer_ime_caret` asks before it offers a caret area | `WindowRuntime::ime_active`, written only in `runtime::keyboard` | the keyboard module: `Runtime::ime_input` (`Enabled` sets it, `Disabled` clears it) and the blur's door `Runtime::blurred`, which `FolioApp::on_window_event`'s `Focused(false)` arm calls | a per-window fact with one owner (VIEW) | built: the census's annotation row for a second writer in the blur arm is gone; pinned by `runtime::keyboard::tests::a_blur_clears_the_ime_and_the_key_hint_through_the_keyboards_door` |
| **this window's key-hint card** (§7.1.5e′; T-DISPATCHER-WRITES-INTO-DOORS) — the hold being settled, the hold on the glass and whether the hand has spent it | `WindowRuntime::key_hint` (`keyhint::KeyHintHost`), written only in `runtime::keyboard` | the keyboard module: `note_key_hint`, `advance_key_hint_if_due`, `spend_key_hint`, `hide_key_hint`, and the blur's door `Runtime::blurred` (hidden, not spent), which the `Focused(false)` arm calls | a per-window fact with one owner (VIEW) | built: the annotation row is gone; pinned by the same test |
| **the record of this window's taskbar flash** (ticket 62; T-DISPATCHER-WRITES-INTO-DOORS) — the deliveries a running flash stands for and the taskbar reading it was decided on | `WindowRuntime::taskbar_flash` (`TaskbarFlash`), written only in `runtime::attention` | the attention module: `raise_attention` records it, `replace_contradicted_flash` takes it back, and the focus's door `Runtime::window_focused` ends it, which `FolioApp::on_window_event`'s `Focused(true)` arm calls | a per-window fact with one owner (OBS) | built: the annotation row is gone; pinned by `runtime::attention::tests::a_focus_clears_the_taskbar_flash_through_attentions_door` |
| **the close an exit's answer re-requests** (T-SUMMON-DIRTY-PREVIEW; T-DISPATCHER-WRITES-INTO-DOORS) — the window whose close the dirty gate's `Save all` or `Discard` asks the event loop to run again | `WindowRuntime::window_close_requested`, written only in `runtime::windows` | the windows module: `answer_exit` sets it, and `Runtime::take_close_request` takes it — the door the tail of `FolioApp::on_window_event` calls once per event, which hands the request over and leaves nothing | a per-window fact with one owner (LIFE) | built: the annotation row is gone; pinned by `runtime::windows::tests::a_close_request_is_taken_once_through_the_windows_door` |

---

Committed-trial decision acknowledgement is part of the existing self-update transaction ownership above. The trial watch owns taking back or leaving the trial mark and then durably removing its accepted health receipt; the platform holder owns waiting for that acknowledgement, re-reading the mark, and atomically recording the final `unkept` fact before retiring the transaction (and, on macOS, before deleting `H/<txn>`).

### 4.5 The window seam — the road from a window's code to the window (0.4.8)

**`bt-app` reaches its window through `crate::window_seam`, the platform handle included**
(T-HEADLESS-RUNTIME-SEAM, 2026-10-13; the handle behind the doors since
T-NATIVE-HANDLE-BEHIND-THE-SEAM, 2026-10-17). `App`, `WindowRuntime`,
`Runtime`, `FolioApp`, `NewWindowParts` and the helpers built from them hold their window through
one type parameter, `B: window_seam::Backend`, whose associated types are the window's parts — the
`winit` window (`WindowHost`: redraw, title, visibility, cursor, IME area, clipboard, the system
hand-off, a runtime road's `diagnostics.log` line), the GPU device (`DeviceLayer`), the renderer (`Glass`: every setter a frame is built
from, the measuring it answers, the present), the compositor (`CompositorDoor`), the custom frame
(`FrameDoor`), the pickers and the formula menu, the IME caret and the event loop (`LoopDoor`:
exit, control flow, a new window). The traits keep the inherent methods' names and signatures, so a
call site reads as it did; `bt-render` contributes the measuring that needs no device
(`DeviceFreeMeasure`) and the hit tests as free functions over a frame. `App` itself is built in one
place, `App::assemble`, from the parts its builder computed (`AppParts`), by the product's builder
and the headless one alike.

* **The product backend is `Native`**: `Arc<winit::Window>`, `GpuContext`, `WindowRenderer`, the
  `bt-platform` compositor, frame, pickers and caret, and the `ActiveEventLoop`. Its trait impls are
  the inherent methods, called through; every product call goes through the same code as before,
  and no product code asks whether it is under test.
* **Written for `Native` alone**, each on the native list (`docs/plans/window-seam-native.tsv`, which
  only shrinks): `Runtime::create` (the device, the first window, its renderer and compositor) and
  `Runtime::open_window` (a further window), which build what the parameter is then instantiated
  with; the `winit` adapter (`impl ApplicationHandler<AppEvent> for FolioApp`), which hands each
  event to the generic doors (`FolioApp::on_window_event`, `settle_quit` with the loop door); the
  compile-time check that `Runtime` is its two layers; and `main`, the process entry, which builds
  the native `FolioApp` the event loop runs (listed since the guard reads expression position).
  `rebuild_every_native_surface`, the native backend's `Backend::rebuild_every_surface`, is written
  for `Native` too, but since K2 batch 22 (T-SPLIT-2B) it lives in `window_seam.rs`, beside the
  backend it serves, and its row left the list: the guard skips the seam module.
* **The startup order is not native; it is `crate::startup`'s** (T-STARTUP-ORDER-SHARED,
  2026-10-17). The steps a launch takes before its first window has a tab are written once, in two
  generic functions every start goes through: `startup::begin`, which `main` calls before there is
  a loop — a removal verb (`--remove-shell-integration`, `--remove-explorer-menu`), the command
  line (a rescue door's line, else the parse), the hand-over — and `startup::resume`,
  which `Runtime::create` calls on the loop's first resume — the script's preparation, the carry
  pass (Folio's old `$PROFILE` lines among its members since 0.4.10 row 68c), the window, the PowerShell questions, the first tab. The split is the event loop's:
  the window's half runs on the loop the process's half builds. What each step does is handed in
  (`startup::FrontDoor`, `startup::FirstWindow`): the product's steps are the bodies `main` and
  `Runtime::create` write inline, so neither gains a native-list row; the headless start
  (`headless::start`) hands in stand-ins that record a typed `headless::StartupStep`, and the order
  is pinned by running it (`startup::tests::{the_startup_steps_run_in_their_order,
  the_powershell_questions_are_asked_before_the_first_tab}`) instead of by reading `main` and
  `Runtime::create`. The native list is unchanged by it: what `Runtime::create` still writes for
  `Native` — the window and its renderer, and the `App` and `WindowRuntime` assembled from them —
  is native.
* **The platform handle stays behind the doors** (T-NATIVE-HANDLE-BEHIND-THE-SEAM, 2026-10-17).
  No door hands generic code a `bt_platform::NativeWindow` or a `bt_platform::Compositor`: every
  question and instruction the runtime puts to the system about its window is a door of its own,
  grouped by what it does, and the native backend's doors make the same `bt-platform` call the
  call site used to make with the handle:
  * the window's place on the desktop (read) — `WindowHost::{is_iconic, is_cloaked, is_exposed,
    outer_rect, work_area, glass_at, pointer_in_window, present_facts, holds_the_foreground}`;
  * its dress and its standing (told) — `set_backdrop`, `set_topmost`, `set_dark_mode`,
    `set_class_background`, `stand_at`;
  * the keyboard and the foreground — `take_foreground`, `take_keyboard_focus`, `request_close`;
  * attention — `flash`, `stop_flashing`; the taskbar button — `taskbar` (a `TaskbarDoor`);
  * the system's news, heard from a window's birth — `watch_system_settings`, `watch_session_end`;
  * a page's place for the web engine — `WindowHost::page_address` (the window's handle sealed in
    `webhost::SeatAddress`, which only the engine reads) and `CompositorDoor::page_tree` (the tree
    sealed in `window_seam::PageTree`, whose two walks — the install and the rehost — are the
    seam's own).

  The headless window is a recorder: it records each instruction as a typed `WindowEffect` with
  its arguments and lets it through (where the product with no handle would be refused), and
  answers each question with a documented stand-in a test can script (`headless::PlatformAnswers`;
  the read defaults are the product's answers about a window whose handle cannot be got). The web
  engine is the one group a headless window cannot carry through: it hosts no engine, so
  `page_address` is recorded and refused, and its tree is no page tree. The handle itself is read
  by `native_window_of` only, and that is called from native code only: the native backend's doors
  in `window_seam`; `native_dpi_snapshot` (the native `WindowHost::dpi_snapshot`);
  `folios_own_metal_view` (macOS, the surface target the constructors and the device-loss rebuild
  choose); and the two native constructors (`Runtime::create`, `Runtime::open_window`), which
  hand it to what they install on the window (the clipboard's owner, the custom frame, the touch
  translation, the composition tree, the outer rectangle) — on the native list already. The seam's guard holds it: code written for the
  window names neither type, and no door of the seam does (RULE C, `ARCHITECTURE-GUARDS.md`).
* **The headless backend is test-only** (`crate::headless`, `#[cfg(test)]`): a window that records
  what it was told as typed values (`WindowEffect`, read from a `Ledger` — a `diagnostics.log` line
  a runtime road said through `WindowHost::note` among them, as `WindowEffect::Noted` with its exact
  text; T-DIAGNOSTICS-TEST-SINK, held by the runtime-voice guard), a renderer that keeps the
  frame's inputs for a test to read back and measures text with the production font environment, and
  a loop door that records exit and control flow. `HeadlessFolio` builds a `Runtime` over it from
  ordinary tab fixtures; `HeadlessApplication` drives `FolioApp`'s event and quit doors. It is never
  compiled into the product.

Three product seams were cut beside it, for the same reason and with no change of behaviour: a pane's
terminal seed for a recent folder is the pure `recent_term_leaf_seed(profile_id, cwd)`;
`create_leaf_session` and `bare_leaf` take the shell environment they spawn in
(`&dyn bt_pty::ShellEnvironment`, the product handing `SystemShellEnvironment`); and the PTY wake a
shell-less leaf is built with is buildable over a test's `LoopProxy`. And one behaviour was
corrected in round 2: the startup's PowerShell profile observation is started through the lane
`Executor`, a start the thread door refuses is said once and leaves the startup's latch open (it was
thrown away, with the latch already taken), and a panic in it is contained as every lane worker's
is.

**Guarded** by `bt-source`'s `window_seam` test (`ARCHITECTURE-GUARDS.md`, "Window seam"): nothing
names a backend holder for the native backend but the places the native list names, no shape the
guard does not read is written, and every door of the seam is implemented in the seam.

### 4.6 The session façade (0.5, A15)

A terminal pane's session mechanics — its shell's life and pseudoconsole, its `DualPlaneSession`,
its launch facts, its resize set, its wake, its agent's turn account, the foreground program's
cadence — are one value, `ShellSession`, declared in `bt-app`'s `session_domain` module with every
field private there. So the façade's methods are the only writers: the births (`await_shell`,
`finish_birth`, `place_born_shell`), the life's doors (the exit probe, the drain, the owed resize, retirement
through `bt_pty::retire_session`), the sizing door's stages and release, the view-state ports, the
paste and the foreground answer, which lands only in the incarnation that asked. The roads that
decide *when* — the reaper, the landings, the close roads, the frame's decoration pass — stay the
window's and call these; they are the window-thread adapter. The façade holds no view binding: a
pane is `{identity, child, session, view, successor}` (`TerminalPane`), and a move rebinds the view
side only. **Bounded in 0.5.0 (Q37):** no input queue — bytes are offered as before
(`offer_pty_input`, row 19), and C2's admission queue lands with `pane_send` in 0.5.1 — and no
windowless host (0.6).

**Guarded** by `bt-source`'s census: `the_session_facade_is_the_only_writer_of_its_mechanics` (every
write and lend of a `ShellSession` or `LaunchFacts` fact is a façade method in `session_domain`, and
the foreground reading is written by the façade alone), `the_session_facade_holds_no_view_binding`,
and two for the parts that write through a shared reference (the pseudoconsole, a birth's typed
bytes, the paste hold, an input target, the wake):
`the_session_facade_lends_no_part_that_writes_through_a_shared_reference` (no product façade
method returns one by reference) and `every_write_through_a_shared_part_is_the_facades` (every
`&self` write of one is reached only from the façade, through whatever reference).

## 5. Execution lanes

### 5.1 The seven lanes

Fifty-three production thread-spawn sites exist across three crates (`bt-app` 35,
`bt-platform` 14, `bt-pty` 4), plus one lazy rayon pool in `bt-term` (§0.1).
All but `bt-pty`'s four go through the thread door (0.4.6, A1c). T-PROBE-CHILD
adds the probe-output reader site.
**The thread count is not the defect; the absence of a contract
is.** The computation lane hosts path verification and image scaling as well as
math and returns all three as one `MathWorkerResult` — a historical hosting
decision wearing a subsystem's name; since S-8 each is a share with its own ledger,
bound and death (`computation_lane`). Until 2026-10-17 `Runtime::apply_psreadline`
performed an installation synchronously while `profile_runtime::begin_enable` spawned a
worker for the same kind of work; the installation went with the fork
(T-INTEGRATION-INJECT-2-BUILD).

These are **logical owners with return contracts**, not a demand for one thread
per row.

| lane | owns | return and isolation contract |
|---|---|---|
| **Window** | native windows, input routing, focus and IME, native view placement, the compositor tree, and applying accepted results | never waits for another lane; work is budgeted across all windows |
| **OS hand-off** | opening and revealing paths, URLs and system pages; executing an already-decided hand-off | request id plus target incarnation; completion means accepted or refused by the OS, never "the other application finished" |
| **Storage and integration transactions** | profile and marks changes, registration mutations, document saves and renames, configuration writes; a Git page's writes and checkouts, on their own lane (`git_mutation_lane`, one share per repository) | serialize by affected resource; retain operation identity and the durable outcome; do not coalesce commands because their results share a slot |
| **Observation and computation** | font and machine probes, file, index and git observations, search, decoding, scaling | versioned requests; bounded queues and memory; latest-result replacement only where the semantics permit; math keeps its stack; potentially stuck filesystem calls stay isolated |
| **Session transport and lifecycle** | PTY birth, input and output transport, ordered resize, close, retirement | per-session incarnation and operation order; bounded input admission; no driver call while holding a lock the window needs |
| **Presentation** | surface acquisition, submission and presentation of an admitted frame | surface lease and frame identity; bounded pending picture; asynchronous completion; shared GPU preparation lifetime explicitly serialized |
| **Ingress and diagnostics** | endpoint listening and admission, watch delivery, trace writing, independent hang observation | publish before waking; explicit capacity and loss policy; the watchdog must stay able to observe a blocked owner |

**The decoration lane's terminal formula is typeset by the composition crate.**
`run_decoration_worker`'s `MathWorkerRequest::Math` arm is one
`bt_compose::typeset` call on the lane's own engine (CC-6b; §3.1); the lane keeps
the engine, the decoder, the stack size and the thread, and the answer goes back
to the session through the same completion as before. The preview formula arm
renders a document formula on the same engine and is not terminal typesetting.
`app_math_tests::the_lane_typesets_a_terminal_formula_through_the_composition_crate`
holds the arm to it. A host with no lane answers the same tasks a budget at a
time through `bt_compose::pump`.

The seams that already implement this shape: `bt-app::computation_lane::run_path_verify_worker`
(*one question, one call, one answer, and nothing else runs here*),
`bt-app::computation_lane` (formulas, decodes, glances, resamples and printed paths, on the
completion seam since S-8: three FIFO shares, each with its own ledger, bound and death),
`bt-app::handoff_lane` (the OS hand-off lane, on the completion seam since S-5:
a ledger-minted request id, the asking window's `Pending` holding the request as
the target incarnation, press order, 32 waiting behind the one running with no
coalescing and the press past them refused at the door, completion as the door's
own `Result` — its refusal a `bt_platform::HandOffRefusal`: no handler, not found,
access denied, or another in the door's or the system's words, read on Windows off
`ShellExecuteW`'s return value and on macOS off the disk and
`URLForApplicationToOpenURL:` before anything opens (T-HANDOFF-DOOR-REASON) —
a closed window's request ending in the lane's sink),
`bt-pty::PtySession`, `bt-app::persist::SessionWriter`,
`bt-app::trace_sink::Queue`, `bt-app::main::Runtime::present_seats_and_commit`.

**A shell birth has one short-lived worker** (T-ENV-REFRESH round 4).
`bt-pty-birth` asks the platform for the current-user environment, composes the
child block, and owns PTY/process creation. Its layers are the current account
block, launcher overrides a caller identified explicitly, Folio declarations,
and profile declarations. No product start road currently identifies a launcher
override; inherited differences are not evidence of one. On non-Windows hosts the
door returns no block and `bt-pty` retains ordinary process inheritance.

**Whether the pane's folder still stands is the birth's question** (G-SWEEP-048, #29).
`profiles::spawn_place` decides a pane's place without the disk (`BirthPlace`: the place with the
carried folder, and — where the folder decides it and this machine can see it — where the pane
opens when the folder is gone); the `bt-pty-birth` worker asks (`pty_door::gone_place`, an
`is_dir` that waits out an offline share's 20–60 s there) and its answer (`pty_door::Born`) says
whether the folder was gone; the landing then stands the pane where no folder would have put it
and says which folder in `diagnostics.log`. A restore and a Recent row carry the saved folder
unasked for the same reason.

**Nothing waits for that worker** (T-BIRTH-OFF-WINDOW, 2026-10-08; §5.3 row 11
retired). `create_leaf_session` decides the pane's shell on the window thread and
asks for it (`pty_door::request_shell`): one `bt-pty-birth` worker per birth, as
before, numbered, publishing its answer into one process-wide mailbox
(`pty_door::BIRTHS`) under its number and then waking the pane's window through
the pane's own `LeafWake`. The pane is made **in birth** around the request —
the road B2 built for an unknown program row, with a second trigger:
`PaneBirth::waiting` is `Programs` (a row the walk has not answered) or `Shell`
(its pseudoconsole and process being made). Its tab reads the profile's name, what
is typed into it is held (`PaneBirth::hold`), and at the head of every drain
`Runtime::land_births` finishes the pane from the answer
(`finish_leaf_birth`, which hands the session façade's `ShellSession::finish_birth` the
answer and gives the view its projection — the same half a pane with no shell to wait for runs at
creation), tells it a resize it missed, writes the held bytes first, and feeds the
startup trace. A birth that fails lands as an error toast over a pane with no
shell; an answer whose pane has gone (`ShellBirth` dropped) is retired off the
window thread; a worker that panics answers the panic as a failed birth.
*Restart shell* keeps the old shell until its successor lands
(`TerminalPane::successor`, a whole pane); one landing pass (`Runtime::land_births`,
`births_due`) scans both places a birth can sit — a pane's own and a
successor's — in both of its waits. A restored session's panes are born by
as many workers at once, each below normal and gone after its one birth.
macOS takes the same road.

**The storage worker has a second job** (0.4.6 U-13): besides `session.json`, the
`SessionWriter` thread (`session-writer`) writes an update trial's receipt,
`H\<txn>\health-<nonce>`, create-new through `install_txn::durable_create`, when
the window thread hands it over at the trial's first pane text
(`SessionStore::write_receipt`, F-14). The answer comes back on a channel of its
own, not the session's receipts, and the trial's watch reads it into the log.
The window thread never writes the receipt, and **the journal keeps one writer,
the transaction-lock holder**: a receipt that lands after `RollbackIntent` is
ignored by that holder's rule (`update_txn::next`), not by anything here.

**And the hand-editable documents' one request protocol** (0.4.8,
T-STORAGE-WORKER-REQUEST; `docs/plans/design/settings-reread-2026-10-11.md` §3.2
as revised, (c)3, (d)1). The same worker, on the same queue, takes
`StorageJob::Document` — `settings.json`, `keybindings.json`, `profiles.json` or
`pins.json` written only if the file still holds the bytes the request expects
(`None`: no file): a stable read (`bt_persist::read_stable`: metadata, the
bounded read, metadata again), a staged and flushed sibling, the exchange that
keeps what it displaced (`bt_platform::replace_keeping_displaced`; the first
write through `rename_without_replacing_durably`), and the displaced bytes read
back — and `StorageJob::Read`, the storage pass's stable read, parsed on the
worker. Every answer echoes the request's generation, version and asker, goes
to the request's own channel, and then wakes the loop with
`AppEvent::DocumentsAnswered`; a worker that ends wakes it once more, so a
request it took and will not answer is known. Two policies per request:
`Merge` keeps a displaced file for the asker's merge, `Restore` exchanges again
to put it back and answers `Conflict`; a link is refused unless the request's
policy is `PlainWriter`, and a volume that cannot exchange is refused unless
the request's `no_exchange` is `PlainWriter` (the preview's save; every store
refuses), whose plain write keeps the copy already staged, reads the file
again and renames that copy over it only while it holds `expected`. **One queue is per-file order**: every request naming one path is
served in the order it was queued, whichever store or buffer queued it. The
four stores hold the queue as `persist::StorageLane` clones of the session
store's (a document request is admitted only while the worker is up — the
session store starts it at open — and one no worker takes is completed as refused
and wakes the loop), send `Restore` until the merge tickets (a `Conflict` makes
the restored file the revision and holds the document's write until the merge), and after start the window
thread reads and writes none of the four documents (§5.3 row 20 narrowed).

**And the session's own answers on the same wake** (0.4.8, T-SESSION-RECEIPTS-ON-THE-WAKE; the
side-effects contract's C2). A `session.json` write's receipt and an update's hand-over answer
(`StorageJob::Handoff`) each go to their channel and then wake the loop with
`AppEvent::DocumentsAnswered`; its handler takes the session's receipts first and always
(`SessionStore::take_receipts` — the session store is the application's, not a window's), and an
update's quit reads the receipt for its photograph (`SessionStore::landing_of`) and the hand-over's
answer (`update_handoff::look`) on the turn that wake brings. No clock turns to look for either:
`SessionStore::flush_if_due` only hands the document over, and `Quit::deadline` is only each answer's
bound. The worker's end closes the receipts' channel before its wake, so the write it took and will
not answer is booked refused on that turn (the writer stopped), and a hand-over it dropped is over
there as an overdue one is. The trial's receipt has no wake: its reader is the trial's watch, on its
own declared turn, not the loop — read on the watch's own turn, which conforms with C2 by
ruling (2026-10-14).

**And every job on the completion seam** (0.4.8, T-STORAGE-WORKER-ON-THE-SEAM; §5.1's lane
contract). Each job the worker takes runs inside `lane::task`, so a panic in one is that
request's `Failed`, said once in `diagnostics.log` by the lane's ledger, and the worker goes on
to the next (coordinator ruling R2, 2026-10-15): a session write's receipt is a refusal in the
failure's words, a store's write or a preview save reads `Refused(Failed)` (the pane says the
file could not be written), a re-read is not read again, and a copy at quit is refused. Only a
panic outside every job — the worker's own end — ends the requests still owed, `WorkerGone`
from the ledger, after the end has dropped what was queued and closed the receipts' channel, and
then wakes the loop. Every job is admitted by the ledger, under the queue's lock, up to
`persist::STORAGE_BOUND` at once (R1); the preview refuses a save of its own past
`preview::PREVIEW_SAVES_OWED` first, in the pane's words.

**A refused session write waits for a trigger, never for a clock** (0.4.8,
T-SESSION-WRITER-NO-TIMER-RETRY; the side-effects contract's C5, owner ruling Q3 2026-10-11).
The debounce schedules a request only from a change (`SessionStore::record`). A refused write,
or one no writer took, is that request's terminal: the document is owed
(`SessionStore::retry_on_trigger`) and handed over again only by the next change, the next
storage pass (`SessionStore::hear_the_storage_pass`, from `Runtime::advance_storage_watch`) or
the quit's write (`SessionStore::flush_judged`). One autosave is on the writer at a time: a
quiet window that runs out while one is on its way puts the document in the pending slot
(`send_again`), handed over on the turn that answer's wake brings (`flush_if_due`). A write the
worker took and will not answer — its end — counts as one refusal in the streak, so a worker's end
with a change waiting moves the streak by two (that write, and the change refused at the door). The reader is told once per failure
streak, at the fifth refusal in a row (`persist::REFUSALS_BEFORE_TOLD`), on the card the
start-up announcement uses; only a landing ends the streak. The same counter serves the four
hand-editable documents, whose changed presses no longer start it again.

**And every interactive preview save** (0.4.8, S-6a T-PREVIEW-ON-THE-STORAGE-LANE;
`docs/plans/design/side-effects-contract-2026-10-11.md` (c)3). `Ctrl+S`, a head's Save button
and a float's Save part hand the buffer's body to the same worker as a `StorageJob::Document`
(`PreviewBuffer::request_save`): the body encoded as the file was read, conditional on the
buffer's **disk revision** — the file's exact bytes as Folio last read or wrote them — with
`mode: Restore` (a crossing writer's bytes are put back and the answer is a conflict),
`link_policy: PlainWriter` (a link written the plain way until J5 Q5(b)'s refusal is built for
the preview), `no_exchange: PlainWriter` (a volume that cannot exchange is written the plain
way, still conditional on the same bytes, and the landing names its drive) and the body
revision as `asker`. One
write per buffer is on the worker; a press meanwhile is the pending slot. The application holds
the requests' answer channels (`App::preview_saves`, `preview::PreviewSaves`), and on
`AppEvent::DocumentsAnswered` each answer goes to the buffer that asked — by its incarnation, in
whichever window its tab now stands (`Runtime::hear_preview_saves`) — and its sentence to the
surface that pressed; an answer whose buffer is gone goes to the sink, recorded and ignored. The
window thread writes nothing for an interactive save, and since S-6c (T-QUIT-AND-STOP-SAVES)
nothing for the quit's or a stop's either: the quit answered `Save` hands every window's dirty
buffers to the worker as the same request (`Runtime::hand_over_every_save`, the shut's `Save
all` road) and waits in its save step across turns, its bound `quit::QUIT_WAITS_FOR_ITS_SAVES`
(= `restore::CLOSE_WAITS_FOR_A_SAVE`) read on the turn and joined to the wake-up, going on only
when every save has landed (`FolioApp::settle_the_quits_saves`); a stop that cannot ask hands
them over once its windows are let go (`Runtime::keep_unsaved_edits`), holds the buffers past
their windows (`preview::StopKeeps`), and after `SessionStore::close` — the session's last write
(§5.3 row 16), queued behind those saves, then the worker's end (row 16b), each within the
writer's 3 s budget, so up to about 6 s; saves ahead of it can spend the session write's budget,
leaving `session.lock` standing — copies only what did not land into `recovered` (row 20b). Neither sends a
buffer whose conflict the pane said until a press answers it. A volume
that cannot exchange takes the preview's save the plain way through one switch
(`preview::ON_A_VOLUME_THAT_CANNOT_EXCHANGE`, owner ruling 2026-10-15), and the first such
landing on each drive in a session is said on the pane (`PreviewSaves::saved`). The watcher's news
about a buffer's file is answered by a comparison on the preview worker
(`PreviewWant::Compare`, the whole file up to the save bound): a body that is dirty, has a save
on its way or a conflict nobody has answered is only told, and a clean one takes the file's bytes
only where an opening would have read them whole.
**The trial's watch** (`folio-trial-watch`, `BelowNormal`, only in a trial) reads
`H\journal.json` every 250 ms through `file_reads` on `Lane::UpdateJournal` and ends
at the transaction's decision (`update_trial::watch`). What it writes — the journal,
the receipt and the mark through the `install_txn` doors, on its own worker — and the
one process it starts. The receipt, the mark and the reserved trial's own commit, while
refused, are said at a streak's first refusal and once at its end; the mark's take-back
and the acknowledgement are said only when given up:
- **the journal, for U-35's reserved trial only**: once ready, it asks at each turn
  to commit itself (`update_apply::commit_last_trial`, under one non-blocking take
  of `H\lock`), which records `LastTrialReady` from its receipt as it is on disk —
  asked again at each turn after a refusal until the decision, a held journal's
  rounds said for the first refused ask of a streak only;
  every other trial never writes the journal, whose writer is the lock holder;
- **its receipt again**, after the storage worker's write was refused
  (T-TRIAL-RECEIPT-RETRY, 2026-10-13): one create-new ask at each turn, on no clock
  of its own, until it lands or the transaction is decided — for an ordinary trial
  while the watchdog runs (its fourth due time, 880 s, at most 3,520 asks), because
  a landed receipt pays off through a holder or a hand-back's recovery adopting the
  trial and past the last due time the next start or logon decides; for the
  reserved trial, which no holder adopts, while it asks to commit itself. The
  refusal is said once, and the streak's end once;
- **the `unkept` mark** (`H\<txn>\unkept`, 0.4.8 E4) while a person's change is held
  and the transaction undecided, asked again at each turn while its write is
  refused, until it is durable or the decision (T-TRIAL-WATCH-REPEATS-BOUND) — not
  given up at the watchdog's end, since the decision is what reads it; once a
  write's rename put its bytes at its name and only the folder's flush was refused,
  each turn asks that flush alone. A commit read takes a mark at its name back,
  flushed or not (its removal asked again within `JOURNAL_HELD_WITHIN`);
- **the receipt's removal** after a commit, the acknowledgement the holder waits for
  before it re-reads the mark and retires the transaction (asked again within the
  same window);
- and, not a write: through the watchdog, the start of the rescue build
  (`hand_back`, through `quiet_command`), never waited on.

**The copilot version has one probe at a time** (`copilot-version-probe`, `BelowNormal`,
`attention_copilot::CopilotProbe`, T-FRESH-FACTS): requests are numbered, a request made while a
probe is out waits (the newest replaces an older one) and is answered by one more probe, said once
in `diagnostics.log`; an answer older than the one held is refused; a failure is an answer, not a
verdict — the next request asks again. A request that replaces one still waiting is said too. The
worker is started by a request and ends when nothing waits; nothing waits for it. Its child is held
to a 10 s deadline (`bt_platform::probe_output_with_raw_tail`, the probes' `try_wait` poll through
`wait::sleep_within`): one still running then is stopped and the version is unknown until the next
probe.

**The locale a new pane is told has one reading at a time** (`locale-reading`, `BelowNormal`,
`locale_declaration::LocaleCell`, T-OS-SIGNALS-MAC; macOS only — elsewhere nothing is read): the
copilot probe's shape, with numbered requests, the newest waiting request answered by one more
reading, replacements and failures said once in `diagnostics.log`, and an older reading refused. The
cell keeps the newest reading that completed beside the newest reading of all, and a birth reads
it without waiting (`locale_declaration::held`, one lock). A birth that finds the newest reading
failed and none out asks again, whether or not an older success is held. Only a pane that finds no
reading finished at all (a cold first pane) waits, in birth (`BirthWait::Locale`), and is made again
when a reading lands (`AppEvent::LocaleAnswered`). Both child processes run within one 10 s budget
(`bt_platform::probe_outputs_within`), so that wait is bounded.

**Folio's PSReadLine has no probe and no lane of its own** (T-INTEGRATION-INJECT-2-BUILD, which
retired the PSReadLine probe and its `psreadline-probe` worker). A Windows PowerShell pane's module is
written on that pane's birth worker (`shell_integration::psreadline_module_for_birth` →
`install_psreadline_module_at`, into `%LOCALAPPDATA%\Folio\psmodules\<artefact>\`), byte-compared
before any write, its failure said once; the launch prunes other builds' artefacts on the
`powershell-script-prepare` worker. The pane's `PSModulePath` is composed on the birth worker too
(`shell_integration::compose_module_path`, over the machine's own value, `bt_platform::environment::machine_variable`)
and declared in the pane's profile environment. The copy an earlier Folio wrote into Documents is
observed once per launch (`psreadline-legacy-observation`, `BelowNormal`) and removed on its own
worker (`psreadline-legacy-removal`); both publish to process statics the settings dialog reads, and
both answer through `AppEvent::PowerShellProfileProbed`. Every other PowerShell probe — `$PROFILE`
path, edition observation, parse — runs in the current logon environment
(`shell_integration::ProbeEnvironment`) within `POWERSHELL_PROBE_PATIENCE`.

**What this machine can start has one observation worker** (`program-walk`, T-PROGRAMS-REFRESH;
`bt-app::programs_lane`, a latest-value lane on `crate::lane`'s contract, `PROGRAMS`). Requests
are numbered; the worker, started by the first request, serves the newest standing, and the
requests made while a walk is out are answered by the next walk, said once in `diagnostics.log`
when that walk ends. A walk reads the **current logon environment**
(`bt_platform::environment::fresh_logon_environment`, a pane birth's own door), so a `PATH`
entry an installer wrote after Folio started is seen; it answers the rows the default's rule
reads first and publishes row by row; it wakes the loop (`AppEvent::ProgramsAnswered`) after
each row the request asked for first and at the walk's end, never for the other rows or the WSL and
git facts and the agent folders' variables (T-FRESH-FACTS), which the end's wake brings. A walk a pane waits on runs at normal priority and every
other walk below normal: the request carries its band — urgent for the launch, for a birth, and for
any request made while a pane is in birth (`programs_lane::PaneWaits`, held by each pane in birth) —
the one worker sets it at the start of each walk, and raises a walk already out when a pane starts
waiting (RULES 53's exception). Nothing waits for a walk and it has no deadline: on a warm machine
the launch's walk has answered before the first panes are made and the shell is running before the
first frame; on a cold start the window opens first, the tab says "Terminal" and typed text is held
until the shell starts (measured in DESIGN, 2026-10-08). A walk that
unwinds marks the worker gone and tells the window thread which walk died; the next request
starts another. The git worker reads the place the walk answered at every question
(`git::GIT_LOCATION`), waiting on its own thread until the first walk has answered.

**Every directory watch lives on one worker, the watch steward** (`watch-steward`,
T-DIRWATCH-LIFECYCLE; `bt-app::watch_steward`, the B5 design note's revisions (b)4, (c)3 and (e)3).
`bt_platform::DirWatch` waits on its start (the watcher thread's first read or stream) and on its
drop (the stop and the join), and its three doors now take a `WorkerCtx`, so only a worker can
start one; `DirWatch` is named in `bt-app` only inside the steward (a source guard,
`watch_steward::tests::only_the_steward_starts_or_drops_a_watch`), so only the steward holds or
drops one. The window thread holds an `EarHandle` per ear — each window's files column
(`files_watch`) and preview seats (`preview_watch`), the application's git pages (`git_watch`)
and program-search directories (`programs_ear`), the schemes folder (`dir_news::DirNews`) and
the storage folder (`storage_watch`, named and shallow) — and sends the ear's wanted set with
`EarHandle::want` (a lock and a notify; an unchanged set is not sent). The worker, started by the
first request at `BelowNormal`, serves each changed ear: drops the departed members' watches,
starts the new ones, publishes one report per member (`Armed`, or `Failed` with its cause) into
`watch_steward::REPORTS`, then wakes the loop (`AppEvent::WatchStewardAnswered`); each ear drains
its own reports on its turn. A watch that ends on its own says `DirChange::Ended` and its member
becomes `Failed`; a `Failed` member is tried again once when its reader asks (`EarHandle::want`'s
`rearm`, from `Runtime::refresh_files_dir` for the files column) or when a volume arrives over it
(`Steward::volume_arrived`, called by the `Volumes` signal), never on a turn of the loop.
A worker that unwinds is marked gone, and the next request starts another that serves every open
ear again.

**Keyboard layout Shift tables have one observation worker**
(`folio-layout-tables`, T-KEYBOARD-CTRLALT round 4), started only when
`GetKeyboardLayoutList` returned at least one layout: off Windows the list is
always empty, and there is no thread and no channel (round 7). At application
startup it builds every HKL returned by `GetKeyboardLayoutList`; an active HKL absent from
the application-owned map is offered on a bounded channel without waiting. The
worker reads the layout registry value and loads, copies and frees the System32
layout DLL through `bt_platform::keyboard_layout_shift_table`, publishes before
`AppEvent::LayoutTablesReady`, and the next lookup drains too; no registry or
loader call runs on the window thread. **Each HKL ends in one of two answers,
`Known(table)` or `Unavailable`** (round 7): `Unavailable` when the door answers
`None`, when eight requests are already admitted and unanswered, or when the
worker is gone (a `Disconnected` send or drain turns every pending HKL
`Unavailable` at once). An `Unavailable` HKL is never asked again, and a
Ctrl+Shift+Alt chord on it, like one made while its table is pending, uses the
un-shifted character; a refusal other than the door's `None` writes one
`diagnostics.log` line per HKL. The answer channel holds at most the startup
layouts plus the eight requests, so the worker's send never waits for room.

**The band rule — three tiers, not two.** The event and render loop is
`AboveNormal`; the PTY reader is `Normal`; **every** worker is `BelowNormal`.
The band is set by `bt_platform::spawn_at_priority` as the first statement of
the closure, because Windows hands a new thread `Normal` whatever its creator
stands in; the band call, `set_current_thread_priority`, is the one `unsafe`
boundary for thread priority, and the door itself lives in `bt-platform`'s
`admission`, which forbids `unsafe` and re-exports the vocabulary it lends from
(`bt_effects::admission`, §3.1).
MMCSS is explicitly refused. Some threads stay at `Normal` by RULES 53's
exceptions (playback, first-frame extraction, the two ingress endpoints,
clipboard saves, the three standalone-process workers). The observation and
probe threads that also start at `Normal` today — `bt-dir-watch`,
`folio-video-prewarm`, `folio-video-canplay`, `folio-web-thumb`,
`folio-explorer-probe` and `folio-explorer-deploy` — break the rule. They go
through the door since A1c, at the band they had, and move to the workers' band
in a 0.4.7 ticket.

**Which kind of thread this is** (0.4.6 ticket A1a;
`docs/plans/design/thread-door-2026-09-26.md`, whose revisions (b)–(e) rule over
its earlier sections). `bt_effects::admission` (re-exported whole as
`bt_platform::admission`; moved from `bt-platform` in CC-3) owns three facts, and
forbids `unsafe`. **A thread's role** — `Unset`, `Window`, `Worker(name)`,
`Callback(name)` — is a thread-local written only by its entries:
`enter_window_thread`, once, in `fn main` directly after the argument parse (the
eleven argv doors above it never make a window); `enter_callback(name)` as the first
statement of each OS-owned callback entry — the console control handler, the
toast's `Activated` handler, Media Foundation's `EventNotify`, the `NSURLSession`
delegate, the notification centre's delegate and completions, the Finder open's
completion, `AVPlayer`'s end observer, and wgpu's device-lost and uncaptured-error
callbacks — whose `CallbackScope` names a thread nobody named for the callback's
length and gives it back, even on unwind, and leaves a thread that has a role as
it is (AppKit and the message pump deliver most callbacks on the window thread,
which is `Window` there); `enter_standalone_main`, once per process, for a door
process's main thread (its three callers, since A1c: the `attention` verb's
payload wait and the two Explorer-menu removals); and the thread door,
`spawn_at_priority`, which since A1b lives in `bt-platform`'s `admission`: inside
the new thread it sets the band, then the role `Worker(name)`, then builds a
`WorkerCtx` on the thread's own stack and lends it to the body — private fields,
`!Send`, `!Sync`, made by one function, `bt_effects::admission::lend_worker`,
public for the door alone (since CC-3; the band is the platform's and the
vocabulary is not), whose only callers are the door and `enter_standalone_main` —
the source guard's (3) below holds the product to those two. **A worker-only door takes `&WorkerCtx`**, so code with
none — the window thread, a callback, a thread started outside the door — does
not compile against it; the one such door today is the hand-off's
(`ShellThread::enter`, below §6). **Every thread `bt-app` and `bt-platform`
start comes from the door** (A1c), in the window process and in the door
processes alike, so each of them is a `Worker` by its name. The only threads
left outside it are `bt-pty`'s four and `bt-term`'s resample pool, which stay
`Unset` by design, and `Unset` is never a worker and never the window. **The window
thread's phase** — `Starting`, `Running`, `Exiting` — has four writers at pinned
places: `enter_window_thread` (`Starting`); `loop_running` in
`FolioApp::new_events` on `StartCause::Init`; `exiting` in
`settle_quit`'s `Write` arm (at its head for a person's quit; for an update's
quit, whose write is a receipt the loop waits for with the windows up, once the
receipt's verdict is one that leaves — U-21), at the head of `App::finish`, after `run_app` returns
and in `fn main`'s event-loop build error arm (from `Running` or `Starting`, so a
loop that fails before its first turn still leaves through the exit doors); and
`quit_abandoned` at the head of the `Abandon` arm (back from `Exiting`; from
`Running`, where a cancelled quit or an incomplete save leaves it, nothing). A
writer called off the window thread, or on a transition not its own, changes
nothing and is counted. **An owner-thread wait is admitted** by
`admission::admitted::<D, _>(|token| door(token, …))`: on a thread that is not
`Window`, or in a phase outside the door's, it returns `Refused` without running
the work, and counts it on the door's counter and on the process total, which
`diagnostics::run_footer` writes as the run's last line. Otherwise the work gets
a `WaitToken` for that door alone, which cannot be returned, stored, sent,
copied or made anywhere else, and the call is measured by the meter
`hang_watch::start` installs once (`hang_watch::ADMISSION_METER`): the door's
station is entered before the work — so a call that never returns is already the
station a hang report names — and the station, call-tree node and scope it left
are restored after it, from a cookie the admitted frame keeps; a work that
panics is entered and never left. The doors are the types of
`admission::doors`, one per line of the registry (§5.3). **Every door takes its
token** (A1d): each door's function takes `WaitToken<'_, doors::X>` by value as its
first parameter, so it cannot be called outside an admission, and the admission
stands at the statement that made the call — the preparation around it stays
outside. The composition's commit, birth and window-size doors, the web engine's
controller, environment and rehost, `WindowRenderer`'s present and surface
birth, and the font lookup by name take theirs in `bt-platform` and `bt-render`,
on every platform arm; winit's calls go through `bt-app::owner_door` (title,
caret area, focus, visibility, cursor); `bt-pty`'s three — a shell's birth, a
leaf's resize, the quit's wait for retirements — through `bt-app::pty_door`,
because the shipped `bt-pty` has no edge to `bt-platform` (its `test-shell` feature, for tests only, has one); the first window's GPU through
`bt-app::gpu_door`. The commits inside an admitted batch (a tree's birth, the
window's ground, a page's rehost and its compensation) call
`Compositor::commit_now`, which is `pub(crate)` with seven callers. A present is
two sibling admissions under `during(PresentSeats)`: `PresentFrame`, a declared
batch (compose, configure, acquire, submit, present), then `CompositorCommit`.
A refusal is handled before anything the call would change, on the road the
door's own failure takes.

**The escapes are fenced by one source guard** (0.4.6 ticket A1e; the note's §9.1
as amended, and its revision (g)). `hang_watch::window_waits_tests::every_door_is_where_the_registry_says`
reads the product's source through `bt_source` — `bt-app` and every first-party
package its manifests reach, test modules out by their declaration, `vendor/` out —
and runs nine named assertions, each failure naming its assertion, the row and the
difference:
(1) every first-party package is the product or a declared tool (`bt-corpus`,
`bt-source`);
(2) `WaitToken`, `WorkerCtx` and `admission::doors` are never named inside
`unsafe` or inside a `transmute`, `zeroed`, `MaybeUninit` or `read` expression, and
both halves of `admission` — `bt-effects`', which builds the capabilities, and
`bt-platform`'s, the door — keep `#![forbid(unsafe_code)]` and write no `unsafe`;
(3) one `WorkerCtx` struct literal, in `admission::lend_worker`, called by the
thread door and `enter_standalone_main` once each, and one inherent `impl` and no
derive for `WorkerCtx` and `WaitToken`;
(4) the role and phase writers at their pinned call sites, each after its landmark
(`enter_window_thread` after the parse; `exiting` in `settle_quit`'s `Write` arm,
at `App::finish`'s head, in the build-error arm and after `run_app`;
`quit_abandoned` in the `Abandon` arm; `loop_running` on `Init`; the three
standalone entries), each spelled only as the call `admission::writer(…)`, and
`enter_callback` at its nineteen entries; and `main`'s settles
(T-LAZY-INITIALIZERS-BEFORE-THE-LOOP) at theirs, each spelled only through its
pin's module path: `profiles::settle_registry` as `main`'s first statement, before
the parse, and `persist::settle_storage_dir` in the removal door, before the parse,
and in the claim after the parse; and `explorer_menu::settle_package`
(T-EXPLORER-MENU-PROBE-OFF-THE-WINDOW-THREAD) after the hand-over, once the running
image is resolved, and `settings::settle_notices`
(T-NOTICES-DESTINATION-OFF-THE-WINDOW-THREAD) after it;
(5) no `allow` or `expect` of `clippy::disallowed_methods`, `clippy::style`,
`clippy::all` or `warnings`, at any level, in either path spelling, inside
`cfg_attr` at any depth — only a door's own `expect`, of which there are none until
A2;
(6) `msg_send!`, `vtable(`, `GetProcAddress`, `extern` blocks, `#[link]` and
`#[macro_export]` only with the owners the registry's `# owners` section counts,
and no exported macro naming the vocabulary;
(7) every function that takes a `WaitToken` takes one registry door's and runs its
effect inside its own call: not `async`, returning no closure, future, iterator,
`dyn` object or `fn` pointer, keeping no `'static` closure;
(8) **the closed `Drop` inventory**, which since T-DROP-DOORS (2026-10-17) is
empty: no `Drop` in the product may reach the vocabulary. The thirteen that did —
`DirWatch` on both platforms, `trace_sink::Shutdown`, `AttentionPipe` and
`LaunchPipe` on both platforms, the two video engines, `VideoSeat`, `VideoSeats`,
`PtySession` and WinHTTP's `http::Request` (D-40, D-78…D-82) — are retired
through explicit doors their owners call (`retire_within`,
`close_within`, `shutdown`, `retire_session`, `flush_through_its_door`), and a
`Drop` that finds its door uncalled waits for nothing and says so once
(`bt_platform::door_skipped`); a `Drop` that names a wait, or calls a door or a
pinned body, is red, and the table and its pinned chains stand ready for a row
an owner rules in;
(9) every thread `bt-app` and `bt-platform` start comes through the thread door
(A1c's guard, absorbed under its own name), and `bt-effects` and `bt-compose`
start none;
(10) `bt-effects` waits on nothing (no blocking receive, sleep, park or lock), names
the file system and the environment only inside `file_reads`, names no clock of the
standard library and no `bt_platform` (CC-3); (11) `bt-compose` has no direct
effects: no wait, no file system or environment at all, no standard-library clock,
no `bt_platform` (CC-6a). The world it reads reaches, from each
package, its direct product dependencies and the crates those re-export with
`pub use` — `bt-app`'s calls of `bt_platform::admission::admitted` resolve to
`bt-effects`' function.
It is a check over the stated inventories, not a whole-program analysis: a `Drop`
outside the table that reaches a wait through a helper of its own is not seen, and
neither is an inference-typed `transmute` inside `bt-platform`'s own `unsafe` (the
note's (b)2).

**The update pass runs on the window thread in `Starting`** (0.4.6 U-12,
`update_startup::pass`; the design's startup-recovery row). Directly after
`enter_window_thread` and before anything touches the data directory, it holds
`H\admission` shared, reads `H\journal.json` once (`Lane::Install`) and, only when
a journal is there, asks for `H\lock` and removes a finished transaction's
folder and journal through `install_txn`. Every lock is one non-blocking
attempt; the reads and removals are the start's disk work before a loop exists,
which is §5.3 row 18's reasoning, and no `window_waits.tsv` door covers them
(none of the start's other file work before the loop has one either).

**Results come back three ways**, and the rule for which is the last paragraph
of this section:
(1) `AppEvent` through the event-loop proxy, drained with `try_recv` on the
application layer — all seven `bt-app` lanes and all ten one-shot probes; (2) a
callback run on the worker thread that may do nothing but park a value and nudge
the loop — every thread in `bt-platform`, which may not name `AppEvent`; (3) a
static lock or latch read later, sometimes with an atomic revision beside it.
The split between (1) and (2) is not arbitrary — it is a fact about the crate
graph — and that fact is stated here and nowhere else.

**The lane contract** (D-33; 2026-09-25, 0.4.6 ticket A5;
`docs/plans/design/window-thread-budget-2026-09-25.md` §3 and §R-D). A lane is
a worker the window thread gives requests to and hears answers from without
waiting. Every lane owes eight things, and states the policy each is judged by:
**(1)** a full lane answers the asker at once, and admits no more than its
declared bound — a bounded queue refuses the rest with a terminal answer, a
latest-value lane runs at most its declared rounds and answers the newest
request; **(2)** every request carries an identity its answer carries back;
**(3)** execution order and delivery order follow the declared policy, stated
separately (`Fifo`, or `LatestValue` where "latest" means newest requested and
older-than-adopted is dropped); **(4)** an answer whose target
incarnation has gone is raised in no other target, and an answer older than the
one adopted is not raised; **(5)** every admitted request ends exactly once;
**(6)** the answer is published before the wake, and an answer whose wake was
lost is found by the next drain; **(7)** the answers held for a consumer that
has not drained are bounded; **(8)** a worker that dies leaves every admitted
request a terminal outcome, or the lane a fault the consumer sees. The
declarations are `bt-app::lane`'s constants (`HANDOFF`, `FONT`, `TASKBAR`,
`COMPUTATION`), and `lane_contract_tests` holds each lane to them through an
adapter that drives the lane's own admission, publication and acceptance. **A
lane that fails a claim is not declared conformant**: the failure is a row of
`lane::EXPECTED_FAILURES` with its exact kind and the ledger row that repairs
it, and the suite is red on an unexpected pass, a different failure, a skipped
lane and a claim that exercised no request. The hand-off lane is the reference:
since S-5 it passes every claim (D-70 and D-71 repaid), and since S-4 so do the font, taskbar and
program-walk lanes (D-72, D-73 and D-85 repaid), and since S-8 the computation lane (D-74…D-76
repaid): `EXPECTED_FAILURES` is empty. The ten probes (D-3) and the files, preview, index and git
workers have no adapter yet. **The completion seam** (S-3,
2026-10-11; the side-effects contract, revision (b)7) is `bt-app::lane`'s
product half: a lane takes its worker from an `Executor` and keeps its requests
in a `Ledger<Id, Owed>`, which mints each identity or refuses it at the door and
ends each in exactly one terminal (`Done`, `Failed`, `Cancelled`,
`Superseded { by }`, `Joined { with }`, `WorkerGone`), delivered to its
requester once or to the sink it is owed; the worker ends identities through
`publish` (never a joined one, which ends with the request it joined), the executor
reports the thread's end through `worker_ended`, which ends what is owed and then
wakes the consumer through the wake the ledger is built with, and a
panic inside one request's task fails that request while the worker goes on.
Four claims hold it: **(9)** a superseded request says so; **(10)** a joined
request carries its twin's outcome; **(11)** a failure is said once (or once per
declared streak); **(12)** an orphaned answer reaches its sink. The OS hand-off
lane is built on the seam (S-5, 2026-10-12): its `bt-os-handoff` worker is
started by `Executor::start_worker`, its ledger owes at most 33 identities and
refuses the next press at the door, each hand-off runs in `lane::task`, and its
adapter hands the real lane the suite's scripted executor. The font, taskbar and
program-walk lanes are built on it too (S-4, 2026-10-12), each a latest-value lane on
`lane::Coalescing`: its worker started by `start_worker` on the first request, one run out and
one waiting, a request asked while one waits `Joined` to it when it is the same operation (the
font and taskbar questions always are; the program walk when it asks about the same table) and
`Superseded { by }` the newer when it is not, every terminal taken by the application in mint
order, a failure said once per streak and never retried on its own. The computation lane is
built on it (S-8, 2026-10-12) as three shares of `bt-app::computation_lane`, each a
first-in-first-out `lane::Queue` with a ledger of its own — formulas, decodes and glances on
`bt-math-worker` (bound 196), resamples on `bt-image-scale-worker` (68, a newer size for the same
picture superseding the one waiting and the same size joining it), printed paths on
`bt-path-verify-worker` (512) — each bound a sizing choice, what one pane's session holds queued
for that share (one hand-out pass of one pane; two panes or windows asking at once reach it
sooner), a refused pane task given back to its pane and only the refusing share's work stopped
for that hand-out, a refused thread start pausing the pane's hand-out until its next new input,
a `Failed` request settled as its surface's own error or held by its pane, asked again only by new input to that surface (for a pane: a resize, a scroll, or output that changed the task's content),
every request owed to the tab or window that asked and a gone asker's request let go by the
drain into the lane's ignoring sink, one thread's death observed per share — its own requests
`WorkerGone` while the other two keep answering — and then the whole feature turned off once,
with its notice. Each share has an adapter in the suite (`LaneName::Computation`,
`ComputationScale`, `ComputationPath`). **The git mutation lane** is built on it
(T-GIT-MUTATIONS-ON-THE-STORAGE-WORKER, 2026-10-13): a Git page's writes and checkouts left the
read worker for `bt-app::git_mutation_lane`, one first-in-first-out `lane::Queue` share per
repository with a ledger and a `bt-git-mutation` worker of its own, made by the repository's first
press and let go once the window thread holds none of its requests and its ledger owes none — a
closed page's verb still running keeps its repository's one share, worker and turn. It keeps the
storage rule of the table above for git — **serialised per repository**, an identity per verb,
every verb's outcome kept as its receipt, nothing coalesced — beside the storage worker and not on
it: a git verb is a command to a program that owns its own files and locks, not a conditional
write of bytes Folio owns (B6). Its bound is what one Git page can hand it (`MUTATION_BOUND`: a
write for each status row, `git::GIT_STATUS_CAP`, each held to one in flight, and the page's one
checkout). A verb that never ran — refused at the door, or still in line when its worker ended —
reaches the page as its receipt with `GitFault::NotRun`; a verb whose task failed, after git may
have run it, as `GitFault::Unfinished`, and the page reads the repository again. Every receipt
and every reading is owed to the repository cache that asked (`git::GitCacheId`, carried by the
cache through a dock, a pop-out or a move into another tab), found where it stands now by one
function (`OpenPages::resolve`, T-GIT-RECEIPTS-FOLLOW-A-MOVED-HOST): a page that moved while git
worked still gets its answer, and only a page that has gone — no open window holds its cache —
has its receipt end in the lane's ignoring sink.
The read worker's questions take turns with the verbs through the lane's `RepoTurns`: a question
waits for the verbs its repository's share had minted when it was asked and for a verb running
there — at most those verbs, each one git child under `GIT_COMMAND_TIMEOUT` — and a verb pressed
after it waits for it, so later presses never lengthen a read's wait; a verb starts only while no
read of its repository runs. A reading is never taken in the middle of a verb. A question waits
in the read worker's line, never on its thread (T-GIT-READS-PER-REPOSITORY): one whose turn has
not come is parked (`ReadTicket::begin`), keeping its place in the turnstile so later presses still
wait for it, and the one read worker answers other repositories' questions — draining and
coalescing its channel — meanwhile; a verb's end that may bring a parked read's turn nudges the
worker, which looks at its parked reads again after every drain of its channel before it waits
for mail, and takes those whose turn has come before the questions not yet asked. A read also
waits while a read of its repository asked before it still waits, so a repository's reads begin
in the order they were asked (a history page never before the page it continues). Its adapter is `LaneName::GitMutation`. The
clipboard is on the seam since S-7 (T-CLIPBOARD-LANE, `clipboard_lane`, registry row 26 done): one
`bt-clipboard` worker, a FIFO share on `lane::Queue` started by its first request, serves every
read and write of the clipboard through the asking window's own door (`WindowHost::clipboard`),
and `bt_platform`'s three clipboard doors take its `WorkerCtx`; a window owes up to
`clipboard_lane::PASTES_OWED` pastes, queued in the order pressed, and one copy, a newer copy
ending the older `Superseded`; it withdraws a paste whose aim has gone or that outlived
`clipboard_lane::PASTE_DEADLINE` or the held-input cap (`Cancelled`, the seam's first adopter),
and a withdrawn or replaced request leaves the worker's line (`lane::Queue::withdraw`); the
person's input to a pane waits behind the pastes it is owed, in one queue per pane
(`clipboard_lane::PasteHold`), and follows each paste's bytes; `LaneName::Clipboard` keeps every claim,
including `AWithdrawnRequestEndsCancelledOnce` and `AWithdrawnRequestLeavesTheLine` (`docs/ARCHITECTURE-GUARDS.md`, *Lane contract and
the completion seam*). The storage worker (`persist::StorageLane`, `session-writer`) is on it since
T-STORAGE-WORKER-ON-THE-SEAM (D-97 repaid), with a line of its own on `lane::Ledger` and
`lane::Executor`, as the hand-off lane is: its one worker is started by `Executor::start_worker`;
every job of every kind — the session's writes and its launch backup, an update trial's receipt
and its hand-over, the four hand-editable documents' writes, re-reads and quit copies, and the
preview's saves — is admitted by the lane's ledger under the queue's lock, or refused at the door
once no worker serves it or at its bound (`persist::STORAGE_BOUND`, 50: the fixed askers' 18 and
the preview's 32, which the preview's own desk refuses past first); each job runs inside
`lane::task`, so a panic in one is that request's `Failed`, said once, and the worker goes on; and
the worker's end ends every request still owed `WorkerGone` and wakes the loop. What stays its
own: one FIFO with its one `recv`, the trial's receipt served ahead of what is queued, and each
kind's own answer road — a store's or a buffer's request is read from its road only once its
terminal has been taken (`persist::OnTheWorker`), while the session's, the backup's, the
receipt's and the hand-over's readers read their roads and leave the identity to the lane's
sink. Its adapter is `LaneName::Storage`.
**The return rule:** a lane whose
answer is the latest value of one fact publishes into a slot the window reads
(3) and wakes the loop through (1) or (2); a lane whose every request is owed
its own answer publishes through a channel the loop drains after the wake (1)
in `bt-app`, or through a parked value and a nudge (2) in `bt-platform`, which
may not name `AppEvent`.

### 5.2 What must stay on the window thread

Under the current interfaces these are **native affinity**, not habit. **IME** —
`Window::set_ime_cursor_area` (`Runtime::apply_ime_cursor_area`), the platform
system-caret update (`place_system_caret`) and the caret destroy
(`vacate_system_caret`, `window_blurred`, `let_go_of_this_window`); the first two
are told from `flush_ime_cursor_area`, the destroy from those three. **The web view's controller and
native views** — `Runtime::sync_web_page`, `advance_web_page`,
`apply_web_outcomes` and `window_moved` act on live native views, and
`bt-platform::macos_webview::WebHost::request_controller` explicitly takes the
window-thread marker. **DirectComposition** — the covered-rectangle update and
the commit inside `Runtime::present_seats_and_commit`. **Window focus,
visibility, title and cursor** — `focus_window`, `set_visible`, `set_title`,
`set_cursor`, `request_redraw`.

Clipboard acquisition needs a platform-specific contract, not an assumption that
every clipboard object can move to a generic worker. **Short owner work may
stay**: accepting completions, model transitions, bounded input admission, hit
testing, and producing frame candidates.

### 5.3 The exception list — window-thread calls that block outside the process

Numbered because each is an exception and each carries an owner. A call not on
this list that blocks on something outside the process is a defect.
"Ticket to be issued" means the version is ruled and the id is not yet minted.
The single-instance claim is not a row: both its claim lock and its shared
`sweep.guard` lock use `LOCK_NB`; an exclusive sweep answers
`ClaimRefusal::Sweeping`, never an owner-thread wait.

**The table is generated** (2026-09-26, 0.4.6 ticket A1a): its one source is the
registry `crates/bt-app/src/window_waits.tsv`, and
`scripts/dev/generate-window-waits-table.ps1` writes it here;
`hang_watch::window_waits_tests::the_architecture_table_is_the_registry` fails the
build when the two differ. The registry's `# doors` section is the door types of
`bt_platform::admission::doors`, one per line, held equal to them by
`every_door_type_is_a_registry_line_and_says_what_the_line_says`: each door names
the row it serves, the `hang_watch` station its meter enters and the phases it is
admitted in (§5.1). Rows 16b and 23 were found by the thread-door note
(`docs/plans/design/thread-door-2026-09-26.md`, revisions (c)3 and (e)2) and are
`pending`: recorded, not ruled.

Since A2a (2026-09-26) the registry has two more sections the table does not
render. **`# entrances`** lists the cross-crate entrances that left the
vocabulary because their signature is the door — each takes, on every `cfg` arm,
exactly `WaitToken<'_, doors::<its door>>` (the source guard's assertion 9).
**`# effects`** lists the **effect functions**: the functions whose own body
holds a listed effect, with their entries and counts, kind, authority and the
door they serve — today the seven inside a registered door
(`gpu_door::open_first_window`, `SessionWriter::close` and `wait_for`,
`pty_door`'s three, the macOS `WebHost::request_environment`), held equal to the
door bodies by `the_effects_section_is_the_effect_functions_inside_the_doors`.
A2e puts one `expect` on each; revision (k) allocates the rest.

<!-- window_waits.tsv: generated by scripts/dev/generate-window-waits-table.ps1; edit the registry, not this table -->
| # | status | call | where | disposition |
|---|---|---|---|---|
| 1 | done | `ShellExecuteW` / `NSWorkspace::openURL:` — synchronous, no timeout; the measured ~1.4 s Ctrl+click stall | `bt-platform::handoff::{windows_handoff,macos_handoff}::hand_over`, reached from `Runtime::open_local_path`, `reveal_in_explorer`, `open_local_path_verified`, `reveal_verified`, `open_preview_link`, `hand_url_to_the_browser`, `activate_local_image_path`, `open_font_settings` | **done** — *a hand-off to the system runs on its own lane, and the window that receives it may take the front* (`DESIGN.md`, 2026-09-22) |
| 2 | open | the marks lock: a wait with no deadline behind our own writer (the profile install's, or the start-time carry pass's repair of another agent's file, which holds it across its write; a press on the same agent's row never waits for that one: it finds the family's latch taken and writes nothing, 0.4.10 plan row 67b, review N2), then `try_lock` and `sleep` up to `OUR_TURN` = 2 s for a holder in another process (`DESIGN.md`, 2026-09-23), then a dated `$PROFILE` copy, an atomic write and two marks writes | `Runtime::enable_via_profile` → `begin_profile_install` → `profile_runtime::install_recorded`, on the `powershell-profile-install` worker; the agent hook installs (`Runtime::apply_claude_hooks`, `apply_codex_notify`, `apply_copilot_hooks`) → `attention_ownership::record` (the thread-door note, revision (k)9 item 1; the PSReadLine install and launch-time upgrade that also held it retired with T-INTEGRATION-INJECT-2-BUILD) | **0.4.4** — storage lane; the enable and removal halves are already on workers, the install half is not |
| 3 | done | `psreadline::apply_recorded` — nine files, ~429 KB, under the same lock | `Runtime::apply_psreadline` | **done** — *retired with the install it wrote* (T-INTEGRATION-INJECT-2-BUILD, `DESIGN.md` 2026-10-17): Folio no longer writes PSReadLine into Documents; its own copy is written on the pane-birth worker (`shell_integration::install_psreadline_module_at`), and the earlier copy's removal runs on its own worker (`psreadline::begin_legacy_removal`); nothing of it is left on the window thread |
| 4 | done | `psreadline::installed_copy` — a recursive walk of the module directory | `Runtime::refresh_psreadline_installed` | **done** — *asked on a worker, once per launch and after each removal* (T-INTEGRATION-INJECT-2-BUILD, `DESIGN.md` 2026-10-17): `psreadline::begin_legacy_observation` publishes whether the earlier copy is there, and the settings dialog reads that answer (`psreadline::legacy_copy_present`) and never the disk; nothing of it is left on the window thread |
| 5 | done | `bt_platform::monospace_font_families()` — the machine's whole font collection, enumerated inline; the traced cause of the frozen gear | `settings::monospace_family_files` ← `apply_stored_terminal_font` | **done** — *the font list is walked only on its lane, by a numbered request; the face in settings.json is found by its name* (`DESIGN.md`, 2026-09-24); what is left on the window thread is `bt_platform::monospace_family_named`, one family asked of the system collection (station `font family lookup`), measured at 2.6–3.4 ms cold against the walk's 71–80 ms on the development machine |
| 6 | done | `search::scan_history` / `scan_volatile` — the pattern re-run over every frozen line on every keystroke in the find box | `Runtime::refresh_search`, from the keystroke roads (`search_field_key`, `toggle_search_flag`, `search_ime`, `open_search`) and from `publish_frame_inner` | **done** — *a changed search scans one slice of history on the keystroke's frame and the rest on the following turns* (`DESIGN.md`, 2026-09-24; ticket 51). Not the observation lane: the frozen plane is the session's and mutable, so a worker needs a copy per question or an ownership change in `bt-transcript`; the bounded walk stays on this thread, one `search::SEARCH_HISTORY_SLICE` per keystroke and per turn (`Runtime::advance_search_scan`) |
| 7 | done | macOS `defaults read -g AppleLocale` and `locale -a`, blocking, no timeout, on the pane-birth road | `bt_platform::read_system_locale_declaration`, which since T-OS-SIGNALS-MAC runs only on the locale cell's worker (`locale_declaration::LocaleCell::serve`), both children within one ten-second budget (`bt_platform::probe_outputs_within`); the two product call sites (`shell_integration::shell_command`, `derive_environment_for_birth`) read what the cell holds (`locale_declaration::held`, one lock) | **done** — *the locale a new pane is told is read on its own worker, asked again when the system says it changed, and a birth reads what the cell holds; a cold first pane waits in birth, never on this thread* (`DESIGN.md`, 2026-10-11); held by `locale_declaration::tests::row_7_no_birth_reads_the_locale_itself` |
| 8 | done | `bt-platform::macos_watch::DirWatch::start_scoped` and, on Windows, `windows_impl::DirWatch::start_scoped` wait on `listening.recv()` with no deadline and join the watcher on their refusal arm; each `Drop` did `SetEvent` then an unbounded `join()` until T-DROP-DOORS; the watch is now retired through `DirWatch::retire_within` (a `WorkerCtx` door, its join bounded by `DIR_WATCH_RETIRE_BUDGET`, 2 s) and its `Drop` waits for nothing | the watch subscriptions, which since T-DIRWATCH-LIFECYCLE start, change and drop on the `watch-steward` worker (`watch_steward::WatchSteward::serve`): the window thread's ears — `files_watch`, `git_watch`, `preview_watch`, `programs_ear`, `DirNews` for the scheme watch, and the storage folder's named shallow `StorageWatch` ear — only send their wanted sets (`EarHandle::want`, a lock and a notify) and drain the worker's reports (`EarHandle::take_reports`, one lock) | **done** — *every directory watch starts, changes and ends on the watch steward, and the window thread holds none* (`DESIGN.md`, 2026-10-11); since T-DIR-WATCH-ONE-THREAD every watch is a member of one `DirWatchSet` on one `bt-dir-watch` thread, and the set's own waits — `DirWatchSet::enlist` for a member's first word, `DirWatchSet::retire_within` for its thread, and on macOS `DirWatchSet::open` for the new thread's first word (and its join on a refused start) and `resolve` for the root's canonical path and metadata — take a `WorkerCtx` and are worker door bodies of `# effects`, and each `Drop` stays a row of the closed `Drop` inventory, now reached on the steward's thread alone; T-DROP-DOORS (D-40's remainder): the steward retires every watch it lets go of through that door — a departure, a watch that ended, a replaced member — and a watcher past the bound is let go with its handles and said once |
| 9 | open | surface acquire, queue submit, swapchain present, surface configure, DirectComposition size and commit | `Runtime::present_seats_and_commit` | **0.5** — presentation lane; the present mode itself comes from `get_default_config` and has no owner |
| 10 | open | device recovery's `pollster::block_on(rebuild_after_device_loss)` plus deliberate 150 ms and 450 ms sleeps across three attempts | `FolioApp::recovered_from_a_lost_device` | **0.5** — an explicit asynchronous state machine |
| 12 | open | the synchronous `ResizePseudoConsole` round trip | `Runtime::flush_pending_pty_resize`, and `ShellSession::apply_owed_resize` when a shell born after the size moved lands | **0.5→0.6** — session lane; moving it must preserve the ordering this function represents |
| 13 | done | `sample_window_place` — 4 to 8 syscalls, at three call sites for one instant | `drain_pty`, `advance_strip_animation`, `FolioApp::user_event` | **done** — *where the window is gets asked once per turn, at the turn's head; the drain and the strip tick read that answer* (`DESIGN.md`, 2026-09-24); one writer, `Runtime::observe_window_place`, also called at a window's birth and by an attention delivery between turns; each probe has its own station |
| 14 | done | `Window::set_title` at five call sites with no throttle | `drain_pty`, `activate_tab`, `dress_new_window`, `finish_synchronized_update_if_due`, `finish_rename` | **done** — *the window's title is one wanted value, written to the system only when it changes and at most once a frame* (`DESIGN.md`, 2026-09-24); the one remaining call is `Runtime::flush_title`, on this thread by §5.2 |
| 15 | ruled to stay | `bt_pty::wait_for_retirements` — a bounded `Condvar::wait_timeout` on the way out | `FolioApp::settle_quit`, `QuitStep::Retire` | **ruled to stay** (`T-QUIT-HAS-A-DEADLINE`, `T-QUIT-TIMEOUT-PROCEEDS`) |
| 16 | ruled to stay | `SessionWriter::wait_for` — `recv_timeout(SESSION_SAVE_BUDGET)` on the synchronous save | the quit write; the system's end of the session (`FolioApp::settle_session_end` → `session_end::settle` → `SessionStore::save_for_the_systems_end`, its one wait the drain of the edits handed over ahead of the document, T-ENDSESSION-SAVES) | **ruled to stay** — a timeout sets `stalled` and quit proceeds; a disconnect stops quit |
| 16b | pending | `SessionWriter::close` — a bounded poll for the storage worker's end, which its executor tells the lane's ledger as its last act (T-STORAGE-WORKER-ON-THE-SEAM) | `SessionStore::close` ← `App::finish`, on the way out | **pending** — found beside row 16 by the thread-door note's revision (c)3 (`docs/plans/design/thread-door-2026-09-26.md`), recorded and not ruled (`DESIGN.md`, 2026-09-26, *every thread that runs Folio's code has a role, the window thread has a phase, and each owner-thread wait is a door the registry lists*); bounded by the writer's own budget, past which the writer is left to process exit; its door is `SessionWriterRetire` |
| 17 | ruled to stay | `trace_sink::flush` — `recv_timeout(FLUSH_TIMEOUT)` | the way out of `fn main` | **ruled to stay** (`T-TRACE-OFF-THREAD`) |
| 18 | ruled to stay | `launch_wire::hand_over`, bounded by `HANDOVER_BUDGET` | `fn main`, before the loop exists | **ruled to stay** — there is no loop yet to be blocked |
| 19 | ruled to stay | `OutputRing::try_pop`, `InputRing::try_push` — both bounded to one lock, never split, never partly taken | `ShellSession::drain_shell_output`, `offer_pty_input` | **ruled to stay** — this is the design |
| 20 | open | `fs::rename` (a preview file's or a files row's rename) | `rename_preview_file`, `rename_files_row` (reached also from the open editor at a close, the quit's `Save` and its photograph commit) | **0.4.4** — storage lane, with document-revision preconditions and receipts rather than a generic "background job finished" toast; the four hand-editable documents' writes and re-reads left this row for the storage worker's request protocol (T-STORAGE-WORKER-REQUEST, `DESIGN.md`, 2026-10-11), and every interactive preview save left it for the same protocol (S-6a, T-PREVIEW-ON-THE-STORAGE-LANE, `DESIGN.md`, 2026-10-13); the quit's and the stop's preview saves left it for the same protocol (S-6c, T-QUIT-AND-STOP-SAVES, `DESIGN.md`, 2026-10-18), the stop's copies of what did not land for row 20b; the renames are owed a ticket of their own (named in S-6c's report; T-RENAMES-ON-THE-STORAGE-LANE); the diagnostics append left this row for `diagnostics.log`'s own writer thread, `bt-diagnostics`, and row 30's settle on the way out (T-DIAGNOSTICS-NOTE-OFF-THE-WINDOW-THREAD, `DESIGN.md`, 2026-10-24) |
| 20b | ruled to stay | the recovery copies a stop that cannot ask makes after the storage worker's end: each buffer whose save did not land — refused, met another writer's bytes, or unanswered when the worker ended or was let go at its bound — and each body a save sent that did not land (R1), copied create-new into the data directory's `recovered` folder (`preview::keep_in_recovered`), never over the file | `App::finish` → `App::keep_what_the_stop_did_not_save` → `preview::StopKeeps::keep` → `PreviewPool::kept_after_the_stop`, after `SessionStore::close` (row 16b), on the stop's two roads (`FolioApp::fail`, `exiting`) | **ruled to stay** (`DESIGN.md`, 2026-10-18, S-6c's brief): the process is leaving and no turn follows; the storage worker that could take the copies has ended (or was let go at row 16b's bound), so there is nobody to hand them to; bounded by one durable create-new write per buffer that did not land, with no clock of its own (the disk's own time); every write to the person's file has left this thread — the stop hands each dirty body to the worker as a press does, and the worker serves it inside row 16b's bound |
| 20c | ruled to stay | the recovery copies the system's end of the session makes once its document's wait is over: each dirty preview buffer whose save did not land — refused, met another writer's bytes, or unanswered when the wait ran out — and each body a save sent that did not land (R1), copied create-new into the data directory's `recovered` folder (`preview::keep_in_recovered`), never over the file; and each hand-editable document still owed (`keep_owed_documents_over`, its loss said in `diagnostics.log` only) | `FolioApp::settle_session_end` → `FolioApp::keep_what_the_systems_end_did_not_save` → `Runtime::keep_what_the_systems_end_did_not_save` → `PreviewPool::kept_after_the_stop`, after `SessionStore::save_for_the_systems_end` (row 16), on the first `WM_QUERYENDSESSION` of a span | **ruled to stay** (`DESIGN.md`, 2026-10-21, T-ENDSESSION-SAVES, coordinator's ruling): the system may end the process the moment this turn returns, and the one budget is spent; the storage worker is alive but may be what is stalled, so nothing handed to it now can be counted on; bounded by one durable create-new write per buffer (and per owed document) that did not land, with no clock of its own (the disk's own time); every write to the person's file has left this thread — the road hands each dirty body to the worker as a press does, ahead of the session document whose wait drains them; nothing is taken from any window, so a session taken back finds every buffer as it stands, dirty where its save did not land |
| 21 | open | a web page coming up: `CreateCoreWebView2CompositionController` on the first page of the process (88–269 ms synchronous, ~4,500 page faults: the engine's in-process half loading), then one engine dispatch of 70–303 ms on the message pump before the controller's callback; later pages ~3 ms and ~50 ms. `CreateCoreWebView2EnvironmentWithOptions` 10–38 ms on the first page, the install burst 2–6 ms. Measured headless on the development machine (ticket 43); the owner's next89 run held 4,099 ms | `WebSeat::step` → `WebHost::request_controller` (station `request_controller`), and the pump after it (station `message pump`); `WebSeat::start_environment` (station `request_environment`) | **open — narrowed by ticket 54**: the environment is asked for once on an idle turn after startup (`Runtime::warm_web_engine`, station `warm_web_engine`), which takes its 8.5–39 ms out of the first page's gesture; the environment starts no runtime process (measured), so the controller and the pump dispatch are still the first page's, and a new ruling is owed for them (D-64). **Narrowed again by ticket 60 (ruled 2026-09-25, option A):** for a profile that has opened a page (`web_pages_used`), the controller call (≤ 590 ms worst on the clean VM) moves to a quiet idle turn under `make_spare_web_controller`, and the first eligible page's window-thread cost is the rehost walk (`adopt_spare_web_controller`, 11–73 ms on the VM) and a navigate — 2318 → 146 ms median to the first page in spike 59. Still the first page's: a profile's first-ever page, a page that arrives before the spare has landed, and every page after the spare is used (~0.6 s warm, ~2.3 s cold); open for 0.4.6. Not movable to a lane: WebView2 refuses an environment used from any thread but the one that created it (`0x802A000C`, measured), so the environment, the controller and the engine's callbacks all belong to the window thread with the controller (§5.2); the pump after the first page is named per message since ticket 64 |
| 22 | done | `Window::set_ime_cursor_area` — `ImmSetCompositionWindow` + `ImmSetCandidateWindow`, answered by the input method; the owner's next93 caught 15 + 85 ms in one turn and a single call of 3,138 ms under load | `Runtime::apply_ime_cursor_area`, reached before ticket 63 from every offer: `publish_frame_inner`, `repaint_preview`, `reoffer_ime_cursor_area`, the turn's offer | **done** — *the input method's caret area is one wanted value, told to the system at most once a turn and only when it moved* (`DESIGN.md`, 2026-09-25); the one road is `Runtime::flush_ime_cursor_area`, from the turn's tail and from `Ime::Enabled`, on this thread by §5.2. A single slow answer still holds the thread; the repetition is gone |
| 23 | pending | `pollster::block_on(GpuContext::open(…))` — the first window's adapter, device and surface, asked for and waited on | `Runtime::create` ← `FolioApp::resumed` | **pending** — found by the thread-door note's revision (e)2 and recorded, not ruled (`DESIGN.md`, 2026-09-26, *every thread that runs Folio's code has a role, the window thread has a phase, and each owner-thread wait is a door the registry lists*); it stays on this thread (coordinator, 2026-09-26), its door is `GpuOpen`, and it moves when device recovery rebuilds on a worker (B9, D-42) — D-77 holds it until then |
| 24 | open | the data directory's endpoints start: on Windows each of `AttentionPipe::start` and `LaunchPipe::start` waits `recv_timeout(5 s)` for its listener's first word and, on a refusal or a timeout, joins the listener; on Unix each binds its socket synchronously | `Runtime::create` → `open_the_data_directorys_endpoints` → `attention_wire::open`, `launch_wire::open` | **open** — found by the thread-door note's revision (k)9 and ruled interim (`DESIGN.md`, 2026-09-27, *five window-thread waits the thread-door survey found are registry rows 24–28*): retained on the window thread, bounded by 5 s per endpoint for the first word plus a join of a listener already told to stop, so the total is not proven; repaid by B11 (version: owner); its door will be `EndpointStart` |
| 25 | done | a video seat's engine shut down outside a `Drop`: `video::engine::Engine::shutdown` (Windows) or `macos_player::Engine::shutdown` (macOS) — until T-DROP-DOORS a 2 ms poll of the engine's stopped flag up to `SHUTDOWN_BUDGET` (2 s), then the join; now the door sends `Shutdown` and lets the thread go | `VideoSeats::{close, open, put}` from `Runtime::sweep_video_seats`, `retire_faulted_video_seats`, `stop_video_on`, `hide_file_peek`, `play_video_file_on`, `promote_file_peek`, `carry_the_recordings_of_moved_panes` | **done** — T-DROP-DOORS (D-80): *a video engine is shut down through an explicit door, not by its drop*, and the door waits for nothing: `Engine::shutdown` (both platforms) tells the engine thread to stop and lets it go, so each of the seven direct-close roads costs one channel send per engine on the window thread (the residue) and a sweep of N seats is N sends; `VideoSeat` and `VideoSeats` have no `Drop`, every road that ends a window shuts its seats down (`Runtime::let_go_of_this_window`), and an engine dropped without its door makes the same request and says so once; the one wait for the engine threads to leave is the process's, at exit, inside row 27's door `MediaQuiet` |
| 26 | done | the Windows clipboard's open: `retry_open_clipboard` sleeps 5, 10, 20 and 40 ms between five `OpenClipboard` attempts | `windows_impl::{clipboard_text, set_clipboard_text}` and `WindowsClipboard::begin`, from the copy and paste gestures | **done** — *the clipboard is asked on its own lane, and a paste's bytes land where the press was, in the order the person typed* (`DESIGN.md`, 2026-10-17; T-CLIPBOARD-LANE): every road that opens the clipboard — the copy's write, the fields' and the quick edit's text, the terminal's payload (the picture's open with it) — is a request on the `bt-clipboard` worker (`clipboard_lane`), and the doors (`bt_platform::{clipboard_text, set_clipboard_text, clipboard_payload}`) take its `WorkerCtx`, so no window thread can call them; the five opens and their 75 ms of sleeps are that worker's one declared contention wait (side-effects contract C5 rule 3), each pause through `bt_platform::wait::sleep_within`; it repays the interim stay ruled 2026-09-27 |
| 27 | open | the media session's way out: the engines the windows let go of, waited for on the engine ledger's `Condvar` within `SHUTDOWN_BUDGET` (2 s), then `Readers::quiet_within(MEDIA_QUIET_BUDGET)` (1.5 s) for first-frame readers still inside Media Foundation, then `MFShutdown` | `fn main` → `video::shutdown_media_session`, after the loop returns | **open** — T-DROP-DOORS (D-80, the scope revision (m) added) moved it into one owner-thread door, `MediaQuiet` (Exiting), admitted in `fn main` after the loop returns: the engine ledger's wait in the door's own body (the engines every window's teardown let go of, within `SHUTDOWN_BUDGET`, 2 s), then the readers' quiet (`MEDIA_QUIET_BUDGET`, 1.5 s); each a configured wait deadline (the mutex taken first, so not an elapsed-time guarantee), what still stands past either is said and the platform goes down over it, and `MFShutdown` after them, the platform's own call, has no deadline; a refusal leaves the platform to the process's end. It stays open for one owner ruling: whether `MediaQuiet` joins revision (b)6's closed C7 list of owner-thread effects, as rows 15–17's doors did (a new member needs that ruling), or the way out's media waits move to a worker |
| 28 | open | an update's trial takes the data directory's claim: `update_trial::take_the_claim_within` tries every 100 ms until the old build lets go | `fn main`, before `LaunchHandOver` (trials only) | **open** — found by the thread-door note's revision (k)9 and ruled interim (`DESIGN.md`, 2026-09-27, *five window-thread waits the thread-door survey found are registry rows 24–28*): retained on the window thread before the loop, bounded by `CLAIM_WAIT` (30 s) plus one last try; repaid by B11's startup claim ownership, unless the owner rules it stays as row 18 does (version: owner); its door will be `TrialClaim` |
| 29 | ruled to stay | an update's exit guard at the process's end: `update_handoff::leave_armed` runs the guard on a worker of its own and waits `recv_timeout(LEAVE_WITHIN)` (75 s) for its answer — the wait for the applier's decision, the election, the start, its acknowledgement, the fallback | `fn main`, after the loop (only after *Restart to update*) | **ruled to stay** (`DESIGN.md`, 2026-09-28, *every road process of an update leaves through one exit guard*): the loop has returned and every window is gone; the process must not end before the start that replaces it is delivered, and the wait is bounded; during it no window of this process exists, so the person sees Folio gone until the applier's trial or the replacement appears, and the message box appears when nothing was delivered: at the latest at the bound, earlier when every start has already failed. The box itself is shown on this thread after the wait (`bt_platform::standalone_alert`, U-32) and is synchronous: the process returns when it is answered or at the latest after `STANDALONE_ALERT_WITHIN` (15 min), when macOS takes its system alert away or Windows's ownerless `MessageBoxTimeoutW` returns |
| 30 | ruled to stay | `diagnostics::settle` — a fence on `diagnostics.log`'s writer queue, answered within `recv_timeout(SETTLE_WITHIN)` (= `FLUSH_TIMEOUT`, 1 s) | the way out of `fn main` (its tail and its build-error return), before the run's footer; the answer to `WM_ENDSESSION(TRUE)` (`session_end::fence_the_log`, plan row 201); and, on macOS, the answer `NSTerminateNow` to AppKit's quit, before it is given (the same `fence_the_log`, through `session_end::at_the_systems_quit`, 0.4.10 plan row 17) | **ruled to stay** (`DESIGN.md`, 2026-10-24, *`diagnostics.log` has one writer thread*; T-DIAGNOSTICS-NOTE-OFF-THE-WINDOW-THREAD: the wait has a row of its own beside row 17's, so every wait the registry knows is listed): the loop has returned; past the bound what is still queued is let go with the process, as row 17's flush lets the trace go. Ruled 2026-11-03 (plan row 201): also admitted at `WM_ENDSESSION(TRUE)`, once for the process and within its own bound, whatever became of the question's save (the end drives no write) — the system may end the process once that message is answered, and a process it ends never reaches `fn main`'s way out. Ruled 2026-11-04 (0.4.10 plan row 17): also admitted before AppKit's quit is answered `NSTerminateNow`, through the same `fence_the_log` and once for the process with it, within its own bound — that answer lets `-[NSApplication terminate:]` go on to `exit()`, so `fn main`'s way out is never reached there either |
| 31 | ruled to stay | the run's icon in the notification area, on the window thread (Windows): `Shell_NotifyIconW`, a synchronous call into the shell's process, and the icon's menu, `TrackPopupMenu` with `TPM_RETURNCMD`, a nested modal loop | `bt_platform::tray::TrayIcon::{put_up, change}` and the host's procedure on `TaskbarCreated` (the add, the change, the add again) and on a click in version 0's shape (the version asked for again), reached from `FolioApp::settle_tray` and `FolioApp::tell_the_tray`; `bt_platform::tray::track_tray_menu`, reached from the host's procedure on a message it posted itself after a person's right click or menu key | **ruled to stay** (`DESIGN.md`, 2026-11-19, 0.4.10 plan row 87, part 87b, R14): the call runs when the icon is put up, when what it shows changes (told only what differs, `TrayStand::tell_the_icon`) and when the shell comes back, never once a frame; a busy shell can cost one tell up to four of those calls (a change refused, the add refused, the probe accepted, the version: `tray_next_shell_call`, 2026-11-19 re-review N-R4), each bounded by the shell's own answer, and still once per real change; an icon whose version the shell refused asks for it once more on each person's click (re-review P2-R1), not on a hover; the menu runs only while a person holds it open, as a window's own menu does, and the loop goes on dispatching inside it; the formula menu's `TrackPopupMenu` and the taskbar's `ITaskbarList3` stand on the same footing |
| 32 | ruled to stay | the UI Automation publication's one lock: `UiaHook::publish` swaps a window's `Arc<WindowText>` under it, and a provider on one of UI Automation's threads holds it only to copy the `Arc` (`Shared::snapshot`); nothing else is done under it, so the window thread waits at most for one `Arc` copy | `Runtime::flush_uia` → `UiaHook::publish`, on the clock run, only once a client has asked | **ruled to stay** (`DESIGN.md`, 2026-10-27, *A window tells UI Automation what its terminals say*; T-UIA-SKELETON ruling R4, the coordinator's, 2026-10-27): a mutex around the snapshot pointer, held only to swap or copy, and no new package (CONVENTIONS 4.6) |

**The doors** — one `bt_platform::admission::doors` type per line of the registry's `# doors` section; the station is the `hang_watch` station its meter enters. Every door takes its token by value, minted where the line says (A1d).

| door | row | station | admitted in | call | minted at | measures |
|---|---|---|---|---|---|---|
| `FontFamilyLookup` | 5 | `FontLookup` | Running | `bt_platform::monospace_family_named` | `settings::monospace_family_files` | one call |
| `PresentFrame` | 9 | `RenderCompose` | Running, Exiting | `WindowRenderer::present_frame_with_phases` | `Runtime::present_seats_and_commit` | one window's present |
| `CompositorCommit` | 9 | `CompositorCommit` | Running, Exiting | `bt_platform::Compositor::commit` | `Runtime::present_seats_and_commit`; `WebSeat::stand_parked`, `WebSeat::adopt`; `SpareSeat::advance`, `SpareSeat::retire` | one call |
| `CompositorBirth` | 9 | `CompositorBirth` | Running | `bt_platform::Compositor::new`, `bt_platform::spare_parent` | `Runtime::create`, `Runtime::open_window`, `Runtime::make_spare_web_controller` | the tree and its commit |
| `CompositorWindowSize` | 9 | `CompositorWindowSize` | Running, Exiting | `bt_platform::Compositor::set_window_size` | `Runtime::resize` | the ground and its commit |
| `SurfaceBirth` | 9 | `SurfaceConfigure` | Running | `WindowRenderer::new` | `Runtime::open_window` | the surface and its configure |
| `PtyResize` | 12 | `PtyResize` | Running, Exiting | `pty_door::resize` (`PtySession::resize`) | `commit_leaf_resize`, `ShellSession::apply_owed_resize` | one call per leaf |
| `PlaceHidden` | 13 | `PlaceHidden` | Running, Exiting | `window_is_hidden` | `sample_window_place` | one call |
| `PlaceExposure` | 13 | `PlaceExposure` | Running, Exiting | `window_is_exposed` | `sample_window_place` | one call |
| `TitleFlush` | 14 | `WindowTitle` | Running, Exiting | `owner_door::set_title` | `Runtime::flush_title` | one call |
| `PaneRetirementWait` | 15 | `PaneRetirementWait` | Exiting | `pty_door::wait_for_retirements` (`bt_pty::wait_for_retirements`) | `FolioApp::settle_quit`, `Retire` | one call |
| `SessionWriteWait` | 16 | `SessionWriteWait` | Exiting | `SessionWriter::wait_for` | `SessionStore::wait_for_landing` | one call |
| `SessionWriterRetire` | 16b | `SessionWriterRetire` | Exiting | `SessionWriter::close` | `SessionStore::close` | one call |
| `TraceFlush` | 17 | `TraceFlush` | Exiting | `trace_sink::flush` | `trace_sink::Shutdown::flush_through_its_door` (`fn main`'s tail and its build-error return) | one call |
| `DiagnosticsSettle` | 30 | `DiagnosticsSettle` | Exiting | `diagnostics::settle` | `fn main` (its tail and its build-error return); `session_end::fence_the_log` (`WM_ENDSESSION(TRUE)`, plan row 201; and before `NSTerminateNow`, 0.4.10 plan row 17) | one call |
| `UpdateLeave` | 29 | `UpdateLeave` | Exiting | `update_handoff::leave_armed` | `fn main` | one call |
| `MediaQuiet` | 27 | `MediaQuiet` | Exiting | `bt_platform::video::shutdown_media_session` | `fn main` | one call |
| `LaunchHandOver` | 18 | `Starting` | Starting | `launch_wire::hand_over` | `fn main` | one call |
| `WebController` | 21 | `WebController` | Running, Exiting | `WebHost::request_controller` | `WebSeat::step` | one call |
| `WebEnvironment` | 21 | `WebEnvironment` | Running | `WebHost::request_environment` | `WebSeat::start_environment` | one call |
| `WebRehost` | 21 | `WebRehost` | Running | `WebHost::rehost` | `WebSeat::rehost` | the steps and their commits |
| `ImeCaretArea` | 22 | `ImeCursorArea` | Running, Exiting | `owner_door::set_ime_cursor_area` | `Runtime::apply_ime_cursor_area` | one call |
| `GpuOpen` | 23 | `GpuOpen` | Running | `gpu_door::open_first_window` (`pollster::block_on(GpuContext::open)`) | `Runtime::create` | one call |
| `FocusWindow` | §5.2 | `WindowFocus` | Running | `owner_door::focus_window` | `Runtime::open_from_notification` | one call |
| `SetVisible` | §5.2 | `WindowVisible` | Running, Exiting | `owner_door::set_visible` | `Runtime::put_the_window_on_the_glass`, `Runtime::hide_quake_window`, `Runtime::let_go_of_this_window` | one call |
| `SetCursor` | §5.2 | `WindowCursor` | Running | `owner_door::set_cursor` | `Runtime::apply_pointer_cursor` | one call |
<!-- window_waits.tsv: end -->

Row 21 after ticket 54: the ruling of 2026-09-24 warmed the environment on the
premise that it brings the runtime's processes up. A windowless probe over the
product's options found that it does not (no descendant process for eight seconds,
an empty profile folder, +2.2 MB in Folio's own process), so the first page's
residual on this thread is still `request_controller` and the pump after it —
ticket 43's 88–269 ms and 70–303 ms headless, the owner's 4,099 ms on next89 —
above a frame, and the row is narrowed, not done.

Row 13's taskbar probe, stated after its cell (ticket 62): `sample_window_place`
still asked `bt_platform::taskbar_is_auto_hidden` — `SHAppBarMessage`, a message
to Explorer — on the window thread, at every turn's head and again for a delivery
between turns; the owner's next93 stall report has two of those asks at 99 ms and
92 ms inside one 535 ms hold. **Done** — *whether the taskbar hides itself is asked
on a lane of its own and read from a numbered slot* (`DESIGN.md`, 2026-09-25):
`taskbar_lane` asks on its own thread (at launch, every 5 s while a window is on a
screen, and when Windows says a system setting moved) and the window thread reads
the latest answer with one atomic load (D-68, repaid).

Row 5's road, stated more exactly than its cell (ticket 50): the walk was reached
from `apply_stored_terminal_font` on the launch road — `FolioApp::create`, before
the first frame, for every launch whose `settings.json` names a terminal font
family — and on the face-change road, `Runtime::adopt_terminal_font` (the
Settings row's answer, a sibling window's `adopt_application_change`, and the
`FontsScanned` arm), whenever the picker's list was still the seed.

**The window thread never does a blocking `recv()`.** Every lane is drained with
`try_recv` in a loop, and `main.rs` contains no `recv()` and no `join()` outside
the worker bodies. The bounded `recv_timeout`s of rows 15–17 are all on the way
out. This is a rule, and rows 15–18 are its whole exception set.

**The wait budgets.** At least sixteen named budgets live in six crates
(`HANDOVER_BUDGET`, `OUR_TURN`, `SESSION_SAVE_BUDGET`, `FLUSH_TIMEOUT`,
`CHILD_EXIT_BUDGET`, `READER_EXIT_BUDGET`, `RETIREMENT_BUDGET`,
`PANE_RETIREMENT_DEADLINE`, `BROWSER_EXIT_DEADLINE`, `FIRST_FRAME_BUDGET`,
`SHUTDOWN_BUDGET`, `OPEN_BUDGET`, `GIT_COMMAND_TIMEOUT`, `REMOVAL_TIMEOUT`,
`STDIN_BUDGET`, and wgpu's unreachable hard-coded frame timeout). **Only the
four in rows 15–18 may be spent on the window thread.** A timeout does not
cancel an uninterruptible call; a stuck operation needs outstanding-work
accounting and a limit on further admissions.

**Every turn is accounted, and every admitted wait is measured per call**
(0.4.6 ticket A3; the budget note's §R-C and §C-7). The meter's `leave`
(`hang_watch::ADMISSION_METER`) folds each admitted call's inclusive duration —
the two instants `admitted` read around its work, in nanoseconds — into its
door's histogram (count, sum, maximum, 24 power-of-two buckets). At `park`,
before the slow-hold threshold and whatever any queue takes, the turn's wall
time, the union of its admitted calls, its unexplained time (wall time less that
union: a named station with no admitted call under it is unexplained too) and its
scheduling delay (the turn's start less the wake the loop parked for) go into
per-run atomics (`hang_watch::accounting`). The union is exact without a buffer:
admitted calls nest on one thread, so it is the sum of the outermost calls, and
the cookie carries the nesting depth. Four triggers each offer a budget line:
the wall time past the turn's frame (`T − t₀`, the shortest frame among the
visible windows that took a turn, else `TURN_BUDGET`, 16 ms), the union past
`WAIT_BUDGET` (8 ms), a call past its row's bound (`WAIT_ALLOWANCE`, 4 ms; the
registry rules no larger bound; the line names the turn's longest), and the
unexplained time past `WAIT_BUDGET`. Each trigger writes at most one line a
second (`COALESCE_WINDOW`, coordinator's ruling 2026-09-27); the turns inside
that second are counted and the trigger's next line carries the count. The
window thread `try_lock`s a ring of 16 lines and counts every refusal; the
watchdog writes them (§10). `fn main` writes the exit summary from the atomics
before the run's last line. The accounting reads no clock of its own, and a
parked loop runs none of it. `hang_watch` reports and never intervenes: a line
is a finding against its row, not a trigger for anything.

**Deferrable work yields to the earliest window's deadline** (0.4.6 ticket A4;
the budget note's §R-B): each turn fixes one `TurnAllowance` from its start — the
earliest next frame boundary among the windows on the glass whose `FrameClock`
is running, less `PRESENT_RESERVE` (2 ms), else `TURN_BUDGET` from the start —
and the search walk's slice, the web engine's warm-up ask and the spare web
controller's making and drain each ask `hang_watch::deferrable` before their
unit and keep their work for a later turn when nothing is left; input, the drain
and the present never ask, and the allowance moves no deadline.

### 5.4 The shippable migration order

1. **Before the move** — define request identity, resource ordering, capacity,
   completion, abandonment and wake obligations. Wrap the existing
   implementations; do not rederive their policy (`CONVENTIONS` §十 rule 9).
2. **0.4.4** — external hand-offs (row 1) and the synchronous integration
   mutations (rows 2–3). Narrow inputs, visible results; this is where the
   reusable contract is established.
3. **0.4.4** — the remaining observations and storage operations (rows 4–8,
   13–14, 20) on the same protocol.
4. **0.5** — presentation ownership (rows 9–10), separately, preserving the
   resize debt, the atlas lifetime and the presented-picture accounting. Retain
   `bt-render`'s designed surface-lease handshake and shared preparation permit —
   `GpuContext` owns the shared fonts and atlas, `WindowRenderer` owns per-window
   surface state, and the picture commits only after matching completion **and** a
   successful owner-thread compositor commit, as `present_seats_and_commit` does
   synchronously today. Surface configuration and GPU preparation remain residual
   owner-thread costs in the first cut, and the platform acquire affinity is a
   prerequisite. **Do not advertise the first cut as eliminating every
   window-thread stall.**
5. **0.5 toward 0.6** — PTY resize and lifetime behind the session owner
   (row 12), preserving input and resize ordering. The birth left the window
   thread first (row 11 retired, T-BIRTH-OFF-WINDOW): a pane in birth holds its
   input and owes its shell the resizes it missed, so order is kept without the
   session owner. A separate keyboard thread
   is not a prerequisite; keeping the existing event owner runnable is.

Each step retains its existing implementation behind the new door and ships
independently.

### 5.5 The completion ledger — how every request ends

Every request protocol — an item that puts work on another thread or process, or does an
effect on the window thread, and later learns the outcome — is one row of the registry's
`# completions` section (the side-effects contract,
`docs/plans/design/side-effects-contract-2026-10-11.md`, §3.1 as revised by (b)1 and (c)1;
ticket S-1): its door as a `bt-source` item key, the threads it runs on, the `AppEvent` that
announces its end (or `return`, `detached`, `polled`), its failure road, what becomes of a
request a newer one replaces, where the answer goes when the requester is gone, and its
status — `conforms`, `owner-thread` (the closed C7 list of the note's revision (b)6), or the
`D-<n>` rows of `docs/plans/structural-debt.md` and the §5.3 rows that repair it. Three rules
hold it. **The ledger is the code's**: every `AppEvent` answer, every lane of the lane suite
and every `open` or `pending` §5.3 row names a row, every member of the C7 list is an
`owner-thread` row, every worker's door body is reached from a row's door, and every door is an
item of the product (`hang_watch::window_waits_tests`).
**A conforming door does not wait in its own body**: no `# vocabulary` entry stands in it —
an interim check of the door alone, not of what it calls, so it is not C1's gate; the
transitive guard waits for the call graph (the note's revision (c)2). **Repairs only shrink**:
against the merge base, a status's repairs may only drop, to `conforms`, and a new row names
none (`scripts/ci/check-window-waits.ps1`). The table is generated with §5.3's, by the same
script and the same test.

**A worker's panic is what its row says it is under the resident hook** (T-PANIC-ROWS-HONEST).
The resident application's panic hook (§11) ends the process from inside the hook, before any
unwinding, for every panic it is not told is contained, so a bare `catch_unwind`, and a `Drop`
written for the unwind, are reached only where no fatal hook is installed — in a test, never in
Folio. A failure cell says what a panic becomes in Folio. Where it is meant to become a value — a
conforming row, whose admitted requests C2 and C3 owe a terminal, or a worker whose code keeps a
road for its own unwinding (a guard that publishes the failed answer or leaves the protocol
askable) — the work runs inside `contained_panic::contain` (`bt_platform::contained_panic`, the one
unwind boundary of every worker and platform callback, which the hook's one decision,
`the_hook_lets_this_panic_unwind`, honours): the report goes to the panic log, the panic unwinds
to the boundary and becomes the row's stated failure, its terminal recorded once and then the
wake, and its text never reaches an interface string. Every other worker row says "a panic ends
the process under the resident hook"; a lane's dead-worker road that only a closed channel
reaches is said to run only where no fatal hook is installed, and its own repair row moves the
lane onto the completion seam, whose task and worker body run inside the same boundary. No
product code of `bt-app`, `bt-platform` or `bt-pty` catches a panic outside it
(`crates/bt-source/tests/contained_panic.rs`). A joined thread's panic is a value on the same
terms (T-JOINED-PANIC-VALUES): a join whose `Err` is made into a value — the uninstall cleanup's
image detach — joins a thread whose closure is a call to `contain`, and every other product thread
join throws its result away or carries the panic on (`expect`), because under the resident hook
that thread's panic has ended the process before the join returns (the same guard, read through
the seven product packages; it refuses any `join` it cannot trace to a thread start, and the
WinRT deployment waits name their foreign type in full,
`windows_future::IAsyncOperationWithProgress::join`). A probe's output stream reader runs inside `contain` too, so a reader
that ended with no answer is one that panicked, and that is the probe's refusal; the PTY reader
is not contained (the shipped `bt-pty` has no edge to `bt-platform`), and its panic ends the
process.

<!-- window_waits.tsv # completions: generated by scripts/dev/generate-window-waits-table.ps1; edit the registry, not this table -->
| class | door | thread | signal | failure | supersession | sink | status |
|---|---|---|---|---|---|---|---|
| a pane's shell birth | `pty_door::request_shell` | bt-pty-birth | PtyOutput | `Born` carries the error; a panic in the birth is contained (`contained_panic::contain`, which the resident hook honours) and is `PtyError::Backend`, without the panic's text, then the wake; a refused spawn is the door's error | a generation per request; none coalesced; a shell of a packaged program takes its turn with the checks of its package (`packaged_turns::born_in_turn`, T-CHECK-NEVER-OVERLAPS-A-PACKAGED-BIRTH): it waits while one runs, as long as that check's own patience lets it run, and a check of the package waits until its spawn has returned | an abandoned number's shell is retired off the window thread | conforms |
| the birth-death fallback shell | `Runtime::reap_exited_tabs` | bt-pty-birth | PtyOutput | a refused spawn or a `Born` error keeps the face, one line; a panic in the birth is that `Born` error (the birth's contained panic) | a generation per request; one per leaf | abandoned with its leaf, retired off the window thread | conforms |
| shell retirement | `Runtime::close_pane` | pty-retirement | detached | the retirement thread's own line; a thread that cannot start leaves the session to its drop, which does only the part that needs no wait — the child killed, the rings closed, the threads let go — and says so once (T-DROP-DOORS, D-81); a teardown panic ends the process under the resident hook (it leaves the count up with no line only where no fatal hook is installed) | one thread per session | the retirement thread accepts at once | D-86 |
| input to a shell | `offer_pty_input` | window (row 19) | return | `InputRefused` is the terminal; a dead writer is silent and later pushes queue until the ring refuses | none; whole writes in order | held in `PaneBirth` while the pane is in birth | D-86 |
| a shell's resize | `commit_leaf_resize` | window (row 12) | return | a `PtyError` value | coalesced per leaf; the last size is owed to a shell in birth | — | owner-thread |
| quit's retirement wait | `pty_door::wait_for_retirements` | window (row 15) | return | the retirements still going at the deadline, one line | the whole process's count | — | owner-thread |
| `$PROFILE` observation | `spawn_profile_observation` | powershell-profile-observation | PowerShellProfileProbed | a refused start is said once; a panic is contained by the lane executor and said | numbered per edition; an older observation is refused | process statics | D-86, D-87 |
| the Profiles page's environment | `request_page_environment` | profiles-page-environment | PowerShellProfileProbed | `Failed` for a read that fails and for a worker that cannot start (synchronously); the consumer says each failure once and composes over Folio's own environment; a panic in the read is contained (`contained_panic::contain`, which the resident hook honours) and answers `Failed`, then the wake | numbered; a newer request completes the one out `Superseded { by }`, whose late read files nothing, and supersedes one that completed and was not yet taken: only the newest request's end is filed | the process cell, taken by the next page consumer | conforms |
| Copilot version | `attention_copilot::begin_probe` | copilot-version-probe | CopilotProbed | a missing version is the answer; a refused spawn leaves the request standing, one line; a panic in the probe is contained (`contained_panic::contain`): the probe is marked gone, one line, and the next request asks again | numbered; asks while a probe is out are answered by the next probe with no outcome of their own | the process cell | D-86, D-87, D-90 |
| locale reading | `locale_declaration::ask` | locale-reading | LocaleAnswered | a refused spawn or a dead reading is published as a failed reading; a panic in the reading is contained (`contained_panic::contain`) and is that failed reading, one line, then the wake | numbered; a waiting ask replaced by a newer one gets no outcome of its own | the cell; births in a closed window are gone | D-90 |
| foreground program | `foreground_program::request` | bt-foreground-program-worker | MathReady | `Unknown`; a refused spawn fails the start; a panic ends the process under the resident hook | one in flight per leaf; later asks collapse into one follow-up; a stale incarnation's answer is dropped | an answer for a gone tab is dropped | D-86 |
| a UI Automation focus event | `UiaEventsLane::request` | bt-uia-events | detached | a refused start or an ended thread is said once in `diagnostics.log`, and no event is raised after it while every window still answers its clients' questions from its publication; a panic ends the process under the resident hook | none: each move of the keyboard between panes is one event, raised in the order owed | an event for a window or pane gone by its raise is raised on nothing: the providers answer that the element is not available | conforms |
| program walk | `programs_lane::request` | program-walk | ProgramsAnswered | on the completion seam (S-4): the worker started by `lane::Executor::start_worker` on the first request, each walk in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); the walk has no error form of its own (an environment that cannot be read is said and the inherited one walked), so `Failed` is a panic in a walk, said once per streak by the ledger, and the worker goes on; a failed walk is not walked again on its own (revision (b)5): the next new trigger walks again; a thread the door refuses to start refuses the request that would have started it, at the door with no id (`Refused::NotStarted`), said once per streak, and leaves the lane unfaulted: the next new request starts the worker again (revision (b)5, rule 1); the end of a worker that ran leaves every owed request `WorkerGone`, announced by the wake, and faults the lane; a request past the ledger's bound (64: the walk out, the one waiting with its joins, and the terminals not yet taken) or after the worker's end is refused at the door, synchronously; every registry key and token a walk opens is closed before its rows and its terminal are published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an id per request, minted by the ledger; one walk out and one waiting: a request made while one waits joins it when it asks about the same table (`Joined { with }`, carrying its answer; the rows asked first and the urgency kept) and supersedes it when it asks about a different table (`Superseded { by }`, the newer table walked), a request made during a walk waits for the next walk (said once when that walk ends: how many wait for the next walk, which answers them, and how many were superseded by a newer table) | the application holds every request and takes their terminals in mint order with the mailbox's rows and facts (`ProgramsLane::take`, on the window thread); a request untaken at the process's end is let go, its failure said already | conforms |
| font list | `request_font_walk` | font-families | FontsScanned | on the completion seam (S-4): the worker started by `lane::Executor::start_worker` on the first request, each walk in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); a font collection the platform cannot read is the request's `Failed`, in the platform's words (a family it cannot describe is left out, and that shorter list is the `Done` answer), and a panic in a walk is its `Failed`, each said once per streak by the ledger, and the worker goes on; a thread the door refuses to start refuses the request that would have started it, at the door with no id (`Refused::NotStarted`), said once per streak, and leaves the lane unfaulted: the next new request starts the worker again (revision (b)5, rule 1); the end of a worker that ran leaves every owed request `WorkerGone`, announced by the wake, and faults the lane; a request past the ledger's bound (16: the walk out, the one waiting with its joins, and the answers not yet taken) or after the worker's end is refused at the door, synchronously; the font collection a walk reads is let go before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an id per request, minted by the ledger; one walk out and one waiting: a request made while one waits joins it (`Joined { with }`, carrying its answer — the same question, the machine's families now), a request made during a walk waits for the next walk, and nothing is `Superseded` | the application holds every request and takes their terminals in mint order (`adopt_scanned_families`, on the window thread), putting a walk's lists on screen only when not older than the list there; a request untaken at the process's end is let go, its failure said already | conforms |
| taskbar auto-hide | `taskbar_lane::request` | taskbar-state | TaskbarAnswered | on the completion seam (S-4): the worker started by `lane::Executor::start_worker` on the first request, each ask of the shell in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); the question has no error form (a shell that does not answer reads as a visible bar), so `Failed` is a panic in the ask, said once per streak by the ledger, and the worker goes on; a thread the door refuses to start refuses the request that would have started it, at the door with no id (`Refused::NotStarted`), said once per streak, and leaves the lane unfaulted: the next new request starts the worker again (revision (b)5, rule 1); the end of a worker that ran leaves every owed request `WorkerGone`, announced by the wake, and faults the lane; a request past the ledger's bound (16: the ask out, the one waiting with its joins, and the answers not yet taken) or after the worker's end is refused at the door, synchronously | an id per request, minted by the ledger; one ask out and one waiting: a request made while one waits joins it (`Joined { with }`, carrying its answer — the same question, does the bar hide itself now), a request made during an ask waits for the next ask, and nothing is `Superseded`; the wake follows every terminal published | the application holds every request; the window's reading (`TaskbarLane::reading`, on the window thread) takes their terminals in mint order and offers each answer to the slot, which keeps the newest number; a request untaken at the process's end is let go, its failure said already | conforms |
| install channel | `install_channel::begin` | bt-install-channel | InstallChannelRead | a refused spawn still wakes and reads `Unknown`; a panic ends the process under the resident hook | one per process | the process cell | D-86 |
| recovered edits listing | `recovered::ask` | bt-recovered | RecoveredEditsListed | a refused spawn or a failed listing is one line and no event; a panic ends the process under the resident hook | one per process | dropped when no window stands; the record is already written | D-86 |
| Explorer menu press | `explorer_menu::request` | folio-explorer-deploy | ExplorerPackageChanged | `Result<bool, String>` in one slot; a refused start, or a panic contained by the lane executor, is said once and is the press's failure (`ChangeNotStarted`, `ChangeStopped`), and the job's exit is taken (`finish_job`) | one job at a time; one queued press, the last wins, an overwritten press gets no outcome | one asking window; its card is dropped if it closed | D-90 |
| start-time carry pass | `carry_pass::begin_carry_pass` | folio-carry-pass | CarryPassAnswered | a refused start is said once and lets the latch go, so the next request starts one, and the rows keep what they said (the Explorer package row `Unknown`, which a press already reads as not known); a member's panic is contained where the member runs and said, and withholds only that member's answer: the members after it run and the round publishes theirs (0.4.10 plan row 68b, review N8); a deployment latch the package member held is let go as it unwinds, and a press written down meanwhile is run right after the member's panic, at the press's band (`carry_pass::package_member_with` > `explorer_menu::run_queued_press`, re-review R1); a panic outside the members is contained by the lane executor and said, the latch is let go as the worker unwinds, and the pass's end runs a press written down meanwhile (`explorer_menu::run_queued_press`) | one worker; a request while it runs is one more round of the members it names, never a second worker; an agent's repair skips a family whose press holds its latch (the press's own request runs the pass again), the Explorer package's repair or renewal registers nothing while a press holds the deployment latch, the classic verb's repair writes nothing over a press that landed since its read and writes a press's wish again after its own write, and every member's write waits for the update trial's commit (the refused copies' removals behind their own writer, `Writer::RefusedCopies`, whose release asks the pass again, 0.4.10 plan row 68f); a Copilot repair whose version question has not been asked asks it (`attention_copilot::begin_probe`, whose `copilot-version-probe` worker starts copilot, a program in JavaScript, once to ask its version) and is run again by the answer (`CopilotProbed`) | the process state | conforms |
| sign-in switch press | `start_at_sign_in::begin_sign_in_press` | folio-sign-in-press | SignInPressed | a refused start, or a panic contained by the lane executor, is said once and is the press's failure (`ChangeNotStarted`, `ChangeStopped`), answered with the press's count; the row keeps what it said | one worker per press; the workers take the entry's one latch in turn and each writes the last press's wish; an answer older than the last press is dropped whole, and the carry pass's member writes nothing over a press (0.4.10 plan row 22a, R6) | one asking window; its card is dropped if it closed | conforms |
| keyboard layout tables | `LayoutTables::shifted_character` | folio-layout-tables | LayoutTablesReady | a refused spawn fails the start; a full queue makes the slot `Unavailable`, one line; a panic ends the process under the resident hook (a dead worker, learned only by a later lookup and with no wake, only where no fatal hook is installed) | keyed by layout; a pending layout is not asked twice | one instance for every window | D-86, D-88 |
| files column listing | `FilesWorker::request` | bt-files-worker | FilesReady | errors are values; a panic ends the process under the resident hook (a dead worker disables the lane, said once, only where no fatal hook is installed); a refused spawn fails the start; the directory a listing reads is closed before its answer is sent (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | newest per target; a replaced request ends with no outcome | an answer for a gone owner is dropped | D-33 |
| preview read | `PreviewWorker::request` | bt-preview-worker | PreviewReady | errors are values; a panic ends the process under the resident hook (a dead worker disables the lane, said once, only where no fatal hook is installed); a refused spawn fails the start; the file a read opens is closed before its answer is sent (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | newest per target; a replaced request ends with no outcome; `land_read` refuses a read the buffer has moved past | dropped for a closed tab | D-33 |
| git questions | `GitWorker::request` | bt-git-worker | GitReady | a fault answer per question; a panic ends the process under the resident hook (a dead worker disables the lane, said once, only where no fatal hook is installed); the git child is reaped and its pipes read to their end before the answer is sent, and a child killed past its time is reaped and its pipe readers joined before its fault is (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | reads coalesce newest per asker: the same question from the same cache (`git::GitCacheId`), wherever it stands, and for a document for the same preview buffer (`preview::BufferId`) — one document asked for two buffers is two questions; a replaced read ends with no outcome; a question takes its turn with the git mutation lane (`git_mutation_lane::ReadTicket::begin`): it runs after the verbs its folder's share had minted when the worker took it from its line (each one git child, bounded by `GIT_COMMAND_TIMEOUT`; a press after it does not lengthen the wait, it waits for the read) and after a verb running there, and its answer is sent before a later verb there starts; a question whose turn has not come waits only in the worker's line, never on its thread: it is parked, the worker answers the other folders' questions meanwhile and goes on draining and coalescing its channel, and the turnstile nudges it when a verb's end may have brought the parked read's turn, which it then takes before the questions not yet asked (it looks at its parked reads again after every drain of its channel before it waits for mail, so no nudge is lost); a read also waits while a read of its folder asked before it still waits, so a folder's reads begin in the order they were asked; a newer ask of a parked question replaces it | the drain finds the cache that asked by its identity (`git::GitCacheId`) among the caches the open windows hold (`git_mutation_lane::OpenPages::address`): a page's answer is addressed to where that cache stands now, so a Files view whose host moved (a float docked into a column, a column popped out into a float, a pane carried into another tab) still receives it, and a page's answer whose cache no open window holds is dropped; a document's answer (a diff, a file at a commit) is owed to the preview buffer it was asked for (`git::GitRequest::buffer`), not to the page whose row was pressed: the drain files it into that buffer wherever it is kept now — whichever tab's pool holds it, or a window's hover card — whether or not that page is still open, and one whose buffer nothing keeps (evicted, its tab or card gone) reaches the drain's sink, which ignores it (`git_mutation_lane::OpenPages::file`); when the read worker ends, its end closes the answer channel and wakes the loop (`git::AnswerOut`), the drain that wake brings turns git reading off, and every window then settles each document still waiting: it says it was not loaded instead of loading for ever, and the next press of its row asks again | D-33 |
| git mutations | `GitMutationLane::ask` | bt-git-mutation | GitReady | on the completion seam: one share per repository, each a `lane::Queue` with its own `lane::Ledger`, its worker started by `lane::Executor::start_worker` on the share's first request, each verb's work in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); a verb git refuses is its receipt's own error, in git's words, said once as a notice over the page that asked; any other panic in one verb's work is its `Failed`, said once by the share's ledger, and the worker goes on; the page files a `Failed` verb as `GitFault::Unfinished` (git may have run it: the rows undim and the page reads the repository again), and a verb still in line when its share's worker ended (`WorkerGone`, announced by the wake; the share faulted) or a press refused at the door as `GitFault::NotRun` (never run: the rows undim and the notice says Folio did not run it); nothing is retried: the next press is a new request (revision (b)5); a thread the door refuses to start refuses the press that would have started it, at the door with no id (`Refused::NotStarted`), and leaves the share unfaulted; a press past the share's bound (`MUTATION_BOUND` = 2001, what one Git page can hand it: a write for each status row it can show, `git::GIT_STATUS_CAP`, each held to one in flight, and its one checkout; a receipt not yet taken holds its place) or on a share whose worker has ended is refused at the door, synchronously; the git child is reaped before its receipt is published, and a contained verb killed past its time has its pipe readers joined first; a verb whose hooks may outlive it leaves its pipes to a hook that inherited them, by `GitHookPolicy::HooksMayOutlive` (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an id per request, the share's generation and the number its ledger minted; run and ended in the order minted, per repository; none coalesced: two presses are two requests and two terminals, and a checkout after a write waits for it; a verb waits while a read of its repository runs, or while a read of it asked before the press waits its own turn (`RepoTurns::verb_turn`); two repositories' verbs never wait for each other | the drain lets go of a request whose cache (`git::GitCacheId`) no open window holds (`git_mutation_lane::OpenPages`) — its column or its tab closed, its floating page dismissed or its window closed — by its id, and its terminal, now or when the verb ends, reaches the lane's sink, which ignores it; the rest are taken in mint order below each share's drain mark (`GitMutationLane::ended`, on the window thread), each addressed to where the cache that asked stands now — a Files view whose host moved (a float docked into a column, a column popped out into a float, a pane carried into another tab) still receives its receipt; only a closed one is sunk — and filed after the read answers drained with them; a share that holds nothing and owes nothing is let go, its worker returning owing nothing, so a let-go verb still running keeps its repository's one share, worker and turn | conforms |
| palette file index | `IndexWorker::request` | bt-index-worker | FileIndexReady | a walk always answers; a panic ends the process under the resident hook (a dead worker's disconnection is discarded only where no fatal hook is installed); every directory a walk lists is closed before its answer is sent (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an epoch per root; a reopen joins the walk out | dropped for a removed root | D-33 |
| formula, decode and video glance | `dispatch_decoration_task` | bt-math-worker | MathReady | on the completion seam (S-8): its own share of `computation_lane`, a `lane::Queue` with its own `lane::Ledger`, its worker started by `lane::Executor::start_worker` on the share's first request, each request's work in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); errors are values: a decode the decoder refuses and a formula the engine refuses are the answer, and a formula's render that panics is contained by `bt_math`'s own boundary and is that formula's error, never the task's `Failed`; any other panic in one request's work is its `Failed`, said once per streak by the share's ledger, and the worker goes on; a `Failed` request is settled by the window that asked and nothing on screen changes: a pane holds its task until a resize or a scroll gives it back, and lets it go — as its stale answer would be, so the pane's schedulers ask the question the new content asks — when output changes the task's own content (a formula's source rewritten); more output alone asks nothing; a window surface's request is answered as that surface's own error (a file's pixels a failed decode filed in the window's cache, the waiting preview panes refusing the picture; a preview formula refused) or keeps its asked mark (a card page, a resample; an animation open unanswered), so it is asked again only at the next new input to that surface — the flyout's next settled hover or dismissal, the card coming down (which lets go of its file's failed decode, its pages and its resample), a new size, the file's next open (which lets go of an unanswered animation open), new formula content — never by a redraw; an animation whose next frames failed releases its reservation and stands on its last frame until a surface shows the file again; a pasted picture, whose bytes went with its request, is a failed decode; a panic in the formula engine's font scan (made beside the worker, on `bt-math-fonts`, inside `contained_panic::contain`) is said once and refuses every formula after it as `MathRenderError::Aborted`, each drawn as its source text, while pictures go on being answered and the share stays unfaulted (T-LANE-SUITE-PATIENCE-UNDER-LOAD); a thread the door refuses to start refuses the request that would have started it, at the door with no id (`Refused::NotStarted`), said once per streak, leaves the share unfaulted, and pauses that pane's hand-out until the pane's next new input (output, a resize or a scroll), which tries the start once; a window surface whose request found the thread not started marks it asked and failed as above, asked again only at the next new input to that surface (revision (b)5, rule 1); the end of a worker that ran is observed per share — every request of that share still owed ends `WorkerGone`, announced by the wake, and that share alone is faulted while the other two keep answering — and the window thread then turns the whole feature off once, with its notice (every surface stops asking; the terminal goes on); a request past the share's bound (a sizing choice, not a derived worst case: what one pane's session can hold queued for this worker at once, `bt_term::DECORATION_TASKS_HELD` = 196, so one hand-out pass of one pane fits; a second pane or window asking at the same time reaches it sooner, and what is past it waits in its pane; an answer not yet taken holds its place) or after its worker's end is refused at the door, synchronously, and handed back: a pane's task to the head of its queue, handed out again by the next hand-out, and only that share's work stops for that hand-out; a window surface's request recorded as not asked; every file a request reads is closed before its terminal is published: a picture's, a page's, and a video's, whose stream the worker opens and closes itself (`bt_platform::video::first_frame`) even when the decode it gave up on still runs; the one answer that keeps its file is an animation's open, whose cursor streams the file and is the answer: it holds it, shared for reading, writing and deletion, for as long as the window keeps the animation (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an id per request, minted by the share's ledger; run and ended in the order minted; none coalesced: one question asked twice is two requests and two terminals; but an animation's open (`MathWorkerRequest::relate`): a newer ask for the same file supersedes — the same window's open still waiting ends `Superseded { by }` the newer one, taken at once past the drain mark, and an older open already run is answered under its own id, which the window's record no longer awaits (`AnimationCache::awaits`): the older answer is recorded Superseded or set aside, and never filed; and a peek decode, a file's pixels or a video's frame (`MathWorkerRequest::relate`): a newer ask for the same file from the same window supersedes; the older answer is recorded and never filed (`peek_awaits`) | the drain lets go of a request whose asker (its tab, or its window) no open window holds, by its id, and its terminal reaches the lane's sink, which ignores it; the rest are taken in mint order below the share's drain mark (`ComputationLane::ended`, on the window thread) and each answer claimed by its asker's window | conforms |
| image scale | `dispatch_decoration_task` | bt-image-scale-worker | MathReady | on the completion seam (S-8): its own share of `computation_lane`, a `lane::Queue` with its own `lane::Ledger`, its worker started by `lane::Executor::start_worker` on the share's first request, each request's work in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); errors are values; any other panic in one request's work is its `Failed`, said once per streak by the share's ledger, and the worker goes on; a `Failed` request is settled by the window that asked and nothing on screen changes: a pane holds its task until a resize or a scroll gives it back, and lets it go — as its stale answer would be, so the pane's schedulers ask the question the new content asks — when output changes the task's own content (a formula's source rewritten); more output alone asks nothing; a window surface's request is answered as that surface's own error (a file's pixels a failed decode filed in the window's cache, the waiting preview panes refusing the picture; a preview formula refused) or keeps its asked mark (a card page, a resample; an animation open unanswered), so it is asked again only at the next new input to that surface — the flyout's next settled hover or dismissal, the card coming down (which lets go of its file's failed decode, its pages and its resample), a new size, the file's next open (which lets go of an unanswered animation open), new formula content — never by a redraw; an animation whose next frames failed releases its reservation and stands on its last frame until a surface shows the file again; a pasted picture, whose bytes went with its request, is a failed decode; a thread the door refuses to start refuses the request that would have started it, at the door with no id (`Refused::NotStarted`), said once per streak, leaves the share unfaulted, and pauses that pane's hand-out until the pane's next new input (output, a resize or a scroll), which tries the start once; a window surface whose request found the thread not started marks it asked and failed as above, asked again only at the next new input to that surface (revision (b)5, rule 1); the end of a worker that ran is observed per share — every request of that share still owed ends `WorkerGone`, announced by the wake, and that share alone is faulted while the other two keep answering — and the window thread then turns the whole feature off once, with its notice (every surface stops asking; the terminal goes on); a request past the share's bound (a sizing choice, not a derived worst case: what one pane's session can hold queued for this worker at once, `bt_term::DECODE_TASKS_HELD` = 68, so one hand-out pass of one pane fits; a second pane or window asking at the same time reaches it sooner, and what is past it waits in its pane; an answer not yet taken holds its place) or after its worker's end is refused at the door, synchronously, and handed back: a pane's task to the head of its queue, handed out again by the next hand-out, and only that share's work stops for that hand-out; a window surface's request recorded as not asked | an id per request, minted by the share's ledger; run and ended in the order minted; a newer request for the same picture on the same pane and surface supersedes the one waiting (`Superseded { by }`, the newer size run; the supersession is announced by a wake and its terminal taken at once, past the drain mark, so it leaves the bound while the run before it is out) or joins it at the same size (`Joined { with }`, carrying its answer); a superseded or joined terminal settles its asker's bookkeeping and draws nothing | as the formula share's: a gone asker's request ends in the lane's sink, which ignores it; the rest taken in mint order below the share's drain mark | conforms |
| path verification | `dispatch_decoration_task` | bt-path-verify-worker | MathReady | on the completion seam (S-8): its own share of `computation_lane`, a `lane::Queue` with its own `lane::Ledger`, its worker started by `lane::Executor::start_worker` on the share's first request, each request's work in `lane::task` (the task and the worker's body inside `contained_panic::contain`, which the resident panic hook lets unwind); errors are values (the disk's verdict); any other panic in one request's work is its `Failed`, said once per streak by the share's ledger, and the worker goes on; a `Failed` request is settled by the window that asked and nothing on screen changes: a pane holds its task until a resize or a scroll gives it back, and lets it go — as its stale answer would be, so the pane's schedulers ask the question the new content asks — when output changes the task's own content (a formula's source rewritten); more output alone asks nothing; a window surface's request is answered as that surface's own error (a file's pixels a failed decode filed in the window's cache, the waiting preview panes refusing the picture; a preview formula refused) or keeps its asked mark (a card page, a resample; an animation open unanswered), so it is asked again only at the next new input to that surface — the flyout's next settled hover or dismissal, the card coming down (which lets go of its file's failed decode, its pages and its resample), a new size, the file's next open (which lets go of an unanswered animation open), new formula content — never by a redraw; an animation whose next frames failed releases its reservation and stands on its last frame until a surface shows the file again; a pasted picture, whose bytes went with its request, is a failed decode; a thread the door refuses to start refuses the request that would have started it, at the door with no id (`Refused::NotStarted`), said once per streak, leaves the share unfaulted, and pauses that pane's hand-out until the pane's next new input (output, a resize or a scroll), which tries the start once; a window surface whose request found the thread not started marks it asked and failed as above, asked again only at the next new input to that surface (revision (b)5, rule 1); the end of a worker that ran is observed per share — every request of that share still owed ends `WorkerGone`, announced by the wake, and that share alone is faulted while the other two keep answering — and the window thread then turns the whole feature off once, with its notice (every surface stops asking; the terminal goes on); a request past the share's bound (a sizing choice, not a derived worst case: what one pane's session can hold queued for this worker at once, `bt_term::PATH_TASKS_HELD` = 512, so one hand-out pass of one pane fits; a second pane or window asking at the same time reaches it sooner, and what is past it waits in its pane; an answer not yet taken holds its place) or after its worker's end is refused at the door, synchronously, and handed back: a pane's task to the head of its queue, handed out again by the next hand-out, and only that share's work stops for that hand-out; a window surface's request recorded as not asked; a verification opens nothing it keeps: the disk's answer is read and let go before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an id per request, minted by the share's ledger; run and ended in the order minted; none coalesced | as the formula share's: a gone asker's request ends in the lane's sink, which ignores it; the rest taken in mint order below the share's drain mark | conforms |
| background picture decode | `Runtime::reload_background_picture` | background-picture | BackgroundPictureReady | a refused spawn is discarded; a decode error is a card, and a held first read is read once more without one (row 184); a panic ends the process under the resident hook; the picture file is closed before the decoded picture reaches the slot (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | a generation per window; an older decode can overwrite a newer answer in the slot | the window's slot, orphaned when it closes | D-86, D-87, D-90 |
| folder chooser | `bt_platform::FolderPicker::request` | window | polled | the dialog's error is one line; a cancel is silent | a second ask while one is open is refused synchronously | the window's subclass; never collected if the window closes | D-88 |
| OS hand-off | `Runtime::hand_off` | bt-os-handoff | HandoffAnswered | on the completion seam (S-5): the worker started by `lane::Executor::start_worker`, each hand-off in `lane::task`; `Done` carries the door's own `Result`, its refusal a `HandOffRefusal` — no handler, not found, access denied, or another in the door's or the system's words (T-HANDOFF-DOOR-REASON); a panic in one hand-off is that request's `Failed`, said once by the ledger, and the worker goes on, and the worker's end leaves every owed request `WorkerGone`, announced by the wake, and faults the lane, both inside `contained_panic::contain`, which the resident panic hook lets unwind; a press past the ledger's bound (33: one running, 32 waiting, an answer not yet taken holding its place) or after the worker's end is refused at the door, synchronously, and answered by the window at once | an id per request, minted by the ledger; none coalesced | a closed window's requests end in the lane's sink for the abandoned: a success let go, a refusal said once in `diagnostics.log` | conforms |
| desktop notification | `<NotificationDesk as ToastDoor>::show` | window | return | a refusal is said once and latched | — | — | D-93 |
| the session file | `SessionStore::flush_if_due` | session-writer | DocumentsAnswered | the receipt is in its channel before the wake, and the turn the wake brings takes it (`SessionStore::take_receipts`), never a clock turn; a refused write (or one no worker took) is that request's terminal: the document is owed and sent again only by the next change, the next storage pass or the quit's write, never on a clock (C5); the reader is told once per streak, at the fifth refusal in a row, only a landing ends the streak, and a quit's refusal is said by the quit's own card; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: its receipt is a refusal in the failure's words, booked as any refusal; the worker's own end (a panic outside every job) drops what is queued, closes the receipts' channel, then the ledger ends every request still owed `WorkerGone` and wakes the loop, and the write in flight is booked refused (the writer stopped) on that turn; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | a generation per write; a stale receipt only advances what landed; one autosave in flight, and a change while it is out waits in the pending slot, sent when it is answered | — | conforms |
| the launch's session backup | `SessionStore::queue_launch_backup` | session-writer | detached | a refusal is one line; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on; the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one per launch | — | conforms |
| quit's session write wait | `SessionWriter::wait_for` | window (row 16) | return | a timeout lets the quit go on; a stopped writer stops it | the one generation it waits for | — | owner-thread |
| the session writer's close | `SessionWriter::close` | window (row 16b) | return | past the budget the writer is let go | — | — | owner-thread |
| an update quit's session receipt | `SessionStore::hand_over_final` | session-writer | DocumentsAnswered | read on the turn the receipt's wake brings (`SessionStore::landing_of`), the loop asked back on the clock only at the bound (`Quit::deadline`); a refused write stops the quit; overdue past `UPDATE_RECEIPT_DEADLINE`; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: its receipt is a refusal in the failure's words, which stops the quit; the worker's own end (a panic outside every job) drops what is queued, closes the receipts' channel, then the ledger ends every request still owed `WorkerGone` and wakes the loop, and the photograph is refused (the writer stopped) on that turn, which stops the quit; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | the one generation it waits for | — | conforms |
| the trial's receipt | `SessionStore::write_receipt` | session-writer | polled | read by the trial's watch (`folio-trial-watch`), not the window thread, on its own declared 250 ms turn, which reads the journal and runs the watchdog whether or not a receipt is owed — read on the watch's own turn, conforms by ruling, 2026-10-14 (the coordinator's, the owner may overturn); a refused write is asked again by the trial's watch at each of its turns (250 ms), on no clock of its own, until it lands or the transaction is decided — for an ordinary trial while the watchdog runs (its fourth due time, 880 s: at most 3,520 asks), then given up; for U-35's reserved trial, which no holder adopts, while it asks to commit itself (`commit_itself`'s life, the one road its receipt pays off on) — the declared, bounded repetitions of C5 rule 3 (T-TRIAL-RECEIPT-RETRY); each ask is a journal read and a create-new write, and when the refusal comes at the rename or a flush, a full durable write with its flushes (on macOS `F_FULLFSYNC`, which flushes the drive's cache); the refusal is said once, and the streak's end once with the number of asks; a dead writer's closed channel is owed as a refusal is; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: its answer's channel closes unanswered, which the watch reads as a refusal: the receipt is owed and asked again at the watch's next turn, on its own cadence (`update_trial::Gate::receipt_answered`); the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one per process, admitted ahead of the queue (served before every job still queued, a quit's documents and copies among them); the trial's write release waits for the quit's outcome | — | conforms |
| the update hand-off at quit | `FolioApp::hand_the_update_over` | session-writer | DocumentsAnswered | read on the turn the answer's wake brings (`update_handoff::look`), the loop asked back on the clock only at the bound (`Quit::deadline`); overdue past `HANDOFF_DEADLINE`, one line; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: its answer's channel closes unanswered, and the hand-over is over on the wake's turn as an overdue one is (no applier known, one line naming the failure, read from the request's terminal; the window's mark decides); the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone` and wakes the loop, and a hand-over it dropped is over on that turn the same way; a later request is refused at the door; the job keeps nothing of it (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one per quit | dropped when the quit ends | conforms |
| preview save | `PreviewBuffer::request_save` | session-writer | DocumentsAnswered | a hand-over refused at the door — no worker serves the lane, or a body over `bt_persist::MAX_DOCUMENT_BYTES` — is a synchronous refusal said on the pane; a worker that ends with the request unanswered closes its answer channel, heard as `Refused(NoWorker)`, after its end has woken the loop; a crossing writer is `Moved` (nothing written) or `Conflict` (the `Restore` policy put their bytes back), the conflict said on the pane and their bytes the buffer's disk revision, which no quit's or stop's writer writes over until a press answers it; a refusal says why in the language table's words (a volume that cannot exchange is written the plain way instead, one switch, ruled 2026-10-15, and the first such landing on each drive is said on the pane); dirty stays on each, and nothing is sent again until the person presses save (C5); each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: the save is heard `Refused(Failed)`, and the pane says the file could not be written; the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; past `preview::PREVIEW_SAVES_OWED` saves out, a save is refused at the preview's own desk, in the pane's words, before it reaches the ledger (`persist::STORAGE_BOUND`); every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one write on the worker per buffer; a press meanwhile is the pending slot: the newest body is sent once a landing of the older one has been processed, and dropped with a conflict or a refusal, which only the next press answers; a landing for an older body moves the disk revision and is not a terminal for the newer body, which is a request of its own; nothing joins | a buffer that is gone (its tab, its pane or its edits): the answer's routing finds no buffer waiting for it and `PreviewSaves::sink` records it, then ignores it | conforms |
| a close waiting for its saves | `close_wait_over` | session-writer | DocumentsAnswered | a pane's, a tab's or a window's close whose every buffer it would lose something of has a save on the storage worker — a dirty one a save of its body, a clean one whose save has not landed any save of it — waits instead of asking, held by the window's gate (`restore::CloseWait`) and looked at on each turn (`Runtime::settle_close_wait`), never waited for on the thread, and not decided while a quit is under way or in a leaving window, whose bounds are left out of the loop's wake-up (the ended tabs' waits still run during a quit, adding no wake-up); its bound, `restore::CLOSE_WAITS_FOR_A_SAVE` (= `persist::SESSION_SAVE_BUDGET`, 3 s), is read on the turn and joins the loop's wake-up; every save landed: the close is re-run from the top, which closes when nothing is left to lose and asks when a buffer clean at the ask had its save land over a body undone since (that body is in no file); a save refused, failed on (`Refused(Failed)`) or left unanswered by the worker's end (`Refused(NoWorker)`): the pane says why, once, and the re-run close asks; a conflict: the close is withdrawn and the pane says the conflict; past the bound: the question as it always was, with one line saying a save is still on its way (`Text::GateSaveStillOnItsWay`); a shut answered `Save all` sends every dirty buffer's save the same way and goes only when all have landed and nothing a close would lose is left (else the shut is re-run and asks), the window's card naming the ones that did not; a clean buffer whose save did not land is asked about in true words (`Text::GateTitleSaveNotLanded`); a tab whose shells all exited waits the same way in the loop's cleanup (`ExitedTabWaits`), closes once its saves have landed, and at the bound closes with its pool let go if only clean buffers' saves are left (a dirty one stands), the late answer reaching the sink, which says a save that did not land once in `diagnostics.log`; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an edit (or a Reload) of a buffer the close waits for withdraws it, once: nothing is asked, and the next close asks again; a pane's close whose tab is no longer in front, or a tab's close whose tab has gone, is withdrawn; while a close waits the gate is busy, and a second close or question is dropped (ticket 58) | the saves' answers reach their buffers as every save's do; one whose buffer was discarded at the bound's question goes to `PreviewSaves::sink`, recorded and then ignored (C6) | conforms |
| a quit waiting for its saves | `Quit::saves_handed_over` | session-writer | DocumentsAnswered | a quit answered `Save` hands every dirty buffer of every window to the storage worker as a press hands it (`Runtime::hand_over_every_save`, the open editor committed first; a conflict the pane said and nobody answered is not sent), and is held in its save step (`quit::Quit::saves_awaited`) — never a wait on the thread — looked at on each turn the answers wake, its bound `quit::QUIT_WAITS_FOR_ITS_SAVES` (= `restore::CLOSE_WAITS_FOR_A_SAVE`, 3 s) read on the turn and joined to the loop's wake-up through `Quit::deadline` only while it waits; first match: every save landed and no window holds anything a quit would lose — the quit goes on to its documents; a conflict, a save refused or failed on (`Refused(Failed)`), one left unanswered by the worker's end (`Refused(NoWorker)`), or a buffer still owed (R1) — the quit is withdrawn, the panes having said why, each window's card naming its buffers (`i18n::quit_not_saved`); past the bound — withdrawn, each window's card naming the saves still on their way (`Text::QuitSaveOnItsWay`); every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | an edit (or a Reload) of a buffer the quit waits for withdraws it at once, the window's card naming it once: the body sent goes on as its own request, and the new body is a new save, which the next quit asks the card about; a close asked while the quit waits meets a busy gate or a wait not decided under a quit (ticket 58, S-6b round 3) | the saves' answers reach their buffers as every save's do, the quit withdrawn or not; one whose buffer is gone goes to `PreviewSaves::sink`, recorded and then ignored (C6) | conforms |
| a preview file's rename | `Runtime::rename_preview_file` | window (row 20) | return | a toast | — | — | row 20 |
| a files row's rename | `Runtime::rename_files_row` | window (row 20) | return | a toast | — | — | row 20 |
| a hand-editable document's write | `DocumentState::send_owed` | session-writer | DocumentsAnswered | `Refused { cause }`: a link or a volume that cannot exchange is a card at once, a disk's refusal a card at the fifth in a row; the door admits a request only while the worker is up, decided under the queue's lock (it starts no thread), and completes one no worker takes as refused and wakes the loop; the worker's end takes the same lock to mark the lane down and drop what is queued, each such request answered as refused, and wakes the loop after; a refused write is sent once more by the next press or ear pass, never on a clock; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: the write is heard `Refused(Failed)`, a refusal of the streak; the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one write in flight per document; a press meanwhile moves `desired`, the pending slot, sent after the answer; every answer is processed in worker order, a generation gating only visible effects; a `Conflict` — and, for a document sent `Merge`, any file stored for its merge — holds the document, and no write is sent until the merge folds it in (`settings.json`'s and `keybindings.json`'s on the same `DocumentsAnswered` turn, `Runtime::merge_documents`); a re-read while held moves the revision and the merge's file bytes and never releases the hold | the store, which the application holds for the process's life | conforms |
| a hand-editable document's re-read | `DocumentState::ask_read` | session-writer | DocumentsAnswered | an unreadable or unparseable file is an answer that keeps the document in force; a read no worker takes is completed as not served and wakes the loop, one line, and the next pass asks again; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: the file is not read again, one line in the failure's words, and the next pass asks again; the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one read on the worker per document; an ask while one is out is served by one more read after it | the store, which the application holds for the process's life | conforms |
| a hand-editable document's copy at quit | `StorageLane::send_recovered` | session-writer | DocumentsAnswered | the copy's own `Result`: a refused copy, or one with no receipt by `quit::QUIT_RECOVERY_BY` (a clock read on the quit's turn), cancels the quit and names the file on its card; a copy no worker takes is answered as refused where it is handed over; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: the copy is refused in the failure's words, which cancels the quit; the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; every file the job reads or writes, and the directory it flushes, is closed before its receipt is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one copy per document per quit, sent once; the next quit's documents phase begins afresh | the store, which the application holds for the process's life | conforms |
| a newer build's copy brought back | `DocumentState::bring_back` | session-writer | DocumentsAnswered | the answer's own `CopyBackDone`: a file changed since the start read it is not replaced, and a refusal is said in its words, each on an Error card that reveals the copy (`Runtime::say_copy_back_answers`); a copy no worker takes is answered as refused where it is handed over; each job runs inside `lane::task` on the lane's ledger (`persist::StorageLane`, on the completion seam), and a panic in it (`contained_panic::contain`, which the resident hook honours) is that request's `Failed`, said once by the ledger, and the worker goes on: the Bring back is refused in the failure's words; the worker's own end (a panic outside every job) drops what is queued, then the ledger ends every request still owed `WorkerGone`, says so once and wakes the loop; a later request is refused at the door; every file the job reads or writes is closed before its answer is sent and its terminal published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | one Bring back per document per press of the copy-back card (0.4.10 plan row 68d); the copy's bytes are the ones the carry pass read | the store, which the application holds for the process's life | conforms |
| a diagnostics line | `diagnostics::note` | bt-diagnostics | detached | a full queue drops the line and counts it, and the writer says how many at its next line; an append's failure is discarded; a writer that never started keeps nothing | in order | — | conforms |
| a stderr line | `diagnostics::stderr_line` | bt-diagnostics | detached | a full queue drops the line and counts it, and the writer says how many at its next line; in a run that kept its console the line is the trace queue's, which drops rather than waits, when its reader stopped reading or another thread holds its sender; before the front door closes it is the front door's answer, written where it is said | in order | — | conforms |
| Claude's agent hooks | `Runtime::apply_claude_hooks` | window (row 2) | return | `Outcome::Refused` to a toast | — | — | row 2 |
| Codex's notify hook | `Runtime::apply_codex_notify` | window (row 2) | return | `Outcome::Refused` to a toast | — | — | row 2 |
| Copilot's agent hooks | `Runtime::apply_copilot_hooks` | window (row 2) | return | `Outcome::Refused` to a toast | — | — | row 2 |
| shell integration enable and undo | `shell_integration::profile_runtime::begin_profile_install` | powershell-profile-install, powershell-profile-install-undo | PowerShellProfileProbed | a refusal is the outcome; a refused start, or a panic contained by the lane executor, is said once and is the click's refusal (`ChangeNotStarted`, `ChangeStopped`), then the wake | each its own answer, addressed to its window | a closed window's answer is dropped | conforms |
| shell integration removal | `shell_integration::profile_runtime::begin_removal` | powershell-profile-removal | PowerShellProfileProbed | the report's fates; a refused start, or a panic contained by the lane executor, is said once and is an unfinished removal (`RemovalAnswer::Unfinished`), raised as a refusal, then the wake | no identity; the newest report overwrites the slot | unaddressed: the first window takes it | D-90 |
| Windows PowerShell's language mode | `shell_integration::language::begin_language_question` | powershell-language | polled | a refused start, a panic contained by the lane executor, or a child with no answer within `POWERSHELL_PROBE_PATIENCE` is said once and filed as `Language::Failed`, which wakes every birth waiting for it; that birth gets no prefix and the next 5.1 birth asks again | one question out at a time; births that arrive while it is out wait for its answer, on their own birth workers | the process cell, read by every Windows PowerShell birth | conforms |
| the earlier PSReadLine copy's observation | `psreadline::begin_legacy_observation` | psreadline-legacy-observation | PowerShellProfileProbed | a refused start, or a panic contained by the lane executor, is said once and is the answer `no copy`: the Terminal page's removal row stays hidden | one per launch | process statics | conforms |
| the earlier PSReadLine copy's removal | `psreadline::begin_legacy_removal` | psreadline-legacy-removal | PowerShellProfileProbed | the removal's fates (`LegacyRemoval`); a refused start, or a panic contained by the lane executor, is said once and is an unfinished removal (`LegacyRemoval::Unfinished`), raised as a refusal, then the wake | each press its own answer, filed once and addressed to its window | a closed window's answer is dropped | conforms |
| PowerShell script preparation | `spawn_powershell_preparation` | powershell-script-prepare | PowerShellProfileProbed | a refused spawn is discarded; probe failures are values; a panic ends the process under the resident hook | a claim before the spawn joins concurrent asks | process-wide answers | D-86, D-87 |
| a parse probe asked again | `schedule_parse_retry` | powershell-script-prepare | PowerShellProfileProbed | a refused spawn is the answer `Failed(WorkerSpawn)`; a panic ends the process under the resident hook | a key and an attempt number; only the attempt still owed is published | process-wide answers | D-86 |
| the terminal's clipboard write | `Runtime::submit_clipboard_write` | bt-clipboard | ClipboardAnswered | on the completion seam (S-7, T-CLIPBOARD-LANE): the worker started by `lane::Executor::start_worker`, each request in `lane::task`; the door's refusal — five opens refused with 5, 10, 20 and 40 ms between them, the worker's one declared contention wait — or a panic in the task is that request's `Failed`, said once by the ledger, and the worker goes on; a landed write applies the copy's effect on the turn its wake brings, a refused one applies none and says nothing on screen; a request past the ledger's bound (18: a desk of eight pastes and one copy in each of two windows) or after the worker's end is refused at the door, synchronously, one line; the clipboard the door opened is closed (Windows: `CloseClipboard`) before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | a newer copy supersedes the window's last copy still owed (`Superseded { by }`, which leaves the worker's line unrun, `lane::Queue::withdraw`) only when no paste was asked after that copy, in any window (`ClipboardLane::a_paste_was_asked_after`): a paste reads the clipboard as it stood at its press, so otherwise the newer copy queues behind the paste; answered in admission order across the windows, copies and pastes together, on the wake's turn alone (`FolioApp::answer_clipboard`: the lane's earliest request still owed read once, each open window's answers below it taken, merged by the identity the ledger minted; T-CLIPBOARD-ORDER-HOLDS-BY-SPEED) | a closed window's request, or one it withdrew, ends in the lane's sink, which lets it go | conforms |
| a formula's LaTeX copy | `Runtime::copy_math_latex` | bt-clipboard | ClipboardAnswered | on the completion seam (S-7, T-CLIPBOARD-LANE): the worker started by `lane::Executor::start_worker`, each request in `lane::task`; the terminal's clipboard write's road; the tick is the landed write's effect (`ClipboardWriteEffect::MathCopied`); the clipboard the door opened is closed (Windows: `CloseClipboard`) before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | as the terminal's clipboard write | a closed window's request, or one it withdrew, ends in the lane's sink, which lets it go | conforms |
| a clipboard line read | `Runtime::ask_for_a_paste` | bt-clipboard | ClipboardAnswered | on the completion seam (S-7, T-CLIPBOARD-LANE): the worker started by `lane::Executor::start_worker`, each request in `lane::task`; the one door every paste enters — a terminal, a one-line field (the tab-name editor's and the palette's chords among them), the quick edit; the door's refusal or a panic is `Failed`, said once by the ledger; a paste owed past `PASTE_DEADLINE` (1 s, a clock read on the window's turn) or whose aim has gone — its pane closed, restarted or left the front, its field or page let the keyboard go — is withdrawn (`Cancelled`) and leaves the worker's line, one line; refused at the door past the bound or after the worker's end, one line; the clipboard the door opened is closed (Windows: `CloseClipboard`) before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | a paste is never superseded: a window's later paste queues behind it (up to `PASTES_OWED`, past which a press is refused on the window, said once), each read in order and spent from the front of its pane's hold; answered with the copies in admission order across the windows, as the terminal's clipboard write | a closed window's request, or one it withdrew, ends in the lane's sink, which lets it go | conforms |
| a paste into a field | `Runtime::paste_into_field` | bt-clipboard | ClipboardAnswered | on the completion seam (S-7, T-CLIPBOARD-LANE): the worker started by `lane::Executor::start_worker`, each request in `lane::task`; through `Runtime::ask_for_a_paste`; the text lands through the field's own insert door on the turn the answer is taken, if that field still holds the keyboard; a refusal is said once by the ledger and nothing on screen; the clipboard the door opened is closed (Windows: `CloseClipboard`) before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | as a clipboard line read | a closed window's request, or one it withdrew, ends in the lane's sink, which lets it go | conforms |
| a paste into a preview | `Runtime::paste_into_preview` | bt-clipboard | ClipboardAnswered | on the completion seam (S-7, T-CLIPBOARD-LANE): the worker started by `lane::Executor::start_worker`, each request in `lane::task`; through `Runtime::ask_for_a_paste`; the text lands with the file's own breaks if the same page still holds the keyboard; a refusal is said once by the ledger; the clipboard the door opened is closed (Windows: `CloseClipboard`) before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | as a clipboard line read | a closed window's request, or one it withdrew, ends in the lane's sink, which lets it go | conforms |
| the terminal's paste | `Runtime::paste_from_clipboard_into` | bt-clipboard | ClipboardAnswered | on the completion seam (S-7, T-CLIPBOARD-LANE): the worker started by `lane::Executor::start_worker`, each request in `lane::task`; through `Runtime::ask_for_a_paste`, aimed at the pane by tab, seat and incarnation; the person's input to that pane waits behind it in the pane's one queue (`PasteHold`) and follows the paste's bytes, each write as it was offered; a `Failed`, or the worker's end (`WorkerGone`, the seam's terminal, not a cancel), is the read-failed notice once, the held input released; a paste withdrawn at its deadline or when the held input passes `bt_pty::PTY_INPUT_RING_BYTES` is `Cancelled`, the held input released in order and the busy notice said once; one withdrawn because its pane went is said in the log alone; the clipboard the door opened is closed (Windows: `CloseClipboard`) before its terminal is published (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | as a clipboard line read | a closed window's request, or one it withdrew, ends in the lane's sink, which lets it go | conforms |
| a clipboard picture saved | `Runtime::save_clipboard_picture` | clipboard-picture | ClipboardPictureReady | a refused spawn, every place taken or a failed save is a paste refusal (`Runtime::refuse_paste`: one line and the notice, plan row 81; the door's refusals on the next turn, with their reasons); a panic ends the process under the resident hook; the file a save writes is closed before its answer is delivered (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | a generation per window; a superseded answer is refused under the inbox lock | an answer for a gone target is dropped | D-86 |
| a clipboard promise rendered | `Runtime::stage_clipboard_promise` | clipboard-promise | ClipboardPictureReady | the picture save's places, mailbox and wake (plan row 81): the source renders the promised files through the window's clipboard door (`ClipboardDoor::render_promised_files`, the OLE clipboard's on Windows: its contention wait through `wait::sleep_within`), into a folder the paste reserved and marked `.writing` (the staging sweep never takes a marked entry and counts it toward the cap); the `clipboard-promise` worker (`clipboard_picture::stage_promise`) renders on a thread of its own and watches its steps: a render with no step for `clipboard_picture::STALL_BOUND` (30 s) is abandoned, its folder and marker removed, its place given back and the paste refused `promise (stalled)`; a refused spawn (the worker's or the render's), every place taken or a refused render is a paste refusal (`Runtime::refuse_paste`), the render's folder removed; the window keeps no clock and never waits for it; a panic in the render is contained (`contained_panic::contain`) and is `not-rendered`, its folder removed | a generation per window, shared with the picture save; a superseded answer is refused under the inbox lock | an answer for a gone target is dropped; its folder is swept by the staging cap | conforms |
| update check | `update::spawn_check` | bt-update-check | UpdateChecked | a refusal stamps the attempt; a refused spawn records an answer and sends no `UpdateChecked`; a panic ends the process under the resident hook | one check out; a second ask shares it | process state every window reads | D-86 |
| update download and staging | `Job::answer_verb` | bt-update-job | UpdateJobProgress | `Stopped` becomes `Failed`; a refused spawn is `Failed`; a panic ends the process under the resident hook | a transaction per offer; a stale report is dropped | the application's job | D-86 |
| update launch pass | `Job::consider` | bt-update-job | UpdateJobOffer | a refused spawn runs the check and leaves the transaction for the next launch; a panic ends the process under the resident hook | once per process | the application's job | D-86 |
| trial watch | `update_trial::begin_watch` | folio-trial-watch | TrialWritesReleased | a refused spawn is one line and the held writes are never released; a panic ends the process under the resident hook; inside the watch, two declared repetitions on its own 250 ms turn, each bounded by the transaction's decision in this process — and with no decision while the process lives, by the process's life — not by a count or a clock (C5 rule 3, T-TRIAL-WATCH-REPEATS-BOUND): the `unkept` mark, while a person's change is held, asked once a turn until it is durable or the transaction is decided — not given up at the watchdog's end, because the decision is what reads it, and without it the not-kept card is lost — its asks one durable write kept across the turns (T-UNKEPT-MARK-ONE-DURABLE-WRITE): the first held turn writes and flushes the temporary; each later held turn is one rename; the folder is flushed when it lands (a home that takes no new file costs one failing create a turn, and a write refused at its file flush is written whole again at the next) — or, once a write's rename put its bytes at the mark's name and only its folder's open or flush was refused, that folder flush alone; and U-35's reserved trial's own commit (`update_apply::commit_last_trial`), asked once a turn after a refusal until it commits, the journal no longer waits for it, or the decision — its one road to a commit — each ask one non-blocking take of `H\lock`, a journal read asked again for up to 2 s (`JOURNAL_WRITE_WITHIN`) while it fails, a receipt read, and a journal write whose hold is asked again within `JOURNAL_HELD_WITHIN` (10 s) through the wait door with `H\lock` held all the while — its temporary written and flushed once, each held round that temporary's rename alone, never a flush (T-JOURNAL-WRITE-UNDER-HOLD) — so held asks come at most once per 10 s; each streak's first refusal is said, with what its first ask said on its way, and the mark's ask whose rename left its bytes at its name; other changes of refusal within a streak are summarised by its end, said once with the number of refused asks and the last refusal, after what the ask that ended it said on its way | one per trial | the process slot | D-86, D-87 |
| trial claim | `update_trial::take_the_claim_within` | main (row 28) | return | not had: one line and the process leaves | — | — | row 28 |
| update leave guard | `update_handoff::leave_armed` | main (row 29) | return | a timeout or a dead guard is said here, in a box | one per process | — | owner-thread |
| update transaction sweep | `<Machine as World>::on_a_worker` | bt-update-sweep | detached | a refused spawn keeps the transaction for the next start; a failed step is one line; a panic ends the process under the resident hook | one per transaction | — | D-86 |
| the uninstaller's door process | `uninstall::run` | folio-uninstall-cleanup | return | each entry's fate in the door's report; a refused spawn is a refused entry; a started remover is let go with no handle kept and no completion sink; a panic is the door's exit with Rust's own panic code, since this process installs no panic hook | one per process | the door's report and its exit code | D-86 |
| the copied native remover | `uninstall::remover_standalone` | folio-uninstall-remove | return | the removal's failure is written beside the plan and is its exit code; the remover is let go once started, with no handle kept and no completion sink; a panic is its exit with Rust's own panic code, since this process installs no panic hook | one per process | the plan's folder | D-86 |
| `folio mcp`'s door process | `mcp_server::run_verb` | folio-mcp, folio-mcp-link, folio-mcp-pipe | return | a malformed line is refused on standard error with one constant line, never what it was given, and is exit 2; a writer or link worker that cannot start ends the session, exit 1; a link reader that cannot start fails its request as `folio_not_running` and the next request connects again; a link that cannot be made (a Unix connect waits no longer than the hello's bound), that ends, or that a write breaks answers each request waiting on it with its structured error (a write that broke it: `no_answer` past its bound, `folio_gone` otherwise) and the loop goes on — a link whose reader heard it end is closed by that reader, and a request registered after that goes on a new connection; a panic on any of its threads — these three and the loop's `folio-mcp-writer`, which `Spawner` starts under the name the loop gives it — ends the process with exit 101 after Rust's own message on standard error — `run_verb` installs a hook that exits after the default one, since a thread unwound alone would leave the session without its reader, link worker or writer, whose completion channel does not tell a panic from its end | one per process; requests on the one link by their own request ids; at most 32 held, a cancelled one counted until the link worker lets it go, unsent when it had not been | standard output, the session's own; an answer whose request was cancelled or whose session ended is written nowhere | conforms |
| stale claim sweep | `main` | folio-claim-sweep | detached | a refused start, or a panic contained by the lane executor, is said once; a sweep is one line | one per start | — | conforms |
| Blank browsers left behind | `main` | folio-blank-sweep | detached | a refused start is said once in `diagnostics.log`; a record the sweep cannot settle is left for the next start and said, one line each; a panic ends the worker and leaves every record unsettled for the next start | one per start | — | conforms |
| a deleted browser profile's folder (0.5.0 T-05-BROWSER-PROFILES) | `browser_profiles::remove_profile_folder` | folio-profile-folder | BrowserProfilesAnswered | every removal is owed exactly one answer, its `FolderAnswerer`'s: `Ok` when the folder is gone or was never made, the error when it could not be removed (said once in `diagnostics.log`); a refused spawn drops the answerer with the closure that held it, and a dropped answerer answers that the removal ended without an answer; a panic ends the process under the resident hook; an answer that is not `Ok` keeps the record, marked, with its line saying the folder stayed, and `Delete` asks again | one worker per profile whose record the file holds marked for removal; a profile already out is not asked again until its answer | `ProfileFolders`' queue: the answerer queues its answer and wakes the loop with `BrowserProfilesAnswered`, whose handler (`FolioApp::answer_browser_profiles`) takes every queued answer — the record taken last on `Ok`; Codex review of the branch, 2026-12-04, P1: not `detached` — the record waits for the folder's answer | conforms |
| a Mac's Blank store records read for the start's sweep (0.5.0 T-05-BROWSER-PROFILES-MACOS) | `ProfileFolders::begin_store_sweep` | folio-blank-store-records | BrowserProfilesAnswered | a refused start is said once in `diagnostics.log` and nothing is swept this start (the records stay for the next); an unreadable record is read as its error and left by the sweep, said; a panic ends the process under the resident hook | one per start, only where profiles are stores | `ProfileFolders`' records queue: the worker queues what it read and wakes the loop with `BrowserProfilesAnswered`, whose handler (`FolioApp::answer_browser_profiles`) takes it once and sweeps on the window thread (`browser_profiles::sweep_stores_read`), WebKit's | conforms |
| a removed Blank store's record deleted (macOS, 0.5.0 T-05-BROWSER-PROFILES-MACOS) | `bt_platform::webview::macos::remove_blank_store_record` | folio-blank-record | detached | a refused start and a record that could not be deleted are each said once on stderr (`BT_MAC_WEB`); a panic ends the process under the resident hook; a record left names a store already removed, which the next start's sweep asks WebKit to remove again (an identifier it no longer has answers ok) and then deletes the record | one per Blank store removed, after its removal answered ok | none: detached — the store is gone before the worker starts, and nothing waits for the record (Codex review of ticket 14, nit) | conforms |
| an agent's Blank browser kept, closed and ended | `bt_platform::webview::start_keeper` | folio-blank-keeper, folio-blank-ender | WebPageSpoke | a worker that cannot start refuses the environment, which is the page's fault card; the keeper's failures are its reports (`KeeperReport`), read by `pump_web_environments` on the spoke; a panic ends that worker: the keeper's leaves the folder and its record for the next start's sweep, the ender's leaves the browser to its `Browser.close` and, failing that, to the next start's sweep | one keeper and one ender per Blank profile, never asked for twice | the profile's owner on the window thread: a report whose pane is gone is still carried out (the exit, the cleanup) and its outcome is told to no pane | conforms |
| video prewarm | `bt_platform::video::prewarm` | folio-video-prewarm | detached | a refused start is answered to `main`, which says it once (the first hover starts the platform itself); a panic ends the process under the resident hook | one per start | — | conforms |
| a video seat's engine | `VideoSeats::open` | folio-video-engine | polled | an engine not built within `OPEN_BUDGET` reads `Unresponsive` on both platforms, and so does a refused spawn (plan row 189 closed row 152's R7); a seat whose engine reads it is given one more `OPEN_BUDGET` from that first reading, on the clocked pass's handed instant, and is retired only if it still reads it, saying the player did not start (row 189); a source neither loaded nor refused within `LOAD_BUDGET` of the open is the engine's own refusal, `NotLoaded`, said once, and the seat is retired with its sentence; a panic ends the process under the resident hook | the newest generation | the seat owns it; a replaced seat's engine is shut down | D-86, D-88 |
| video seat shutdown | `VideoSeats::close` | window (row 25) | return | none: the door sends `Shutdown` and lets the engine thread go, which cannot fail; a thread that does not leave is the way out's (`MediaQuiet`, row 27), which says it | — | — | conforms |
| media quiet at exit | `bt_platform::video::shutdown_media_session` | main (row 27) | return | an engine or a reader still standing at its deadline is one line each, and the platform goes down over it; a refusal of the door leaves the platform to the process's end | — | — | row 27 |
| trace lines | `trace_sink::offer_stderr_line` | bt-trace-sink | detached | a full queue drops the line and counts it; a writer that never started reports nothing; a panic ends the process under the resident hook | in order | — | D-86, D-87 |
| trace flush | `trace_sink::flush` | main (row 17) | return | past `FLUSH_TIMEOUT` the writer is let go | — | — | owner-thread |
| diagnostics settle | `diagnostics::settle` | main (row 30) | return | past `SETTLE_WITHIN` what is still queued is let go with the process | — | — | owner-thread |
| launch hand-over | `launch_wire::hand_over` | main (row 18) | return | every failure opens a window here | — | — | owner-thread |
| data directory endpoints | `open_the_data_directorys_endpoints` | window (row 24) | return | a failed start is latched as no endpoint | once per process | — | row 24 |
| web environment | `WebSeat::start_environment` | window (row 21) | WebPageSpoke | an error where it stands or in the callback is the page's fault card; a missing callback meets the start deadline | a generation per seat; a second ask joins the creation out | a gone seat's queue is never drained | owner-thread |
| web controller | `WebSeat::step` | window (row 21) | WebPageSpoke | an error where it stands or in the callback is the page's fault card | a generation per seat; an orphaned controller is closed when it arrives | an orphaned controller is closed | owner-thread |
| web rehost | `WebSeat::rehost` | window (row 21) | return | the rehost's report | — | — | owner-thread |
| web navigation | `WebSeat::step` | window | WebPageSpoke | a refused navigation or a failed load is the page's fault card | no request id: matched by address | a gone seat's queue is never drained | D-91 |
| web thumbnails | `PageShrinker::send` | folio-web-thumb | WebPageSpoke | a refused spawn panics the window thread; an undecodable page has no picture; a panic ends the process under the resident hook | a ticket per job; a stale ticket is dropped | per window; a closed window's worker ends | D-86, D-87 |
| present | `Runtime::present_seats_and_commit` | window (row 9) | return | a render or commit error goes to device recovery | an unchanged frame is not presented | — | owner-thread |
| device recovery | `FolioApp::recovered_from_a_lost_device` | window (row 10) | return | three attempts with sleeps between them; giving up stops the process | — | — | row 10 |
| first GPU open | `gpu_door::open_first_window` | window (row 23) | return | an error fails the window's creation | once per process | — | owner-thread |
| surface and compositor birth | `Runtime::open_window` | window | return | an error fails the window's opening | per window | — | owner-thread |
| the compositor's window size | `Runtime::resize` | window | return | an error is the caller's | the same size commits nothing | — | owner-thread |
| window title | `Runtime::flush_title` | window (row 14) | return | a refusal keeps the title wanted | the latest value, at most once a frame | — | owner-thread |
| IME caret area | `Runtime::apply_ime_cursor_area` | window (row 22) | return | a refusal keeps the area wanted | the latest value, at most once a turn | — | owner-thread |
| pointer cursor | `Runtime::apply_pointer_cursor` | window | return | a refusal is discarded | the latest value | — | owner-thread |
| window visibility | `owner_door::set_visible` | window | return | a refusal is the caller's | — | — | owner-thread |
| window focus | `Runtime::open_from_notification` | window | return | a refusal is discarded | — | — | owner-thread |
| where the window is | `Runtime::observe_window_place` | window (row 13) | return | a refusal keeps the last answer | once per turn | — | D-94 |
| font family lookup | `settings::monospace_family_files` | window (row 5) | return | a refusal reads as no files | one per stored face | — | owner-thread |
| watch steward | `EarHandle::want` | watch-steward | WatchStewardAnswered | a failed start is a member's report; a refused spawn leaves the work marked, one line; a panic in the steward is contained (`contained_panic::contain`): the worker is marked gone and the next request starts another, which serves every open ear; a watch the steward retires has its directory handle closed before the round's reports are published — but a watcher still inside the kernel past `bt_platform::DIR_WATCH_RETIRE_BUDGET`, which is let go with its handles, never closed under it (D-40), and said once (T-ANSWER-AFTER-THE-FILE-IS-CLOSED) | the wanted set; the worker serves the current state | a closed ear's reports are removed | D-86 |
| a mail errand (0.5.0 T-05-MAIL-CLIENTS) | `MailErrands::begin_mail_errand` | folio-mail | ConnectorAnswered | a full house (`ERRANDS_CEILING` errands out) or a refused spawn is the door's synchronous refusal and its terminal, and the answer is never called; every admitted errand is owed exactly one terminal, the answer called once on its worker with `Ok` or with the errand's `Err` (no app password kept, the secret store's refusal, the connection, its TLS, the server's refusal, a cut answer, a frozen record that no longer matches); the worker fetches the account's app password from the secret store (`SecretStore::fetch_secret`) and the keep-password errand stores the pasted one (`SecretStore::store_secret`) and the forget-password errand deletes it (`SecretStore::delete_secret`), both on the worker's `WorkerCtx`; a panic ends the process under the resident hook | one worker per errand, at most `ERRANDS_CEILING` out; none coalesced, none superseded | the requester's answer, a callback it handed the door, called once on the folio-mail worker; a requester that has gone drops it there. 2026-12-03 (review P2-7): not `detached` — an admitted errand owes its requester that answer. The signal words have none for an answer handed to a callback on the worker; `return` is the closest: the errand's result is its worker's return, handed whole to the answer. 2026-12-03 (T-05-CONNECTOR-ACCOUNTS): the first window requester is the Connectors page, whose door (`connector_accounts::ConnectorDoor`) queues each answer and wakes the window with `ConnectorAnswered`; the handler adopts every queued answer, and a window that has closed leaves nothing owed | conforms |
| an agent action's log line (0.5.0 T-05-ROUTE-ENVELOPE-LOG) | `ActionLogFile::start` | folio-action-log | return | a refused spawn is the door's error, and with no log every tool call is refused for want of a line; a reservation is refused at once (`ActionLogFile::reserve_line`'s error, its answer never called) when `ACTION_LOG_ORDERS` reservations already wait or the worker has ended; every queued reservation is owed exactly one answer, the callback it handed the door called once on the folio-action-log worker with its slot or the refusal: the folder held by another writer (`agent-actions.lock`, held for the worker's life), the folder or a file not writable, the line's room not taken by the disk (the log lengthened by it, written and synced before a slot is issued; at a rotation the room of every line out written into `agent-actions.next.log` first, its rename to the log's name the last step, retried before the next reservation when refused; the folder taken over only once a rotation left part way is finished or undone and the `lost=<n>` line for the room a writer before left is written and synced), `PENDING_LINES_LIMIT` lines open; a fault is said once in `diagnostics.log` until the log can be written again; a completion is an order handed over without waiting, one the worker could not write whole is put back to room and counted (not again when its notice stood whole), and one that could not be handed over (the worker ended) leaves its room at the end of the log, which the folder's next writer counts; the next line written says how many (`lost=<n>`); a panic ends the process under the resident hook | none: orders in the order handed over; a slot completed once, a second completion of it writes nothing | the requester's answer, a callback it handed `ActionLogFile::reserve_line`, called once on the folio-action-log worker; a requester that has gone drops it there, and the slot it carried, let go uncompleted, gives its room back at the next reservation and writes nothing. 2026-12-04 (T-05-19 review P2): not `detached` — each queued reservation owes its requester that answer; as for the mail errand, the signal words have none for an answer handed to a callback on the worker, and `return` is the closest | conforms |
| the tool endpoint (0.5.0 T-05-MCP-PANE-TOOLS) | `tool_wire::open` | folio-tool-open, folio-tool-endpoint, folio-tool-link, folio-tool-say | ToolSpoke | a name that cannot be made is no endpoint and no pane is told one; a listener that cannot start (a refused spawn, the kernel's refusal) withdraws the name from every later birth (`tool_credential::tool_endpoint_failed`), and the panes already told hear that Folio is not running; a connection past `MAX_TOOL_CONNECTIONS`, or whose threads cannot start, is let go before its hello with no frame, and a connection keeps its place until the window has heard its end, a refused hello's included (its writer is told to end and closes the link); a call past `MAX_CALLS_IN_FLIGHT` is answered `too_many_in_flight` before anything is reserved; a list past `TOOL_INBOX_BOUND` is answered `busy` at once, and a call meets that bound when its reservation comes back and is answered `busy`, its slot let go writing nothing; a cancel is carried once and only for a call outstanding, so the control traffic is bounded by those counts; a link that ends parks its end once, and the window ends every call waiting on its connection (`ToolFace::connection_closed`) and takes the connection out of the registry; a panic ends that link's thread and its link with it | one endpoint per process; a connection per `folio mcp` | an answer for a link that has gone is dropped with its writer | conforms |
| a tool call's answer (0.5.0 T-05-MCP-PANE-TOOLS) | `ToolEndpoint::say` | folio-tool-say | return | a connection gone answers `false` and the frame goes with it; a write that fails ends the link, and its calls end `outcome_unknown:disconnected` when the window hears the end | in order, per connection | an answer for a gone connection is dropped | conforms |
| a configuration root for the grant door (0.5.0 T-05-MCP-PANE-TOOLS) | `ToolEndpoint::resolve_roots` | folio-config-root | ToolSpoke | every ask is owed exactly one answer, its `RootsAnswer`'s: each root as the file system resolves it, or every root unresolved when the worker could not start (a refused spawn drops the answer with the closure that held it, and its drop answers; said once on standard error); a root that does not resolve refuses its call `root_moved` and admits nothing; a panic ends the process under the resident hook | one worker per call or grant answer held for its roots, none coalesced; a call withdrawn during the hop leaves its ticket holding nothing, and the answer is dropped when it comes | the endpoint's inbox: parked as `ToolInbound::RootsResolved` and the loop woken with `ToolSpoke`, whose handler (`FolioApp::serve_tool_endpoint`) hands the held call to `ToolFace::admit` or the held answer to `ToolFace::grant_answered`; not `detached` — the call waits for its root (the coordinator's ruling, 2026-12-05) | conforms |
| the file of an agent's page (0.5.0 T-05-MCP-PANE-TOOLS, the part-2 review's P2-5) | `ToolEndpoint::resolve_page` | folio-page-file | ToolSpoke | every ask is owed exactly one answer, its `PageAnswer`'s: the file's final path or why there is none, or an error when the resolver lane is full or the worker could not start (a refused spawn drops the answer with the closure that held it, and its drop answers; said once on standard error); the page lands only on the seat its open made, while that seat stands as it was made; a panic ends the process under the resident hook | one worker per page open, on the resolver lane (MAX_RESOLVERS: each worker keeps its place until it ends), none coalesced; an open withdrawn meanwhile still lands its page, the person's like any other | the endpoint's inbox: parked as `ToolInbound::PageResolved` and the loop woken with `ToolSpoke`, whose handler (`FolioApp::serve_tool_endpoint`) hands it to `FolioApp::agents_page_resolved`, which lands the page and answers the open; not `detached` — the open waits for its page | conforms |
| a calendar errand (0.5.0 T-05-ICS-READER) | `CalendarErrands::begin_calendar_errand` | folio-calendar | ConnectorAnswered | a full house (`CALENDAR_ERRANDS_CEILING` errands out) or a refused spawn is the door's synchronous refusal and its terminal, and the answer is never called; every admitted errand is owed exactly one terminal, the answer called once on its worker with `Ok` or with the errand's `Err` (no address kept, the secret store's refusal, a status, a body past the cap, no answer, a body that is not a calendar); the worker fetches the calendar's address from the secret store (`SecretStore::fetch_secret`) and makes one `GET` (`bt_platform::http::https_get`, its own phase timeouts and budget), and the keep-address errand stores the pasted address (`SecretStore::store_secret`) and the forget-address errand deletes it (`SecretStore::delete_secret`), all on the worker's `WorkerCtx`; a panic in the errand is contained at the worker's boundary (`contained_panic::contain`) and answered as `Panicked` | one worker per errand, at most `CALENDAR_ERRANDS_CEILING` out; none coalesced, none superseded; a feed read is held for the calendar's refresh and an events errand inside it answers from that copy without a fetch | the requester's answer, a callback it handed the door, called once on the folio-calendar worker; a requester that has gone drops it there. Not `detached`, for the mail errand's reason (review P2-7): an admitted errand owes its requester that answer; `return` is the closest signal word. The window requester is the Connectors page, whose door (`connector_accounts::ConnectorDoor`) queues each answer and wakes the window with `ConnectorAnswered`, as for the mail errands; the calendar tools (0.5.0 plan ticket 27) are the next | conforms |
<!-- window_waits.tsv # completions: end -->

---

## 6. Doors

**The admission rule: a new side effect gets a door.** A door is the single
named entrance to one kind of effect, so that the question "where does this
happen" has one answer and a guard can hold it.

| effect | door | what holds it |
|---|---|---|
| restoring the program-owned mode state of one terminal pane | `TerminalAdapter::reset_program_modes(PtyTransport)`, reached only through the owning `DualPlaneSession::reset_program_modes`, which applies the screen switch through the session's own `apply_events` and moves `screen_revision`; the one app caller is `Runtime::reset_terminal_modes` (pane menu and command palette), which names the transport from the pane's `ConPtyKind`. It mutates the session-owned terminal on the thread that owns the session, writes no bytes to the child, starts no process and waits on no thread | `reset_program_modes_restores_the_shell_without_writing_to_it`, `reset_program_modes_leaves_focus_reporting_where_the_transport_keeps_it`, `a_reset_during_an_open_resize_survives_the_reconcile`, `a_reset_session_is_back_on_the_primary_screen_and_hears_the_next_prompt` in `bt-term`; the pane-menu and palette pins in `bt-app` |
| reading file bytes | `bt_platform::file_reads` — thirteen named lanes (U-13 added `UpdateJournal`, the trial's watch; U-14 added `Update`, the archive and its manifest), `Lane`, `Ledger::add`, the process-wide `LEDGER` | `file_reads_doors.txt` admits items as a set of keys, without per-site counts, plus a source guard |
| reading who owns an install folder, the macOS install attributes and Homebrew's Caskroom record | `bt_platform::install_evidence` — `owner_of`, `current_account`, `attribute` (read-only: `GetNamedSecurityInfoW` and the process token on Windows, `stat`, `geteuid` and `getxattr` on Unix); the attribute's bytes are charged to `file_reads`' `Lane::Install`; `install_channel::installed_version` lists the fixed/default or attributed Caskroom's `.metadata` through `files::read_directory` and reads the recorded link with `read_link` | its own module, one function per read; its callers are `install_channel::read`, `install_channel::homebrew_marks` and `install_channel::homebrew_record`; no environment read and no child process |
| reading a resource out of an executable without running it (E-14) | `bt_platform::pe_resource::read_rcdata(path, name, limit)` (U-14) — `LoadLibraryExW(LOAD_LIBRARY_AS_DATAFILE \| LOAD_LIBRARY_AS_IMAGE_RESOURCE)`, `FindResourceW(RT_RCDATA)`, a copy, `FreeLibrary`; charged to `file_reads`' `Lane::Update` as one opaque load; `Unsupported` off Windows | its own module; its one caller is `update_archive::EmbeddedManifest` |
| reading a keyboard layout's Shift table | `bt_platform::keyboard_layout_shift_table(&WorkerCtx, layout)` (T-KEYBOARD-CTRLALT round 4) — `RegGetValueW` reads the layout's `Layout File`, `LoadLibraryExW(LOAD_LIBRARY_SEARCH_SYSTEM32)` loads it, `GetProcAddress(KbdLayerDescriptor)` exposes its tables, and the copied Shift column outlives `FreeLibrary`; Windows only, worker only | `window_waits.tsv`'s `worker-door-body` effect row and `GetProcAddress` owner; the `WorkerCtx` parameter is the refusal pin, `layout_tables` has the one product call, and no §5.3 window-thread row is added |
| classifying a Windows program-search directory | `bt_platform::program_path_directory(&WorkerCtx, path)` (T-OS-SIGNALS-WIN) — rejects non-absolute entries, classifies UNC and remote drive roots before touching them, and asks metadata only for a local or removable path; the program walk excludes remote and missing entries, and excludes removable entries while `WATCH_REMOVABLE_VOLUMES` is false | `window_waits.tsv`'s `[windows]` `worker-door-body` effect row; the `WorkerCtx` parameter is the refusal pin, `programs_lane::walk` has the one product call, and no §5.3 window-thread row is added |
| deciding whether a downloaded Windows release is the same publisher's Folio, and whether this build may update itself | `bt_platform::trust` (U-15) — in process, no child: `WinVerifyTrust` (`WINTRUST_ACTION_GENERIC_VERIFY_V2`) and its provider data, `CryptVerifyTimeStampSignature`, `CertGetCertificateChain` / `CertVerifyCertificateChainPolicy`, `CertNameToStrW`, `GetFileVersionInfoW`, and `IAppxFactory`'s package reader for `folio.msix`; `verify_release_file`, `verify_release_package`, `verify_sidecar`, `running_identity`, `running_capability`. Each call's reads are charged to `file_reads`' `Lane::Update` as one opaque read; any revocation fetch is Windows' own, inside those calls. Opens memory certificate stores only and writes no store; `Policy::ExclusiveRoot` (tests) is a `CertCreateCertificateChainEngine` over a memory root store. Worker only; `Unsupported` off Windows | its own module; no product caller until the Windows Prepare (U-20); `update::tests::the_trust_door_opens_no_system_certificate_store` pins its stores |
| creating a file only where nothing of its name exists, under a directory held open | `bt_platform::exclusive_create::Directory` (U-14) — `open` (backup semantics and `FILE_FLAG_OPEN_REPARSE_POINT`, without `FILE_SHARE_DELETE`; `O_DIRECTORY \| O_NOFOLLOW` on Unix), refusing a link; `create_new` (`NtCreateFile(FILE_CREATE, FILE_OPEN_REPARSE_POINT)` relative to the held handle; `openat(O_CREAT \| O_EXCL \| O_NOFOLLOW)`); `rename_new` (`NtSetInformationFile(FileRenameInformation)` relative to the handle, never replacing; `linkat` then `unlinkat`); a name is one component; worker only | `exclusive_create::tests` over real folders; its one caller is `update_archive::expand` |
| making an update transaction durable, and the installation's two locks | `bt_platform::install_txn` (U-11) — `durable_write` (a temporary file beside the target → write → `FlushFileBuffers` / `F_FULLFSYNC` → rename over the target → the directory flushed: `FlushFileBuffers` on a handle opened with `FILE_FLAG_BACKUP_SEMANTICS`, `F_FULLFSYNC` on the directory's descriptor), `DurableWrite` (`durable_write` asked again: a refused rename keeps its flushed temporary and the next ask is that rename alone, then the directory flush; a temporary removed by another program between asks is written again once; given up (`give_up`, which answers a refused removal) or dropped unlanded, the temporary is removed — the journal's held rounds and the window's mark, T-JOURNAL-WRITE-UNDER-HOLD), `durable_move` (`MoveFileExW(MOVEFILE_WRITE_THROUGH)` / `renamex_np(RENAME_EXCL)`, never over an existing file, then both directories flushed), `flush_current_user_key` (`RegFlushKey`, Windows only), `durable_remove` (a file or a directory tree removed, then its directory flushed; nothing there is success — U-12), `durable_create` (`durable_write`'s steps with a rename that never replaces: the trial's receipt, on the storage worker — U-13), `durable_create_dir` (a folder that must not exist yet, then its parent flushed: the macOS home and a transaction's folders — U-27), `durable_copy` (`durable_create`'s steps with the bytes streamed from a reader: the Windows Prepare's staged set and rescue copy — U-20), `available_bytes` (`GetDiskFreeSpaceExW` / `statvfs`: the Windows Prepare's reservation — U-20), `flush_directory_on_disk` (the directory flush alone, writing nothing: the exchange door's, and the trial watch's for an `unkept` mark whose write was refused after its rename — T-TRIAL-WATCH-REPEATS-BOUND), `try_hold` / `hold_within` with `Hold::Shared` (read-only open, existing file) or `Hold::Exclusive` (`LockFileEx` / `flock`, released by `Held`'s drop); three arms: Windows, macOS, and a refusal naming the door everywhere else; every failure names its `Stage`; worker only, except the start's update pass before the loop exists (`try_hold` and `durable_remove`, §5.1) | `install_txn::tests`: the order over a recording fake of its `Surface` trait, the real arms over temporary folders, the locks across two processes |
| replacing a document the storage worker has read, keeping what it held | `bt_platform::replace_keeping_displaced(&WorkerCtx, temp, target)` (T-EXCHANGE-DOOR; `docs/plans/design/settings-reread-2026-10-11.md` (b)1, (b)2) — a target that is a symbolic link or has a second name is refused (`ExchangeRefusal::Link`) before anything is written; Windows `ReplaceFileW(target, temp, <name>.displaced-<pid>-<nanos>-<n>)`, the name from `bt_platform::sibling_path` asked absent first (a taken name is `BackupNameTaken`, never passed to the call), the attribute word staged and 1175/1176/1177 through `file_replace::replace_keeping_backup_with`, the ladder `replace_file_preserving` shares; macOS `carry_metadata` and `F_FULLFSYNC` of the temp, the volume's `VOL_CAP_INT_RENAME_SWAP` asked, then `renamex_np(RENAME_SWAP)`; Linux `carry_metadata`, `fsync`, `renameat2(RENAME_EXCHANGE)`; every other platform refuses. A volume or platform without the exchange answers `ExchangeUnavailable` with the target untouched, and there is no plain-rename fallback. On success the target's directory is flushed (`bt_platform::flush_directory`: `install_txn`'s `FlushFileBuffers` on a backup-semantics handle and `F_FULLFSYNC` on the directory's descriptor, `fsync` of the directory on Linux) and the answer `Displaced { path }` names the file holding the old bytes, which the door never removes; a flush that fails after the exchange is `NotDurable`, still naming it. The first write is `bt_platform::rename_without_replacing_durably(&WorkerCtx, from, to)`: `rename_without_replacing`, then the same flush; `rename_without_replacing` itself is unchanged for its window-thread callers (row 20). Worker only | `window_waits.tsv` `# effects` rows `worker-door-body` / `WorkerCtx` for `exchange::replace_keeping_displaced` and `exchange::flush_directory`; the `WorkerCtx` parameter is the refusal pin and no §5.3 row is added; `exchange::exchange_tests` (the seam's refusals, partial states and flush, and the real exchange on each platform); no product caller until T-STORAGE-WORKER-REQUEST |
| the update's entrance at logon: one registry value | `bt_platform::logon_hook` (U-22) — `arm` (the command `"<H>\<txn>\rescue\folio.exe" --update-recover` measured against the documented 260 characters before anything is written, then `FolioUpdate-<txn8>` written under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`RUN_KEY`), `RegFlushKey`, read back and compared byte for byte; only then the proof `logon_hook::Armed`, which `update_txn::Event::Armed` carries, so the journal cannot record `Armed` first), `disarm` (removed and flushed; absent is success), `clean` (`--uninstall-cleanup`'s per-copy row: an entrance of the door's own shape, `clean_by`'s name `FolioUpdate-<txn8>` and command `"<rescue>" --update-recover`, naming this copy's home or a vanished program; every other value of the key is left, and a value whose name is not the door's is never read); the key and the value prefix are the only registry surface the updater writes; the `_in` forms take the key and a `Registry` so tests use `HKCU\Software\Folio-Test\<random>` or a recording fake; Windows only, a refusal naming the door elsewhere; every refusal names its `Stage` | `logon_hook::tests` (the order over a recording fake; the real registry under a key of the test's own); the uninstall inventory row `Update entrance` |
| an update's entrance that survives a power cut, macOS | `bt_platform::launch_agent` (U-26) — `arm(agents, txn, rescue_exe, home)` writes `io.github.lulu-loopp.folio.update-<txn8>.plist` (a fixed template: `Label`, `ProgramArguments = [rescue_exe, "--update-recover", home]`, `RunAtLoad`) through `install_txn`'s durable write (file and folder `F_FULLFSYNC`), reads it back through `file_reads`' `Lane::Update` and compares, and only then answers `install_txn::Armed`, the proof the journal records `Armed` on; `disarm` removes it (absent is success) and flushes the folder; `sweep` removes every plist of that exact name shape for `--uninstall-cleanup`; the folder is a parameter; no `launchctl` call; arming refused by name off macOS | `launch_agent::tests`: the order over `install_txn`'s recording fake (`armed_follows_a_full_fsync_of_the_plist`), the template through `plutil -lint` on macOS, the sweep and `disarm` over temporary folders |
| the rescue clone of a macOS bundle | `bt_platform::macos_update::rescue_clone(old_bundle, clone)` (U-26) — `clonefile(CLONE_NOFOLLOW \| CLONE_NOOWNERCOPY)`, or `/usr/bin/ditto` on `ENOTSUP` / `EXDEV`; then `codesign --verify --deep --strict -R=<the old bundle's designated requirement>` and the clone's cdhash equal to the old one's; answers the clone's main executable; a clone that fails the check is removed; refused by name off macOS | `macos_update::tests`: a tiny ad-hoc-signed synthetic bundle cloned on APFS (byte-identical executable), another build refused |
| carrying a managed copy's marks onto the staged bundle, macOS | `bt_platform::macos_update::carry_attributes(bundle, attributes)` (0.4.8 D1; managed-update M1) — per attribute `setxattr(XATTR_NOFOLLOW)` on the bundle directory, read back with `getxattr(XATTR_NOFOLLOW)` and compared byte for byte, then `F_FULLFSYNC` on the directory; the bytes are the ones the manager wrote on the running bundle, never composed here; refused by name off macOS | its one product caller is `update_prepare_macos`'s `carry` (Homebrew's Prepare); `update_prepare_macos::tests::a_homebrew_copys_press_records_its_marks_and_carries_them_onto_the_staged_bundle` and the Homebrew M rows in `update_apply_macos::tests` |
| mounting the update image, macOS | `bt_platform::macos_update` (U-17) — `attach(worker, image, mount_dir)` runs `hdiutil attach -nobrowse -readonly -noautoopen -mountrandom` and answers a `Mount` (no `Clone`, no `Drop`, `#[must_use]`) that only `detach(worker, mount)` consumes; `with_image` attaches, hands the mount point to its body and detaches whatever the body answers; `mounts_under(root)` reads the mount table (`getfsstat`, `MNT_NOWAIT`) for every mount point strictly below `root`'s real path, so a mount under the home is found with no record, and `detach_all_under` is M1's step before `H/<txn>` is deleted; refused by name off macOS | `macos_update::mount_tests`: every exit road over a stand-in `hdiutil` with its own mount table, the attach's deadline, the device-table grammar from fixture output, and on macOS a real image attached under a temporary home and found without a record |
| exchanging the installed macOS bundle with the staged one, the processes running from a file, and whether a file is held open | `bt_platform::install_flip` (U-28, U-23) — `exchange(live, staged)`: `renamex_np(RENAME_SWAP)` through `install_txn`'s `Surface` (`Replace::Swap`, `durable_exchange_with`), then `F_FULLFSYNC` on each folder; Windows' arm refuses a swap by name (its flip is one `install_txn::durable_move` per file), and so does every platform without an arm. `running_from(executable)`: macOS `proc_listallpids` and `proc_pidpath`, matched by device and inode, each with its start instant (`proc_pidinfo` `PROC_PIDTBSDINFO`); Windows (U-23) `K32EnumProcesses` and `QueryFullProcessImageNameW`, matched by volume serial number and file index, each with its creation time (`GetProcessTimes`; a process that has exited is not running); `still_running`, `started_of`; **`parent_of_this_process` (0.4.7 U-37)** — this process's parent by pid and start instant, only when it started before this one (macOS `getppid`, Windows the process snapshot's parent pid, `CreateToolhelp32Snapshot`): the recovery build's own starter, which is no candidate; read only, no wait, not reachable from the window thread; refused elsewhere. **`arguments_of(process)` (0.4.7 U-40, macOS)** — the arguments a process was started with, `sysctl(KERN_PROCARGS2)`, answered only while its pid has its recorded start instant (asked before and after the read): the macOS holders tell the trial they launched through LaunchServices by its own words; read only, no wait, not reachable from the window thread; refused elsewhere. `held_open(path)` (Windows, U-23): an open for reading and writing with no sharing, closed at once — a sharing violation (any other handle, or a running image's section) is `true`; E-7's process check. **Since U-29 one effect on a process**: `ask(process, images, Ask::Quit | Ask::End)` sends `SIGTERM` or `SIGKILL` only after `runs_from` shows that pid, with that start instant, running from one of `images` — the rollback's stop of a trial LaunchServices started (not the stopper's child). **Windows since U-24**: the process opened (`PROCESS_TERMINATE`) and its creation time read again from that handle, so a pid reused since the list is never touched; `Quit` posts `WM_CLOSE` to each of its visible, unowned, non-tool top-level windows (a person's close; Folio listens to no other quit road, so a process with no such window is asked by nothing and its grace runs out), `End` is `TerminateProcess` on the same handle; refused elsewhere. | `install_flip::tests` (the order over the recording fake, a real exchange of two folders, this test process found by its image, a started synthetic program listed while it runs and not after, a running image held open) and `update_apply_macos::tests`, `update_apply_windows::tests` |
| removing a program's own files once the processes that hold them have ended | `bt_platform::deferred_removal::schedule(worker, &Removal, private_root, ready_within)` (0.4.7 T-UNINSTALL-UX; the readiness bound is the caller's since 0.4.10 plan row 14, the `--uninstall` door's `REMOVER_READY_WITHIN`) — starts the remover (§2.2) and returns; removes exactly the `Item`s it is handed, and `folder` only if empty; what the items are is `uninstall::program_plan`'s, derived from the running executable alone (the release manifest's members, the executable, the Explorer package, the install marker and `.folio-update` on Windows; the bundle on macOS; the executable elsewhere). A link at an item or bundle name, or below it in an owned tree, refuses the plan; ancestors above that name are canonicalized | `deferred_removal::tests` (a real remover over a temporary folder, waiting on a real child); `uninstall::tests` (the plan, the refusals, the end-to-end road, including a refused linked bundle and a planned bundle below a linked ancestor) |
| starting an elevated pane's host, and its pipe | `bt_platform::elevated_pipe` (T-ADMIN-2) — `ElevatedEndpoint::create` (one attempt's pipe: a 256-bit name tag and capability from `BCryptGenRandom`, the only instance, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, the protected DACL `D:P(A;;GRGW;;;<logon SID>)(A;;GRGW;;;BA)`, read and write only), `launch_elevated_host(&WorkerCtx, …)` (the one `ShellExecuteExW`), `ElevatedEndpoint::accept` (kernel client pid = the launch's pid, then the session model's `Hello` check) and `connect_to_parent` (identification-level open, kernel server pid = the line's parent pid, then the model's `Authenticate` check); every wait takes the attempt's one absolute deadline; `Unsupported` off Windows | `window_waits.tsv` `# effects` row `worker-door-body` / `WorkerCtx` for `shell_execute_runas`; the fake-peer tests in `elevated_pipe::tests` and the clean-VM row `elevated_pipe::tests::vm_row` |
| a worker's sleep | `bt_platform::wait::sleep_within(&WorkerCtx, Duration)` (U-28; thread-door note (j)13) — one `std::thread::sleep`, asked for with the worker's capability, so no window thread can call it | `window_waits.tsv` `# effects` row `worker-door-body` / `WorkerCtx`, no admission identity; `hang_watch::window_waits_tests` counts its body as a door, never as inventory |
| a one-shot PowerShell check and a pane's birth of the same packaged program, never at once | `bt_app::packaged_turns::PackagedTurns`, the process's `TURNS` (T-CHECK-NEVER-OVERLAPS-A-PACKAGED-BIRTH) — `check_turn(&WorkerCtx, package, edition)` held from a check's spawn until its output is collected (`shell_integration::check_powershell` → `run_powershell_probe`; a command-line verb's own process takes none), `birth_turn(&WorkerCtx, package)` held around `bt-pty`'s spawn on the `bt-pty-birth` worker (`packaged_turns::born_in_turn`, in `pty_door::bear`); births of one package run together and so do its checks, a birth and a check never, and a waiting birth goes first (a check asked meanwhile waits behind it); the package is `bt_platform::package_family_of` (an app execution alias's own data, or the installed package's own directory; `None` for a program in no package, which takes no turn, and off Windows); no clock of its own: a birth waits only for the checks that held the package when it came, each ended by its own `ProbePatience`, and says the wait once in `diagnostics.log`; a check's settlement is read (`ProbeChild::watch_its_settlement`: its job's members outside its tree, and the running processes of its package outside it) and said when not empty | `window_waits.tsv` `# effects` rows `worker-door-body` / `WorkerCtx` for the two turns; `packaged_turns_tests` |
| the runtime folder's listing (Unix) | `bt_platform::instance::sweep_stale_claims_in(&WorkerCtx, …)` (U-43) — one `std::fs::read_dir` of Folio's runtime folder, on the start's `folio-claim-sweep` worker; its per-file `sweep.guard` lock is exclusive and non-blocking, as the claim's shared lock is, so neither side adds an owner-thread wait and a contended claim answers `ClaimRefusal::Sweeping` | `window_waits.tsv` `# effects` row `worker-door-body` / `WorkerCtx`, arm `[unix]`; counted as a door, never as inventory |
| the recovered folder's listing | `bt_app::recovered::copies_in(&WorkerCtx, …)` (T-RECOVERED-FOLDER) — one `std::fs::read_dir` of the data directory's `recovered` folder, on the `bt-recovered` worker a start's first frame on the glass begins (`recovered::begin`, once per process, the data directory's writer only, held back in an update's trial); the worker reads `recovered-announced.json` through `file_reads` (`Lane::Settings`) and writes it through `install_txn::durable_write` before the window thread raises the toast | `window_waits.tsv` `# effects` row `worker-door-body` / `WorkerCtx`; counted as a door, never as inventory |
| observing the foreground program below a pane's shell | `bt_platform::foreground_program::foreground_program(&WorkerCtx, shell_pid)` (T-PANE-COLUMNS E8) — one Windows ToolHelp snapshot, narrowed to the shell's own descendants before any process is opened (an entry older than the parent it names is a reused pid, not a child), plus the pid set returned by the short-lived `folio.exe --console-members <shell-pid>` helper; chooses the deepest, then youngest descendant that shares the pane console, and a console host (`conhost`, `OpenConsole`) is never an answer or traversal node. A recursive macOS `proc_listchildpids` walk remains the youngest-leaf walk. It returns one canonical image or `Unknown`, stops at WSL/ssh boundaries, retains no process tree, and refuses unsupported targets by name. `bt-app::foreground_program::run(&WorkerCtx, …)` owns the request channel's blocking receive on the same worker | the door and helper's authority is their `&WorkerCtx` signature; `bt-app::foreground_program::run` and `bt_platform::wait::sleep_within` are the `window_waits.tsv` `# effects` rows `worker-door-body` / `WorkerCtx`, with no owner-thread admission identity; compile-fail authority, unsupported-target, fake-tree membership/order, console-host, and real child→named-grandchild pins; the application calls the platform door only on `bt-foreground-program-worker` |
| constructing a child process | `bt_platform::quiet_command_named` (and `quiet_command`) — absolute path resolved by `handoff::program_on_path`; machine probes execute through `spawn_probe`/`probe_output`, while deliberate hand-offs execute through `Command::spawn` and retain no guard | pinned as the only `Command` construction; helper-tree tests pin the contained probe road, and `a_real_update_handoff_is_not_probe_contained` crosses the product update hand-off |
| handing something to the operating system | `bt_platform::handoff` — the only `ShellExecuteW` and `NSWorkspace` sites in the workspace; the seven verbs are private to it and reached only through `ShellThread::hand_over`, and a `ShellThread` is entered only with the `WorkerCtx` the thread door lends (A1b), so a hand-off can happen only on a thread the door started | its own module, one function per verb; `compile_fail` doctests on `hand_over` name each verb by both spellings; `handoff_lane::no_handoff_runs_on_the_window_thread` |
| reaching the network | `bt_platform::http` — `https_get` (one `GET` into memory: the update check) and `https_download` (one `GET` streamed to a file under a ceiling, U-7), over the operating system's own stack (WinHTTP, `NSURLSession`), `https` only, no caller headers; the download's ceiling, temporary file, deadlines and stage vocabulary are `bt_platform::https_download`'s, shared by both real arms | `update_check_transport_tests` holds the three arms to one signature per door and one set of request types |
| starting a thread | `bt_platform::spawn_at_priority` / `spawn_at_priority_with_stack` (one definition, in `bt-platform`'s `admission`) — a `&'static` name and a priority band; the new thread is `Worker(name)` (§5.1) and its body is `FnOnce(&WorkerCtx) -> T`, lent the capability a worker-only door takes (0.4.6, A1b) | the source guard's assertion `every_thread_bt_app_and_bt_platform_start_comes_through_the_thread_door` (`hang_watch::window_waits_tests::every_door_is_where_the_registry_says`, since A1e; A1c wrote it) finds `std::thread` spawning named in `bt-app`'s and `bt-platform`'s product code only inside the door, and none in `bt-effects`'; `bt-platform`'s `admission` tests start their worker through it, and `bt-effects`' make theirs with `lend_worker`, the function it calls |
| waiting on the window thread (an owner-thread wait) | `bt_platform::admission::admitted` — a `WaitToken` for one door type of `admission::doors`, admitted only on the window thread and in that door's phases (§5.1) | the registry `window_waits.tsv`, held equal to the door types by `hang_watch::window_waits_tests`; every door's function takes its token by value (A1d), and `tests::every_owner_door_takes_its_own_token_by_value` checks each signature; the source guard (§5.1, A1e) holds every function that takes a token to one registry door and to running its effect inside its own call |
| creating a native window outside the framework | `bt_platform::SpareParent` / `spare_parent` — the spare web controller's never-shown `WS_POPUP` parent (ticket 60); dropped only on a pumping thread, left to process exit by an orderly stop. `bt_platform::tray::TrayIcon::put_up` — the notification-area icon's never-shown `WS_POPUP` host (0.4.10 plan row 87, part 87b), made and destroyed on the window thread, taken down at `App::finish` | the two `CreateWindowExW` in product code, pinned by `web_spare::spare_wiring_tests::the_spare_parent_and_the_tray_host_are_the_windows_product_code_creates` |
| taking a native window's messages away from the framework | `bt_platform::let_the_system_translate_touch` — the touch subclass that hands `WM_TOUCH` and the three `WM_POINTER*` to `DefWindowProc` | a message table pinned by test; called once per window, from the two `create_window` sites, through bt-app's one opening of the translated-touch road, `runtime::pointer::touch` (T-POINTER-CAPTURE cut 1), which also parks and spends the pan steps |

**Where the program's own files are** has one owner, `bt_platform::running_image`
(G-SWEEP-048): the loaded image's path (`GetModuleFileNameW`) with its links followed
(`GetFinalPathNameByHandleW`), resolved once; off Windows the started path. The ConPTY sidecar
lookup is told its folder (`bt_pty::use_sidecars_in`, named by `fn main` before the event loop and
by the elevated host before it serves; vendored `portable-pty` guesses none), and the
install-channel marker and the Explorer verb read the same answer.

**The folder check that left the window thread had no row.** `profiles::revived_cwd`'s `is_dir`
(#29 of the 0.4.7 ledger) is not a vocabulary entry, so neither the §5.3 registry nor the bare-site
inventory listed it; moving it to the birth worker (above, §5.1) changes no row and no count.

Two corollaries. **Each lane declares itself**: a new kind of read joins
`file_reads` with a named lane rather than reading bytes beside it. **The worker
produces the door's input with the door's own function**, never a second
derivation of it.

**What stays pending until A2e** (the note's revisions (c)1, (c)6, (i) and (j)).
The source guard of §5.1 fences the escapes around the doors; nothing yet
refuses a raw effect written outside one — **the invariant of budget note C-1 is
pending**. What A2a established (2026-09-26) is the debt, frozen: **the bare
sites** — every vocabulary effect in the product outside a registered door's
body, by crate, `cfg` arm, item and entry, one row each with its count (the
check's footer prints the total) — in
`docs/plans/window-thread-bare-sites.tsv`, held equal to the code by
`window_waits_tests::every_bare_site_is_a_row_and_every_row_a_site` and held to
shrinking against the merge base by `scripts/ci/check-window-waits.ps1`, which
compares totals per `(crate, effect entry)` — so a move or a rename passes and a
new family or a grown total is refused — and prints the total in its footer.
**A merge keeps both sides' removals** (A2s, 2026-10-17): every merge commit
since the merge base, and a merge still open, is held to
the smaller of its two parents — `merged ≤ min(parent₁, parent₂)` per
`(crate, entry)` and per row the base has, `≤ max` for a row it lacks (a rename
on one side) — so a merge that brings back a site one side removed is refused
even when the other side's own removals hide it in the totals.
Since T-GATES-047 there is no seed: a merge base without the inventory is an
error, not a baseline.
**The count is a reading of the source, not the compiler's** (note (j)12): a
method call counts when its receiver's type is written somewhere on its road,
so a receiver typed nowhere is not counted, and A2e's lint may find sites the
file never listed. What it cannot read is listed, not passed over (0.4.10 plan
row 19, 2026-11-13): a call of a vocabulary method's name and argument count on
a receiver it gives no type is a row of
`docs/plans/WINDOW-WAITS-UNREAD-RECEIVERS.tsv`, which grows only with a dated
reason. A `.poll(` is held further (0.4.10 plan row 11, 2026-11-13), since
`HangWatch` shares the name with `wgpu::Device::poll`: one whose receiver's
types hold neither `wgpu::Device` nor a first-party type with a `poll` of its
own (a closure parameter read as the method's receiver, a field of a generic
struct) is a row of that list too. A name a pattern binds out of a first-party
struct or enum takes the
type its member declares, never the whole value's (which had read such a
receiver wrong rather than not at all), `std::mem::replace`/`take` carry their
place's type, and every binding holds only over its own scope, so one arm's
`child` is not another's. Beside it: the registry's `# effects` section (§5.3), whose seven
kinds each have a closed rule (an owner door's or an interim door's body takes
its token; a worker's takes its context; a **shared operation**'s functions will
take `admission::Leg<'_, doors::D>`, but `shared-body` admits no row and
`# graphs` no line until T-LEG-AUTHORITY (0.4.9) gives a leg its authority;
`transport` admits no row until R4 proves a function runs only on
bt-pty's own threads; `drop-exception` names the closed `Drop` inventory or a
`# counted-only` row; `emergency` a `# emergency` row, the panic report's two
holders — both lists dated, and a row joins only with the ticket and the day of
the ruling that allowed it);
the two mints
fenced by reference (the source guard's assertion 2); the **configuration
fence** — five `clippy.toml` files, three of them shields, no `.clippy.toml`,
no `.cargo/config`, no `CLIPPY_CONF_DIR`, no flag lowering the lint, only the
workspace's and `bt-platform`'s lint tables naming it; the **exclusion forms**
at every Cargo target root (`#![cfg_attr(test, allow(clippy::disallowed_methods))]`
at product roots, `#![allow(clippy::disallowed_methods)]` at tests, examples,
build scripts and development binaries); and **the lint probe**,
`crates/bt-lint-probe`, whose **positive control**
(`scripts/ci/check-lint-probe.ps1`, on Windows and macOS) proves each vocabulary
entry assigned to a target is resolved and reported there. Still A2b–A2e's, and
not claimed here: **the lint on raw effects** (`disallowed_methods` denied in the
two lint tables, the vocabulary in the root `clippy.toml`, one `expect` per
`# effects` row); **the `file_writes` and `wait::*` doors**; **`file_reads`'
execution-level design**; and **the transport doors inside `bt-pty`**.

**D-2's state** (`docs/plans/structural-debt.md`). A1 (A1a–A1e), A3 and A4 have
landed: every owner-thread wait is a registry door admitted with its token,
every turn and every admitted call is accounted, and deferrable work yields to
the earliest window's deadline (§5.3). What A4 leaves of aggregate scheduling is
D-84. A2 is pending — its
survey counted 228 bare product sites on the Windows arms (the thread-door
note's revision (i)), and it lands in five tickets with the lint last. By the
owner's ruling of 2026-09-25 D-2 closes when A2 has landed.

Each door is held by a pin: `bt_app::file_reads_source_tests` reads
`file_reads_doors.txt` and fails the build when a product read appears in an
item the file does not admit. A row is a key — an item (`Type::method: .verb`)
or, for the rows still on MIGRATION-DEBT, a file and a function
(`trace.rs: create: .open`) — and the rows are a set with no occurrence counts,
so a second read inside an admitted item is not a new row; the lane each
counting adapter charges is checked separately. `quiet_command_named` is pinned as the only `Command`
construction; `handoff` holds the only `ShellExecuteW` and `NSWorkspace` sites.

**The known bypass, stated as a fact.** `docs/BT-ENVIRONMENT.md`'s file-read
self-report declares that **directory enumeration and metadata are excluded**
from the ledger's accounting. That is a statement about what the byte counters
measure. It is *not* a decision that directory enumeration needs no door — and
the consequence is that the files column's `bt_app::files::read_directory` has
no lane, no door and no guard, and nothing rules whether it should. Until that
is decided, the ledger's totals are not an account of what this process reads
from disk, and the next enumeration-shaped effect will land the same way.

**The thread door's bypass is repaid** (0.4.6, A1c). `folio-web-thumb` and the
five unnamed `std::thread::spawn` sites that skipped `spawn_at_priority` now
start through it, and so do `bt-platform`'s twelve. That covers `explorer_menu`'s
`begin_probe` and `run_request` in the window process, and
`remove_from_explorer_menu`, `cleanup_registrations` and
`attention_wire::payload_on_stdin` in door processes. **A door process's threads
owe the door** (the thread-door note's revision (b)5): their effects are
first-party effects every process must show. Each door process's main thread
waits for its thread as a worker, entered once through `enter_standalone_main`.
Each thread kept its band, so the ones RULES 53 does not except still stand at
`Normal` until its 0.4.7 ticket.

---

## 7. Cross-crate chains

A chain is a decision that no single module owns. **Adding a hop edits this
list**, and the ticket that moves a hop edits its row.

**Every table here is read by a guard** (T-CHAINS-72;
`crates/bt-source/tests/chains.rs`, `docs/ARCHITECTURE-GUARDS.md`
"Cross-crate chains"). A table has a `crate` and an `entry` column, its second
line is the separator, and it has rows. Every backticked span in a cell other
than `crate` is a code name that resolves to a product item — `item` at the
row's crate's root, `module::item` in the module it is declared in,
`Type::member` (a method, a field or a variant, its impl anywhere in the crate),
`module::Type::member`, and any of them after a package segment
(`bt_platform::…`), which names that package instead — or a thread name
(lowercase words joined by hyphens) that a string literal in first-party product
code spells. The `entry` cell names at least one. Anything else between
backticks — a macro-made door, a constant, a ticket, a gesture — is written
outside them; a span the guard cannot read is refused by row.

### 7.1 The printed path — recognition to hand-off

A bare absolute path a program printed in the terminal, made clickable.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| recognition | `bt-transcript` | `paths::detect_absolute_path_candidates`, `paths::may_read_unasked`; an agent's image placeholder ([Image #k]) through `paths::image_placeholder_ranges` against the pane's learned `paths::ImagePlaceholderTargets` (T-IMAGE-N) | `paths::PrintedPathCandidate` | the feed, synchronously |
| verdict | `bt-term` | `session::verify_path`, `DualPlaneSession::ask_about_reprinted_path` / `DualPlaneSession::re_ask_about_link_target`, the ledger `DualPlaneSession::path_verdicts`; beside it the table `DualPlaneSession::image_placeholders`, learned by `DualPlaneSession::learn_image_placeholders_from_fresh_rows` from OSC 8 labels | `session::PathVerdict` | asked on `bt-path-verify-worker` (bt-app's `bt_app::computation_lane::run_path_verify_worker`); the ledger and the table are per pane and bounded |
| projection | `bt-viewport` | `implicit_hyperlinks`, `mark_osc_8_dotted`, `ViewportFrame::hyperlink_at` | `bt_transcript::CellHyperlink`, `HyperlinkHit` | window thread, at frame build |
| activation | `bt-app` | `Runtime::activate_hyperlink`, `hyperlink_activation` → `reference_activation` (the one table; a previewed document's links read it too, through `runtime::preview::preview_link_activation`), `runtime::frame::verified_target_of` | `bt_platform::handoff::VerifiedTarget` | window thread, from `Runtime::mouse_input` |
| hand-off | `bt-platform` | `handoff::resolved_for_a_door`; `ShellThread::hand_over`, which runs the door's private verbs — on Windows `handoff::windows_handoff::open_local_path_verified`, a share on another machine under Ctrl through `handoff::windows_handoff::open_local_path` (no ledger — a share is never asked about), any other scheme through `handoff::windows_handoff::shell_execute`; their macOS twins in the macOS module beside it | the OS's acceptance or a `handoff::HandOffRefusal` | the OS hand-off lane (`bt_app::handoff_lane::HandoffLane`, thread `bt-os-handoff`), answered through `bt_app::AppEvent::HandoffAnswered` |

The chain **should remain layered** — five crates are not five excessive
dependencies. Its defect is the absence of one current contract covering
recognition, namespace, observation freshness, gesture policy, activation and
OS completion. That contract is `docs/RULES.md`'s printed-path row.

Three things the chain already rules and a ticket must not re-derive.
**Freshness is asymmetric** — a "yes" is never re-asked and expires only at the
command boundary, a "no" is re-asked whenever the program prints the name onto a
freshly changed row (a repaint is not a printing), and the press puts the
question again as its own re-check. **A path carries its namespace** — the pane
recognises paths in its own shell's namespace only, read from the profile's
directory-namespace and integration pair and never guessed from the text; a
remote `PathBuf` must not silently become a path on the viewing machine.
**The worker produces the door's input with the door's own function** —
`handoff::resolved_for_a_door` is the single answer, consumed by both
`bt-term::session::verify_path` and `computation_lane::run_path_verify_worker`, never re-derived.
`bt-transcript::paths::may_read_unasked` and `Runtime::activate_hyperlink` are
where the namespace boundary is visible.

### 7.2 The other chains — second pass, 2026-10-17

The first pass (2026-09-23) named six chains as prose lines. This pass is the
§7.1 form for each, read from the code on `origin/main` the day it was written
(T-CHAINS-72): the hops in the order the code runs them, the entry, what the hop
carries, the lane by its thread's name; then where the chain's one contract is
written, and the facts a ticket must not re-derive. "Window thread" is the
process's main thread, the one `bt_platform::admission::enter_window_thread`
marks and winit's loop turns; every `Runtime` method runs there.

#### 7.2.1 Attention marks

A pane asks for the reader; the request reaches the ledger, then the reader,
then a mark.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| escape sequence (weak tier) | `bt-term` | `inline_image::parse_request_attention` → `AdapterEvent::AttentionRequest` → `lifecycle::classify` → `DualPlaneSession::apply_attention_request` | `session::AttentionRequest`; the level `SessionStatus::attention_request` | window thread, inside the feed (`bt_app::Runtime::drain_pty`) |
| level to edge | `bt-app` | `runtime::attention::deliver_osc_attention` (from `Runtime::drain_pty`) and `runtime::attention::settle_attention` (from `Runtime::advance_strip_animation`), each through `bt_workbench::attention::AttentionLedger::weak_edge` | `AttentionDelivery` | window thread |
| the verb (folio attention, family and event) | `bt-app` | `cli::attention` → `attention_wire::run_verb` → `bt_platform::attention_pipe::send_line` | `cli::AttentionCall`, one line of JSON (`attention_wire::Message`) | the verb's own process, which builds no window |
| endpoint (strong tier) | `bt-platform` | `attention_pipe::AttentionPipe::start`; its listener hands each line to the closure it was given | one line of text | `folio-attention-endpoint` |
| park and wake | `bt-app` | `attention_wire::open` → `attention_wire::park` (a bounded inbox, the oldest line dropped) → `AppEvent::AttentionSpoke` | one line of text | parked on `folio-attention-endpoint`; the event wakes the window thread |
| take and deliver | `bt-app` | `FolioApp::user_event` → `attention_wire::take` → `attention_wire::Message::decode` → `resolve_attention`, which asks `bt_workbench::session::Registry::by_attention` for the line's child (a reserved child's line parked until its commit) → `deliver_attention`, which finds the pane showing that child | `attention_wire::Message`, `AttentionArrival` | window thread |
| ledger | `bt-workbench` | `attention::AttentionLedger::apply` | `attention::Event`, `attention::Reach`, `attention::Outcome` | window thread |
| reach and interruption | `bt-app` | `notify::desktop_reach` → `Runtime::raise_attention` → `notify::interruption` (a taskbar flash, or a desktop message through the notifications) | `notify::Interruption` | window thread |
| answer | `bt-app` | `Runtime::answer_attention` → `runtime::attention::answer_attention_in` (from typing, the IME, a paste, a click, the wheel); the look through `Runtime::mark_attention_seen` (from `Runtime::activate_tab`) | `UserInputKind`, `bt_workbench::attention::AnswerKind` | window thread |
| tab mark | `bt-app` | `TabState::mark_state` (from `Runtime::refresh_chrome_with_overlay`) → `seats::window_tab_strip`, `seats::rail_chrome` or `seats::focus_rail_chrome` (the tab strip, the rail, the focus rail) → `marks::status_dot_sprite` | `seats::TabMarkState` | window thread, at frame build |
| the pane that asks | `bt-app` | `Runtime::layout_peek_layer` (`ShellSession::session_facts` → `SessionFacts::claim`) → `peek_strip::push_mark_slot` → `marks::status_dot_sprite`; the palette's places row through `palette::place_row` | `peek_strip::PeekLeaf` | window thread, at the peek layer's and the palette's frame build |

Contract: `docs/RULES.md` §29 (attention), its reach also in §30. Facts a ticket
must not re-derive:

- **Two roads reach the ledger, not three.** The weak tier is a level the
  session holds (`SessionStatus::attention_request`), the strong tier a line on
  the endpoint; the `folio attention` verb is a client of the endpoint, writing
  through `send_line` from a process of its own, so nothing about it is a third
  ingress into the window process.
- **A level becomes an edge once.** Both readers of the level —
  `deliver_osc_attention` in the drain and `settle_attention` at the head of the strip's
  clock, on every turn — go through `AttentionLedger::weak_edge`, which remembers the last
  generation it saw, so the second reading of one level mints nothing.
- **Off the window thread, the endpoint only parks and wakes.** The listener
  thread pushes the line into `attention_wire`'s bounded inbox and sends
  `AppEvent::AttentionSpoke`; decoding, naming the pane by capability, the
  ledger, the reach and the interruption all run on the window thread.
- **The per-pane mark is drawn off the live pane.** The pane whose request makes
  a tab's claim is shown by the peek strip's dot (`peek_strip::push_mark_slot`,
  the tab mark's own `StatusClaim` dot computed per leaf) and the palette's
  places row; a live pane's head, body and border carry no attention mark, and
  `seats::pane_mark` is the pane's kind, not its attention.

#### 7.2.2 Resize

A new size reaches a pane's grid at once and its shell at the quiet boundary.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| ingress | `bt-app` | `FolioApp::window_event` → `FolioApp::on_window_event` → `Runtime::resized` or `Runtime::scale_factor_changed` → `Runtime::resize`; the other ingresses join at the next two rows: a divider drag (`Runtime::drive_divider_drag` → `Runtime::commit_seat_geometry`), a split (`Runtime::split_seat`), a pane zoom (`Runtime::toggle_pane_zoom`), a tab switch (`Runtime::activate_tab`), a pane's text size (`Runtime::step_pane_text_scale`) | the window's new physical size | window thread |
| solve | `bt-app` | `runtime::dpi::resize_worth_solving` (a minimised or empty rectangle solves nothing), `Runtime::resolve_seat_layout` → `runtime::panes::size_authority_for_rectangle`, `solve_seats` | `bt_layout::solve::SeatLayout` | window thread |
| per-leaf plan | `bt-app` | `Runtime::resize_leaves_to_layout` (refused while the DPI rectangle may not cut a grid) → `runtime::panes::leaf_resize_plan` → `ShellSession::grid_for` | `LeafResizeTarget` | window thread |
| schedule | `bt-app` | `ShellSession::propose_size` (the focused leaf last, through `Runtime::schedule_grid_change`) → `plan_grid_change` → `coalesce_pty_resize_on_grid_change` → `coalesce_pty_resize` | `PendingPtyResize`, the newest grid with the quiet deadline | window thread |
| reflow | `bt-term` | `DualPlaneSession::resize_at` → `lifecycle::plan_resize` → `TerminalAdapter::resize` | `lifecycle::ResizePlan` | window thread: in the same turn for a shown pane, at the release for a hidden one |
| release | `bt-app` | `Runtime::turn` → `Runtime::flush_pending_pty_resize` → `ShellSession::release_due_size` → `service_pending_pty_resize` (`take_due_pty_resize`, `pty_resize_wake_deadline`) | `PendingPtyResize` | window thread, once per turn, after every other task that can change a session |
| commit | `bt-app` | `commit_leaf_resize` → `pty_size` → `pty_door::resize`, then `bt_term::DualPlaneSession::mark_pty_resize_requested_at` (or, with nothing to tell, `bt_term::DualPlaneSession::mark_resize_settled_unchanged_at`); `replace_psreadline_resize_reanchor_debt` | `bt_pty::PtySize` | window thread, admitted as the PtyResize door (§5.3 row 12) |
| pseudoconsole | `bt-pty` | `PtySession::resize` | `PtySize` | window thread, synchronous: the ResizePseudoConsole round trip into conhost |
| close | `bt-app` | `Runtime::finish_resize_if_quiescent` → `bt_term::DualPlaneSession::finish_resize_if_quiescent`; an owed PSReadLine repair through `runtime::dpi::take_psreadline_resize_reanchor_input` → `runtime::terminal::write_pty_input` | the repair's bytes | window thread, a later turn (it runs before the release in `Runtime::turn`) |
| a birth's missed size | `bt-app` | `Runtime::land_births` → `Runtime::land_own_shell` (or, for a restart's successor, `Runtime::land_restart` → `runtime::panes::land_successor`) → `runtime::panes::land_shell_birth` → `ShellSession::apply_owed_resize` → `pty_door::resize`; a silent birth death's last-resort shell through `Runtime::land_birth_death_fallback` → `runtime::tabs::land_birth_death_fallback` → `runtime::tabs::land_birth_death_fallback_shell` → `ShellSession::apply_owed_resize` | `bt_pty::PtySize` | window thread, when the `bt-pty-birth` worker's shell lands |

The free functions and the two methods that sequence it, in call order:
`resize_worth_solving`, `size_authority_for_rectangle`, `solve_seats`,
`leaf_resize_plan`, `ShellSession::propose_size`, `plan_grid_change`,
`coalesce_pty_resize_on_grid_change`, `coalesce_pty_resize`,
`ShellSession::release_due_size`, `service_pending_pty_resize`, `take_due_pty_resize`,
`pty_resize_wake_deadline`, `commit_leaf_resize`, `pty_size`,
`replace_psreadline_resize_reanchor_debt`,
`take_psreadline_resize_reanchor_input`, and at a birth's landing `land_shell_birth`,
`land_birth_death_fallback_shell` and `ShellSession::apply_owed_resize`. All are in `main.rs`
except `resize_worth_solving` and `take_psreadline_resize_reanchor_input`, which K2
batch 3 (T-SPLIT-2B) moved into `runtime/dpi.rs` beside their callers, and the three landing
functions, which K2 batch 25 moved beside theirs: `land_shell_birth` into `runtime/panes.rs`,
`land_birth_death_fallback_shell` into `runtime/tabs.rs`; the session's own methods
(`ShellSession::release_due_size`, `ShellSession::apply_owed_resize`, the stages) are the session
façade's, in `session_domain.rs` since A15. The `Runtime` methods around them (`resize`,
`resolve_seat_layout`, `resize_leaves_to_layout`, `flush_pending_pty_resize`,
`finish_resize_if_quiescent`) are in `runtime/dpi.rs`, `runtime/panes.rs` and
`runtime/diagnostics.rs`.

Contract: `docs/RULES.md` §2, *The order a resize runs in* (T-CHAINS-72) — the
ordering `flush_pending_pty_resize` represents, written there as rules. Facts a
ticket must not re-derive are that section's four sentences: the solve comes
before the carry; the grid moves in the gesture's turn and the shell hears once
per quiet window; at the release the actor reflows, then the input-region phase
is sampled, then ConPTY is told, then the epoch is closed; and a queued release
always carries the last grid solved.

#### 7.2.3 Paste

A paste gesture becomes bytes on the pane's writer thread.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| the gestures | `bt-app` | `Runtime::paste_from_clipboard` (the keyboard's paste chord, from `Runtime::keyboard_input`), `Runtime::paste_from_clipboard_into` (the terminal's menu and the Edit menu), `Runtime::paste_paths_into` (a drop, a dragged path, a saved clipboard picture) | `PasteTarget` | window thread |
| the clipboard read | `bt-app` | `Runtime::paste_from_clipboard_into` → the seam's clipboard door → `bt_platform::windows_clipboard::clipboard_payload` (macOS: `bt_platform::macos_clipboard_payload::clipboard_payload`) → `Runtime::apply_clipboard_payload` (the target re-checked through `Runtime::live_paste_target`) | `bt_platform::clipboard::ClipboardPayload` | window thread, **synchronous**, under `hang_watch::Station::ClipboardRead` (§5.3 row 26) |
| prepare | `bt-app` | `runtime::clipboard::prepare_clipboard_paste` (paths through `shell_literal::paths_text`) | `PreparedClipboardPaste` | window thread |
| convergence | `bt-app` | `Runtime::deliver_paste` → `runtime::clipboard::stage_paste` → `runtime::clipboard::paste_road` (send, the PowerShell input line, or held behind the multi-line card until `Runtime::answer_paste_card`) | `StagedPaste`, `PendingPaste` | window thread |
| spend | `bt-app` | `Runtime::send_paste` → `runtime::clipboard::paste_body` → `runtime::clipboard::paste_text` (or `runtime::clipboard::paste_spelled` for the input line) → `input::paste_bytes` (bracketed when the pane set mode 2004) | the paste's bytes | window thread |
| offer | `bt-app` | `runtime::clipboard::offer_pty_input` (a pane in birth holds the bytes instead) | `PtyInput` | window thread |
| the ring | `bt-pty` | `PtySession::write_with_reason` → `InputRing::try_push` | the paste's bytes, one write | window thread, one lock |
| the write | `bt-pty` | `pump_pty_input` | the paste's bytes | the pane's writer thread (unnamed, bt-pty's own spawn; outside the thread door, §5.1) |

Contract: `docs/RULES.md` §9 and `Runtime::deliver_paste`'s doc comment. Facts a
ticket must not re-derive:

- **Two roads converge at `deliver_paste`, and the question is asked there
  once.** A paste whose text the clipboard holds (`apply_clipboard_payload`) and
  a paste whose paths are in hand (`paste_paths_into`) both arrive at
  `Runtime::deliver_paste`, which asks `stage_paste` — and through it
  `paste_road` — exactly once per paste, after the address is known to be live
  and before a byte is written.
- **The clipboard is read on the window thread today**, inside
  `Station::ClipboardRead`, with the open's retries (five `OpenClipboard`
  attempts, sleeps of 5, 10, 20 and 40 ms on Windows); S-7
  (`T-CLIPBOARD-LANE`) moves that read onto a clipboard lane, and that ticket
  edits this chain's read row.
- **The window thread never writes to the shell.** It pushes one write into the
  pane's input ring in the time of one lock (`InputRing::try_push`); the pane's
  own writer thread drains the ring into the pseudoconsole, so a shell that does
  not read cannot stall the window.

#### 7.2.4 Preview

A file shown in a preview pane: its load, its watch, its formulas, its save.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| open | `bt-app` | `Runtime::open_preview_file` → `Runtime::open_preview_file_on` → `Runtime::open_preview_source_on` → `Runtime::land_preview_source_on` → `preview::PreviewPool::open_held` → `preview::PreviewBuffer::claim_head_read` | `preview::PreviewWant` with its `preview::PreviewBase` | window thread |
| ask | `bt-app` | `preview::PreviewWorker::request` | `preview::PreviewRequest` | window thread, a channel send |
| read | `bt-app` | `preview::run_preview_worker` (the newest request per target) → `preview::read_head`, `preview::read_whole` or `preview::read_to_compare`, through the file-read door on lane Preview | `preview::PreviewResponse` with its `preview::PreviewAnswer`; wakes with `AppEvent::PreviewReady` | `bt-preview-worker` |
| land | `bt-app` | `FolioApp::user_event` → `FolioApp::drain_preview_answers` (the application drains the worker's channel once) → `Runtime::apply_preview_results` (each window takes the answers addressed to it, `runtime::math::answers_for`) → `preview::PreviewBuffer::land_read` → `preview::PreviewBuffer::accept` | `preview::PreviewBase` | window thread |
| watch | `bt-app` | `Runtime::turn` → `Runtime::advance_preview_watch` → `preview_watch::PreviewWatch::sync` and `preview_watch::PreviewWatch::due`; the kernel's news through `preview_watch::listener` and `AppEvent::PreviewFileChanged` (a wake only); folders no kernel hears through `Runtime::ask_the_unwatched_preview_files` | `preview_watch::FileNews` | the ear is opened by `watch-steward`, the listener runs on `bt-dir-watch`, the clock on the window thread |
| refresh | `bt-app` | `Runtime::refresh_preview_file` → `preview::PreviewBuffer::note_disk_moved` → `Runtime::request_stale_previews` → `preview::PreviewBuffer::claim_head_read` (a comparison read) → back through the read row; landed by `preview::PreviewBuffer::land_comparison` | `preview::DiskVerdict` | window thread, then `bt-preview-worker` |
| formulas | `bt-app` | `Runtime::resolve_document_math` → `Runtime::request_preview_math` → `computation_lane::ComputationLane::decorate` → `computation_lane::run_decoration_worker` (`MathWorkerRequest::PreviewMath`) → `AppEvent::MathReady` → `FolioApp::drain_math_answers` → `Runtime::apply_math_results` → `PreviewMathCache::land` | `PreviewMathKey`, `DecorationWorkerCompletion::PreviewMath` | asked and landed on the window thread, rendered on `bt-math-worker` (the computation lane's decoration share) |
| save | `bt-app` | `Runtime::save_preview_on` → `preview::PreviewBuffer::request_save` → `preview::PreviewSaves::submit` → `persist::StorageLane::send_document` → `document_request::serve_document` → `AppEvent::DocumentsAnswered` → `FolioApp::answer_storage` → `App::storage_answers` → `App::preview_save_answers_below` → `preview::PreviewSaves::answered` → `Runtime::hear_preview_saves` → `preview::PreviewPool::hear_save` → `preview::PreviewBuffer::hear_save` | `document_request::DocumentJob`, `document_request::DocumentAnswer`, `preview::SaveAnswer` | asked and heard on the window thread, written on `session-writer` (§5.1) |
| the quit's and the stop's saves | `bt-app` | `FolioApp::settle_quit` → `Runtime::hand_over_every_save` → `preview::PreviewPool::save_for_a_shut`, waited for across turns by `FolioApp::settle_the_quits_saves`; `FolioApp::stop_every_window` → `Runtime::keep_unsaved_edits` (the same hand-over, the pools held in `preview::StopKeeps`) → `App::finish` → `App::keep_what_the_stop_did_not_save` → `preview::PreviewPool::kept_after_the_stop` | `preview::AtTheClose` (the quit); `preview::Kept` (the stop) | a document request on the storage worker, the press's own (S-6c, T-QUIT-AND-STOP-SAVES); the stop's copies of what did not land on the window thread after the worker's end (§5.3 row 20b) |

Contract: `docs/RULES.md` §18 (what a preview shows), §19 (the buffer and its
save) and §56 (the load, the watch and the formulas, T-CHAINS-72). Facts a
ticket must not re-derive:

- **A read is answered against the body it was issued for.** The base
  (`PreviewBase`: the buffer's incarnation and revision) is minted only by
  `PreviewBuffer::claim_head_read`, every request to the worker goes through it,
  and `land_read` refuses an answer whose base the buffer has moved past.
- **A watch event is a question, never a load.** The kernel's news only wakes;
  the window's clock asks the file's stamp after a quiet window, and a moved
  file under a clean body is read to compare — a file that still holds the
  body's bytes keeps the body and its history.
- **A formula's answer belongs to the window's cache, keyed by its content.**
  `PreviewMathKey` is content, mode, size and ink and nothing else, so an answer
  lands under its own key whatever pane asked, and a late one cannot clobber a
  newer body.
- **The application drains each worker's channel once**, and each window takes
  only the answers addressed to it (`answers_for`); no window calls `try_recv`
  on a shared queue.

#### 7.2.5 Web pane

A page in a pane: the host, the engine's events, the wake, the outcomes.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| open | `bt-app` | `Runtime::open_web_page` → `Runtime::open_web_page_with` → `Runtime::open_web_page_on` (a parked spare first, through `Runtime::adopt_spare_web_page`) → `webhost::WebSeat::open` | the address, and the wake that sends `AppEvent::WebPageSpoke` | window thread |
| host | `bt-platform` | `WebHost::new`; the engine asked through `WebHost::request_environment` and `WebHost::request_controller` (from `bt_app::webhost::WebSeat::start_environment` and `bt_app::webhost::WebSeat::step`, admitted through the window-thread doors WebEnvironment and WebController); the handlers attached by `WebHost::attach_events` | `webview::WebEvent` | window thread |
| engine callback | `bt-platform` | an answer the engine needs before the callback returns is given inside it, from the gates the caller handed `WebHost::new` or a fixed answer (on Windows NavigationStarting, FrameNavigationStarting, WebResourceRequested, ScriptDialogOpening, NewWindowRequested, DownloadStarting, PermissionRequested, LaunchingExternalUriScheme, AcceleratorKeyPressed and MoveFocusRequested; on macOS the two navigation-policy decisions, the authentication challenge, the new-view request, the three JavaScript panels and the two permission requests; the list RULES §49 keeps, closed as of 2026-10-17); every event that is queued ends in `Shared::push`, which queues it and calls the wake, or — a controller's page events — in `PageEvents::queue_page_event`, which does the same stamped with the host's epoch and drops what a closed controller says (T-05-BROWSER-PROFILES) | `webview::WebEvent` | **window thread**: WebView2 calls back on the thread that created its environment, inside the message pump winit turns; WKWebView's delegates are main-thread only |
| wake | `bt-app` | the wake closure built in `Runtime::open_web_page_on` (and in `Runtime::make_spare_web_controller`) → `window_seam::LoopProxy::send_event` → `AppEvent::WebPageSpoke` | nothing; the event is a turn of the loop | window thread |
| drive | `bt-app` | `FolioApp::user_event` → `FolioApp::for_every_window_engines_included` → `Runtime::drive_web_page` → `webhost::WebSeat::drive` (`bt_platform::WebHost::drain`, then `WebSeat::digest` per event) | `webhost::WebOutcome` | window thread |
| apply | `bt-app` | `Runtime::apply_web_outcomes` | `webhost::WebOutcome` | window thread |
| page pictures | `bt-app` | `webhost::WebSeat::capture_page` → `WebOutcome::Captured` in `Runtime::apply_web_outcomes` → `Runtime::page_shrinker` → `web_thumb::PageShrinker::send` → (shrunk) → `AppEvent::WebPageSpoke` → `Runtime::collect_page_pictures` → `web_thumb::PageShrinker::collect` | `web_thumb::ShrinkJob`, `web_thumb::ShrunkPicture` | shrunk on `folio-web-thumb`, collected on the window thread |
| to the browser | `bt-app` | `Runtime::hand_url_to_the_browser` → `runtime::web::browser_ask` → `Runtime::hand_off` → `handoff_lane::HandoffLane::submit` → `handoff_lane::run_handoff_lane` | `handoff_lane::Ask` | asked on the window thread, handed over on `bt-os-handoff`, answered through `AppEvent::HandoffAnswered` |

Contract: `docs/RULES.md` §49, *The host's thread and its wake* (T-CHAINS-72;
the row's other entries are still unfolded). Facts a ticket must not re-derive:

- **The engine calls back on the window thread.** WebView2 delivers every
  callback on the thread that created its environment, which is the window
  thread and its message pump (`bt-platform`'s `webview` module header; the
  environment and the controller are asked only through window-thread doors);
  WKWebView's delegates are main-thread only. Nothing about a callback is
  cross-thread, so the queue is a `RefCell` queue on the host, not a channel.
- **A callback decides only what cannot wait, and queues everything else.**
  `SetCancel`, `SetResponse`, `SetState`, `SetHandled` and WebKit's decision and
  completion handlers cannot be settled later, so a navigation is let through,
  cancelled or rewritten, a refused subresource is answered 403, a page's dialog is
  dismissed, a new window is claimed, a download cancelled, a permission denied, an
  authentication challenge answered and an owned chord taken back inside the
  callback, from the gates the caller gave the host or a fixed answer. RULES §49
  lists each callback, and the list is closed as of 2026-10-17: every Windows `add_`
  registration and every macOS delegate method was read. What the event means for
  the pane — a notice, a new pane, a hand-off — is decided on the next turn by
  `WebSeat::drive`; every queued event goes through `Shared::push` and the wake, a
  controller's page events through `PageEvents::queue_page_event`, whose epoch drops what a
  closed controller still says.
- **One event wakes every engine in every window.** `WebPageSpoke` carries
  nothing: its arm drives every window's seats, a closing window's included, and
  the page shrinker wakes with the same event.

#### 7.2.6 Settings

A press on a Settings row, in force in memory at once and on disk by receipt;
and a file changed by hand, read back.

| hop | crate | entry | carries | lane |
|---|---|---|---|---|
| press | `bt-app` | `Runtime::mouse_input` → `Runtime::settings_mouse_input` → `settings::hit` → `settings::SettingsPanel::press_verb` | `settings::SettingsTarget`, `settings::SettingsKeyVerdict` | window thread |
| decode and apply | `bt-app` | `Runtime::apply_settings_choice` → `Runtime::apply_settings_choice_announcing` → the row's decoder (for the theme `settings::theme_requested`) → the row's door (for the theme `Runtime::apply_theme_mode`) | the row's value | window thread |
| store | `bt-app` | `persist::SettingsStore::store` → `document_request::DocumentState::store` → `document_request::DocumentState::send_owed` → `persist::StorageLane::send_document` | `document_request::DocumentJob` (conditional on the revision's bytes) | window thread |
| write | `bt-app` | `document_request::serve_document`; then `persist::wake_documents` → `AppEvent::DocumentsAnswered` | `document_request::DocumentAnswer` | `session-writer` |
| receipt | `bt-app` | `FolioApp::take_document_answers` → `FolioApp::answer_storage` → `App::storage_answers` → `persist::SettingsStore::answered` → `document_request::DocumentState::answered`; then `App::hear_storage_answer` → `persist::SettingsStore::hear` → `document_request::DocumentState::hear` → `document_request::DocumentState::on_document` | `document_request::DocumentAnswer` | window thread |
| open | `bt-app` | `persist::SettingsStore::open` → `persist::SettingsStore::read_at` | `persist::Revision` | window thread, at the window process's start |
| watch | `bt-app` | `storage_watch::StorageWatch::arm`; `storage_watch::listener` → `AppEvent::StorageChanged` (a wake only); `Runtime::turn` → `Runtime::advance_storage_watch` → `storage_watch::StorageWatch::advance` | `storage_watch::Document` | the ear opened by `watch-steward`, the listener on `bt-dir-watch`, the clock on the window thread |
| re-read | `bt-app` | `persist::SettingsStore::ask_reread` → `document_request::DocumentState::ask_read` → `persist::StorageLane::send_read` → `document_request::serve_read` → `document_request::DocumentState::on_read` | `document_request::ReadJob` | asked on the window thread, read on `session-writer` |
| merge | `bt-app` | `Runtime::merge_documents` → `persist::SettingsStore::begin_merge` → each changed value through its row's door → `persist::SettingsStore::end_merge` | the file's fields | window thread |

Contract: `docs/RULES.md` §33 (the three configuration entrances: the settings
file and the one reload discipline), which now holds the hand-over rule that was
only in `SettingsStore`'s doc comment. §31 (settings and migrations) is the
schema and its migrations, not this chain, and stays unfolded. Facts a ticket
must not re-derive:

- **A press is in force at the press and on disk by receipt.** The row's door
  changes memory and hands the document to the storage worker at once — no
  debounce — and only an answer the worker served moves the store's revision
  (a landed write, or a displaced one kept for the merge), never the press; one
  write is in flight per document and the newest change waits in `desired`.
- **Every write is conditional on the revision's bytes**, so a file changed by
  hand is never overwritten by a press made before Folio read it.
- **A re-read compares bytes, never documents.** `settings.json`,
  `keybindings.json`, `profiles.json` and the pins are re-read when the watcher
  names them; bytes equal to the revision or to a write in flight are Folio's
  own, and anything else is merged field by field through each row's own door.

---

## 8. Asking and telling

**The rule: a message kind × urgency × modality decides the surface, from one
table. A new surface adds a row to that table before it adds a module.**

**The table itself is to be ruled before 0.5, by the project owner**, who rules
UI. What follows is the inventory it will be ruled over, not a proposal.

Fifteen surface types are in the tree before menus and inline fields, eighteen
to twenty-one with them: `toast.rs`, `notify.rs`, `notice.rs`,
`restore::RestorePrompt`, `restore::DirtyGate`, `restore::InviteTarget`,
`quit.rs`, `first_run.rs`, `keyhint.rs`, `cardhint.rs`, `tooltip.rs`,
`file_peek.rs`, `peek_strip.rs`, `search.rs`, `palette.rs`, `websheet.rs`,
`update.rs`'s dot, `cmdrail.rs`, the settings modal, the menu family, and the
inline prompts of `text_field.rs`. Five of them landed in one month.

Two facts the table must start from:

- **There is already a notification policy and it is preserved.**
  `bt-app::notify::desktop_reach` and `notify::interruption`, backed by
  `bt_workbench::attention::AttentionLedger`, decide whether a desktop interruption is
  allowed. **Attention state is distinct from notification delivery, and seeing
  a request is distinct from answering it.** What is missing is the broader
  allocation rule for durable questions, operation results and persistent pane
  state — not a reason to combine every visual surface into one widget.
- **Today the mutual priority of these surfaces exists only as rung order**
  inside `Runtime::keyboard_input` and `Runtime::mouse_input`. The rung order is
  the de-facto specification and nobody wrote it down. Each new feature adds a
  rung.

The enforcement shape, once the table is ruled, is the one
`scripts/check-shortcuts-table.ps1` already uses for the chord table: a
generator plus a diff gate.

---

## 9. Configuration entrances

Three today, each individually documented and with no cross-reference between
them, and a fourth, the tool face, designed for 0.5.0 (its row is the table's last). **A configuration fact declares which entrance it uses.** They are
different kinds of input, and a universal "CLI beats environment beats file"
ladder would be wrong.

| entrance | audience | carries | persists | reload discipline |
|---|---|---|---|---|
| `settings.json`, `profiles.json`, `keybindings.json`, `pins` — `bt-app::persist::SettingsStore`, `SettingsV1`, `SETTINGS_MIGRATIONS`, `ProfilesStore`, `PinsStore` | the person using Folio | durable preferences | yes, with forward-only migrations | **one discipline for all four** (design note `settings-reread-2026-10-11.md`; owner ruling Q3, 2026-10-11): the named storage watch stamps a document, `advance_storage_watch` asks the storage worker to re-read it behind the folder's one quiet window, its bytes are compared with the store's revision, every write is conditional on that revision, and a file that changed is merged three ways against it. `settings.json` merges field by field (`settings_merge`) and each value the file gave goes through its row's own apply function; `keybindings.json` merges by action, then by chord (`keybindings_merge`), and the one shortcut table is rebuilt from this build's defaults and the merged departures by the two-pass reader; `profiles.json` merges by row in force, by field and by a total order (`profiles_merge`), reading each side as the installer does, and its merged table is installed after the fold (the installer, which follows the editor by its id and re-points no pane); the pins merge by identity and by key (`pins_merge`), the menus derived from them after (`table_merge`) |
| CLI flags — `bt-app::cli::parse`, `CliRequest` | whoever launches this run, including Explorer and another Folio | per-launch placement and the six doors of §2.1 | no | none; consumed once |
| `BT_*` environment variables — `docs/BT-ENVIRONMENT.md` | someone diagnosing this build | diagnostics only | no | read where used |
| the tool face (0.5.0) — `folio <verb>` from a pane's shell and `folio mcp`, which an agent starts from Folio's entry in its configuration; both adapters of one domain API (plan rows T1, MC1) | an agent, or a script, running in a Folio pane and presenting that pane's tool credential (T2) | domain queries and commands, each answered against current state; **never a preference**, and never a flag that changes how Folio runs | **nothing from a call's own input.** What the tool face leads to is recorded only by the person's own answer: an *Always allow* in `grants.json` (C5), Folio's entry in each agent's own configuration file (T6, from Settings ▸ Agents or a card), and the connectors' accounts and hosted servers (MC2); an *Allow* for one call or one run is held in memory and ends with it | none: every call is answered against the state at that call, so a revoke or a removed entry holds from the next call Folio admits |

**The export is not a fourth entrance.** `Settings > About > Export…` writes
`settings.json`, `profiles.json`, `keybindings.json` and the reader's scheme files
as one JSON document (`bt_persist::export`, `folio_export` version 1), and
`Import…` hands each part to the door that document takes when it is edited by
hand — `bt_app::settings_bundle` names the doors, `Runtime::import_settings_from`
walks them: schemes through `parse_scheme` into the folder, profiles through
`take_profile_table`, shortcuts through `Shortcuts::apply_overrides`, and settings
through the file's own migrations and then each row's own apply function, which a
re-read also uses: the storage pass's merge of a hand-edited `settings.json` walks
the same doors (`Runtime::merge_documents`).

The `BT_*` catalogue is held complete by `bt_app::diagnostics::bt_environment_doc_tests`,
which scans every non-binary, non-integration-test `.rs` file under `crates/`
and `vendor/` for `BT_` literals and fails if the document and the scan disagree
in either direction. Two conventions apply to all of them: **set-but-empty is
off**, and **a name containing `TRACE` keeps the console**.

**The rule for a fourth entrance.** 0.5's outward interface (CLI and MCP
adapters) is a fourth entrance. It declares, in this table, its audience, what
it may carry, whether it persists, and its reload discipline — before it accepts
its first flag. An outward interface that accumulates flags by accretion will
drift from the in-app settings: the four hand-editable documents drifted into two
reload disciplines, and bringing them back under the one in this table took a
design note and its tickets (`settings-reread-2026-10-11.md`).

**The fourth row** (2026-12-03; plan row A6, ledger row D-9). It is the tool
face's design note's draft (TF §5, the coordinator's records), changed in one
cell: TF §5 said grants live in memory, after its Q3 ("no persistent grants");
the grant door's *Always allow* (C5; the owner's rulings of 2026-11-03 and
2026-11-30, Q35) records an answer in `grants.json` until it is revoked, so the
row says what is recorded and by whom. A call still persists nothing of its
own: the agent asks, and only the person's answer, on a card or in Settings ▸
Agents, writes a record. `grants.json` and the connectors' records are
therefore Folio's records, not a fifth entrance: nobody edits them by hand, and
no flag or variable sets them. Settings ▸ Agents' own switches (the master
switch *Signed-in profiles are always allowed*, which hosted servers the person
trusts) are the person's preferences, so they take the first row's reload
discipline wherever V9b stores them, and the tool face never sets them. The
variables a pane carries for the tool face (`FOLIO_TOOL_CAP`,
`FOLIO_TOOL_PIPE`) are the credential and the address the pane was given, read
by `folio` itself, not a configuration a person sets; they are not `BT_*`
diagnostics either.

**The preference "allow external programs to control Folio" is not in
0.5.0.** TF §5 named it as the tool face's one related preference, a
`settings.json` row. 0.5.0 does not add it, for three reasons. Registration is
per agent and removable (V9b), so the agents the person has not given Folio's
entry have no MCP route to Folio at all. What a registered agent can reach
beyond its own tab is asked on a card and listed under *Authorised* with
Revoke (C5), so a global switch would be a third way to say what those two
already say. And its words promise a boundary Folio does not keep: the
credential is a bearer, and any program of the same user running in a Folio
pane reaches the tool face as that pane does (the MCP note §2, §5), so "allow
external programs" would read as a barrier it is not (WB §6). What it would
still add is one switch that stops the `folio <verb>` calls of every pane at
once; if the owner wants that, it is a `settings.json` row with the first
row's discipline, read by the tool endpoint at each call and named for what it
does ("Agents can use Folio's tools"), not for a barrier.

---

## 10. Diagnostics as events

There is shared plumbing and no event model: `bt-app::trace::TraceFile`, the
bounded `trace_sink::Queue` with its counted drops,
`bt-app::diagnostics::Channel` and `diagnostics::note`, and
`bt-app::hang_watch::Heartbeat`. `trace.rs`'s own doc says it plainly — nothing
in it knows what it is tracing. Around that plumbing are 22 distinct `BT_*TRACE*`
names, roughly 380 `eprintln!` sites across 14 crates, and five destinations
(console, `diagnostics.log`, hang reports, the panic log, stderr).

**The ruled shape.** A diagnostic is an event with a **domain**, a **station**,
a **severity** and a **payload**, plus the operation vocabulary the lanes need:
**identity, owner, phase, outcome and loss**. `BT_*` variables **select
domains**; they do not invent formats. Destinations stay as they are — the
channel split (a synchronous answer goes to the console, a resident diagnostic
goes to the log) is a rule in force and is not being replaced.

Two things this is not. It is not one file replacing every diagnostic channel:
the destinations and their delivery semantics are already correctly separated.
And it is not a rename of `hang_watch::Station`, whose 195 variants are today
the only map of the window thread that exists anywhere in the tree — that enum
is a description of what was **measured**, not of what is **allowed**, and this
file is where what is allowed now lives.

Two resident lifecycle events have stable one-line payloads. A pane's shell exit is
`Folio: pane <seat> shell exited code=<n|none> after <ms> ms (<program basename>, tab <id>, <retired pane|tab kept|tab retired|birth death: fell back to <program>|birth death: pane kept|ended by the system: pane kept>) shutting_down=<0|1>`; the program is its basename only, the elapsed time begins at the PTY birth, and `shutting_down` (Windows only, last so that the line's start reads as before; absent elsewhere) is `GetSystemMetrics(SM_SHUTTINGDOWN)` read when the reaper judged the exit (plan row 199). A run's last ordinary window is
`Folio: last window closed — <why>`, where the closed cause is the shell-exit sweep, the person's close, an ordinary quit, the launch wire's quit, an update restart, or a controlled failure. Both complete payloads are reduced to one physical line. A controlled failure reduces each drive-rooted or POSIX-rooted absolute path in its error to the final component and caps that error at 240 characters. Both events go through `diagnostics::note` from the window thread; neither adds a wait or a lane.

`AppEvent` has thirty-one wake variants and `AppEvent::station` maps each to a
`hang_watch::Station`. **A new off-thread answer shares an existing lane unless
this file records why it cannot.** Recorded: `InstallChannelRead` (U-3) cannot
share `UpdateChecked` or any other member of the Chrome family, because every
one of their handlers rebuilds every window's chrome and this answer has one
reader, the first-run poll on the next turn's clock run; its handler does
nothing and it is charged to `Woken`, like `LaunchAsked`. Recorded:
`TrialWritesReleased` (U-13, sent once by an update trial's watch when it reads
`Committed`) cannot share a lane either: its handler is the one that writes —
the documents, the marks' migration, Folio's PSReadLine module and the
registrations a trial held back (`App::release_trial_writes`) — so it is charged
to a station of its own, `Station::TrialWritesReleased` (`STATION_COUNT` 220),
where a slow write is named. Recorded: the update job's two (U-18).
`UpdateJobOffer` cannot share `UpdateChecked` — the check sends that only on an
answer and its handler rebuilds every window's chrome, while the job must hear
every settling of the check and the channel's arrival too — nor
`InstallChannelRead`, whose handler does nothing; its handler decides
(`FolioApp::consider_update_offer`). `UpdateJobProgress` carries a driver's
reports, which no other lane applies (`update_job::Job::drain_progress`). Each is
charged to a station of its own, `Station::UpdateJobOffer` and
`Station::UpdateJobProgress` (`STATION_COUNT` 222).

**The window thread's budget lines** (0.4.6 A3; §5.3). Written to
`diagnostics.log` by the watchdog, never by the window thread; durations in
whole microseconds (nanoseconds until printed); `suppressed` is the turns that
crossed the same trigger since its last line and wrote none (at most one line
per trigger per second), `refused` the process's admission refusals and `lost`
the budget lines the ring refused since the line before, all three on every
line:

```text
Folio budget: turn=<n> wall us=<µs> frame_us=<µs> waits_us=<µs> unexplained_us=<µs> delay_us=<µs|none> stale_us=<µs|none> source=<WakeOwner|none> suppressed=<n> refused=<n> lost=<n>
Folio budget: turn=<n> waits us=<µs> budget_us=8000 calls=<n> suppressed=<n> refused=<n> lost=<n>
Folio budget: turn=<n> call us=<µs> bound_us=4000 door=<Door> row=<row> station=<Station>[ more=<n>] suppressed=<n> refused=<n> lost=<n>
Folio budget: turn=<n> unexplained us=<µs> target_us=8000 wall_us=<µs> suppressed=<n> refused=<n> lost=<n>
Folio budget: turn=<n> stale us=<µs> source=<WakeOwner|none> suppressed=<n> refused=<n> lost=<n>
```

`wall` is the turn past its frame (`frame_us`), with the scheduling delay
beside it and not in it; `waits` the union of its admitted calls past the budget;
`call` the turn's longest admitted call past its row's bound (`more` counts the
turn's other calls past their bound); `unexplained` its time outside every
admitted call past the budget — never a wait. **The owed wake is judged at
`park`** (T-WINDOW-THREAD-UNDER-LOAD): an instant still ahead is a wait, and how
late the next turn began past it is `delay_us`; an instant already due is no
wait at all — winit returns at once and the loop turns again — and its age when
the next turn began is `stale_us`. `source` names the clock in the wake fold
that asked for the instant (`wake_owner::WakeOwner`, the variant's name), on the
`wall` line for whichever of the two the turn had. `stale` is the fifth trigger,
crossed by every turn that began from such a park however short, so a loop
spinning on an instant nobody consumes writes one `stale` line a second naming
the clock, and its `suppressed=` is how many turns spun in that second. The
exit summary, written by
`fn main` through `diagnostics::way_out_line` just before the run's footer, is read
from the run's atomics, so it is whole however many lines were lost:

```text
Folio budget summary: <wall|waits|unexplained|delay|stale> count=<n> max_us=<µs> sum_us=<µs> hist=<bucket>:<n>,…
Folio budget summary: allowance_used count=<n> max_us=<µs> sum_us=<µs> hist=<bucket>:<n>,… allowance_us=<µs> yielded=<n>
Folio budget summary: door=<Door> row=<row> count=<n> max_us=<µs> sum_us=<µs> hist=<bucket>:<n>,…
Folio budget summary: lost=<n> refused=<n>
```

A bucket is named by its lower edge (`<1us`, `1us`, `2us`, … `4194304us+`), and
only non-empty buckets are printed (`hist=-` when none is). `allowance_used`
(0.4.6 A4) is, per turn that offered deferrable work (a unit ran, or one was
asked for and yielded), what that work took; `allowance_us` is those turns'
allowances summed, so `sum_us / allowance_us` is the share taken; `yielded` counts
the turns whose deferrable work found its allowance spent. A door appears only
once it has been called. The slow-hold line (`Folio: the window thread held
control for …`) is unchanged in meaning and format.

---

## 11. The failure roads

**One preservation policy, two mechanisms.**

The policy: *dirty work has a preservation owner.* Normal quit, controlled
failure and crash recovery share the document identity and the recovery format;
they do not share a call stack.

**Normal quit** is a four-phase transaction: `FolioApp::settle_quit` advances
`bt-app::quit::QuitStep` through the dirty gate, the read-only photograph, the
judged atomic write (`Runtime::quit_save`; a refused disk means do not leave,
unless the person chooses to leave without the change the refusal names, on the
card that names it) and retirement. It has two triggers (`quit::Reason`, U-21): a person asking,
and the update's Restart, whose write is a named generation judged by its own
receipt under a deadline and whose way out hands the transaction to its
applier. `bt-app::restore::DirtyGate` / `GateRequest` is reachable from
quit, close-tab, close-pane and git-discard.

Between the gate and the photograph the quit puts the four hand-editable
documents on the disk (T-QUIT-DOCUMENTS; design note
`docs/plans/design/settings-reread-2026-10-11.md`, revisions (c)2, (d)2):
`QuitStep::Documents` sends each owed document to the storage worker and turns
the loop, merging a `Moved` or `Displaced` answer without its doors, until each
has landed or has a terminal answer (refused, a file no merge can fold, or
held for its merge) — by `quit::QUIT_DOCUMENTS_BY`; `QuitStep::Recovery` copies
each document with a terminal answer into the data directory's `recovered`
folder (create-new, the file and the folder flushed) by `quit::QUIT_RECOVERY_BY`.
Both bounds are measured from the start of the documents phase and derived
from the one `persist::SESSION_SAVE_BUDGET`; each is a clock read on the turn,
never a wait, and while the quit holds the worker nothing else of the run's is
queued behind the documents and their copies — except an update trial's receipt,
which goes ahead of them (`StorageLane::submit_ahead`: a small create-new write the
trial is rolled back without); the receipt goes ahead; the trial's write release waits for the quit's outcome, a value the quit owns at every moment and every exit disposes of explicitly — held while the two phases hold the worker; performed when the quit is abandoned (cancelled in the phases, or its final write refused); past the phases, the rest released behind the landed copies while the session's half stays pending through the write, this run's sentinel armed and the launch backup held back; consumed when the write lands or times out (the quit's own final write is the document of record, the backup skipped); and on a stop that cannot ask, the sentinel armed for the session's half, the document writers moot (kept in `recovered`), the rest dropped (`Quit::trial_release`,
`Quit::settle_held_release`) — so the session write goes behind them. **The session
write spends only what is left of that one budget**: its wait, the ordinary quit's
judged flush and an update's receipt alike, ends at `Quit::session_write_until`
(the documents phase's start plus `SESSION_SAVE_BUDGET`), and a quit that reaches
it with nothing left hands nothing over and leaves without a new flush
(`SessionStore::flush_for_quit`: the write given up as a timed-out one, the way
out's close not flushing again, `session.lock` left standing).
A document still unanswered at the first bound, or a copy refused or unanswered
at the second, **cancels the quit**: the windows stay, `diagnostics.log` names
every such file with why, and one Error card on the window names the files (at
most three, then how many more) with one choice, *Leave without this change*.
Only that choice leaves without them: the quit it asks for drops exactly those
documents' owed changes for the run, each written to `diagnostics.log` with its
units before the way out. A quit asked again by the menu, the shortcut or a
window's close runs the transaction again from the documents phase; dismissing
the card leaves Folio open and the changes owed.

**Controlled failure** is `FolioApp::fail` — twelve call sites — and a loop
stopped by something that is not a window closing (`exiting`). It attempts
device recovery first; otherwise both leave by one road,
`FolioApp::stop_every_window` (0.4.8 G7): every window keeps what it would lose
(`Runtime::keep_unsaved_edits` → `preview::PreviewPool::keep_dirty`) — each dirty
preview buffer written back through `PreviewBuffer::save`, the quit's judged
write with its conflict check, and where the file refuses or has changed on disk,
copied into the data directory's `recovered` folder, never over the file — with
one `diagnostics.log` line each saying where the edit is (and, at the next start,
one toast whose verb opens the folder: `recovered`, T-RECOVERED-FOLDER); then the
four hand-editable documents' owed changes are copied into the same folder
(`keep_owed_documents_over`, T-QUIT-DOCUMENTS), each answering `Kept` or `Lost`,
each offered to `diagnostics.log`, and every `Lost` said once, together, through
the system's own message box (`bt_platform::message_box`, behind the `NativeSay`
seam) before a window closes — the surviving native path, which needs no file,
no data directory and no renderer of Folio's; a stop that lost nothing raises no
box; then every window is
closed with `ending` (`Runtime::close_window(true)` finishes a pending rename and
marks the session dirty), the windows cleared and the application finished. The
writes are made on the window thread and are done when the call returns, as the
quit's are. `DirtyGate` is not asked: the process is going, so nobody can answer
it. The guard `restore_app_tests::failure_road` holds the twelve sites, the road's
two callers and every other `close_window` call to its tables.

**Emergency termination** is `install_panic_log_hook` / `install_panic_log_hook_at`:
write a report, let a contained panic unwind (a formula's render, and a worker's unit
of work inside `contained_panic::contain`, §5.5), hide every window of the process
through a system enumeration, leave. It has no safe access to a coherent set of
dirty buffers. A joined thread's panic is therefore a value only where the thread's body
is contained; in the running application, after the hook is installed, any other thread's
panic is this road, never its joiner's `Err` (the processes that run before it — the
uninstall cleanup, the elevated host, the remover — have no fatal hook).

**The fact, stated as a fact.** On the emergency road unsaved preview edits are
**LOST today** (D-56, 0.5); the controlled road keeps them since 0.4.8 G7, above.
Before that, both roads lost them, and no history entry recorded that as an
accepted trade-off.
Session persistence does not substitute: `TabState::preview_content` emits
paths, names and source kinds, and `bt-persist::session::PreviewPoolEntryV1`
contains no edited content — the snapshot looks more protective than it is.
**0.4.4 owns this**, and the ticket is either the repair below or a written
ruling with quantified impact per `CONVENTIONS` §十 rule 7.

The ruled repair for controlled failure: stop accepting new mutations and freeze
a coherent revision; preserve the dirty content with its identity, encoding and
disk baseline to a recovery location — **never over the source file merely
because Folio is failing**, since `PreviewBuffer::save` already distinguishes a
disk conflict and the failure path must not bypass that distinction; take a
durable receipt or retain an explicit unpreserved state; retire only once that
outcome is known, reporting through a surviving native path if the renderer
failed.

**Do not solve this by calling `Runtime::quit_save` from the panic hook.** It
traverses mutable application state, does filesystem work and repaints; it is
unsuitable both for an arbitrary-thread panic and for some renderer failures.
For panic and abort, preserve what was already journaled, keep the mechanism
independent of the owner's locks, and **define the recoverable revision and the
bounded tail that may be lost**. No panic hook can promise the latest keystroke.

---

## 12. What 0.5 and 0.6 require of today's code

**0.5** is the agent workbench: the attention ledger, the notification model,
and an outward CLI/MCP interface. The structure carries it, provided the
asking/telling table (§8) and the configuration map (§9) are ruled first,
because an outward interface is exactly a new message surface plus a new
configuration entrance.

**0.6** is remote: a backend owns session state and clients are views. The
structure as it stands **disqualifies** that, for one reason — session state is
interleaved with chrome state on the window thread (§4.1) and PTY bytes are
drained inside the event loop.

### 12.1 `bt-workbench` may be born now

A crate holding the attention state machine, the semantic notification
decisions, and the commands and events an outward interface is offered. It does
not have to wait for the runtime file move.

| into the domain | out of the domain |
|---|---|
| stable session identity and incarnation | attention snapshot and delta |
| a normalized producer event | episode and ordering identity |
| a request / association id | notification intent |
| the supplied time | command acceptance and result |
| an explicit answer, withdrawal or seen action | a structured reason and operation identity |
| notification preferences | |
| a client-presence observation | |

`AttentionLedger::apply` already receives time and facts rather than reading the
window or the clock, which is why it moves first. Two adjustments come with it:
the dependency on `attention_wire::WAIT_TTL` reverses, because the semantic
expiry rule belongs with the ledger; and `Runtime::deliver_attention`'s
capability routing, which today traverses tabs, belongs beside the session
registry. `Runtime::raise_attention` stays where it is, a client adapter for
taskbar and native notification delivery. The order of extraction is attention
and session identity, then editable documents, then terminal lifecycle — not all
1,424 methods (§13).

**Born 2026-09-25 (0.4.6 census-3, D-57).** `crates/bt-workbench` holds
`attention` — the ledger, moved whole with its grid of tests — and
`attention::expiry` (`WAIT_TTL`, `WaitClock` and the clock's own three tests),
so the dependency on `attention_wire` pointed the other way until A4, which took the
re-import away: the clock is the child's, beside its ledger in `ChildAttention`, and no
`bt-app` code names it. `attention::is_consumed` is the "what
counts as seen" rule of §12.2 decision 2 (`bt-app` keeps calling it
`attention_is_consumed` through one root alias), and `attention::Places` is a
window's place allocator, whose counter and only mutator are private to the
ledger — a `compile_fail` doctest on `Places` is the proof that nothing outside
can advance it. **Its rule:** it reads no window, no clock, no file and no
environment; every fact arrives as an argument; it depends on no workspace crate
(§3.3's entry; its `bt-layout` edge went with A4) and only `bt-app` depends on it. **Its public surface** is what
`bt-app` names and nothing more: `AttentionLedger` with `apply`, `weak_edge`,
`ticket`, `state`, `claim_episode`, `surrender_place`, `announce`,
`announce_turn_end` and `admits_a_frame`; since A4 the child's `ChildAttention`
(`held_ledger`, `next_expiry`, `expired_waits`, `lend_words`,
`announce_the_turn_end`, `spend_a_frame`, `leave_the_queue`), which the session
registry holds in each child's record and `bt-app` reaches through
`session::Registry::{child_attention_at, child_attention_at_mut, attend,
take_attention_lines}` — `attend` is the one door events go in by, and refuses a wait
whose run is not the child's open run — and `WaitOwner`, the run or the pane a strong
wait and its clear belong to; the vocabulary `Site`, `Reach`,
`Credential`, `State`, `Transport`, `Via`, `NotificationSwitches` (and its two
fields), `WaitKind`, `WaitSlot`, `wait_key_is_well_formed`, `ClearSelector`,
`ClearClass`, `ClearReason`, `AnswerKind`, `Mode`, `Tier`, `IdSource`,
`ClearScope`, `MappedAction`, `MappingRow` (with `is_wait` and `slot`),
`duplicated_tier`, `kind_mode`, `Event`, `Raised`, `Why`, `Outcome`,
`claim_line`; `expiry::WAIT_TTL`, `is_consumed`, `Places`
(`issued` only). `Grounds`, `is_agent_seat` and
`MAX_FRAMES_PER_PANE_PER_SECOND` stay crate-private because `bt-app` names none
of them. The crate's `lib.rs` doc is the in/out table above and the ledger's
invariants (`docs/RULES.md` row 29). Still in `bt-app`, by
`docs/plans/design/ownership-census-2026-09-25.md` §5.2 and §R6: the
reach rule (`notify`, census-4), `attention_wire`, `attention_map` (it names
`bt-term`'s notification types), the installers, `attention_trace`,
`attention_words`, `runtime/attention.rs`, and the tab-walking routing —
`deliver_attention`, `settle_attention`, `deliver_osc_attention`,
`answer_attention_in`, `attention_delivery` — until D-1's session registry.

### 12.2 The three 0.6 decisions

These are expressed today through a single window in `settle_attention`,
`answer_attention` and `raise_attention`. Replaying them independently in every
client creates multiple authorities, so they must be decided **before** the
second client exists:

1. Which client may control PTY size and input ordering.
2. Which observations count as *seen*, and which actions actually *answer* a
   request.
3. Which client is entitled to deliver a desktop interruption.

### 12.3 External clients send domain commands, never runtime methods

CLI and MCP are adapters to the domain API. **Do not export `AppEvent`,
`Runtime`, window handles, rendered labels or `Instant` as the outward
protocol, and do not forward diagnostic prose as the event protocol.** A client
sends domain commands and consumes versioned domain observations. Today's
`bt-app::attention_wire::Message` and `bt_workbench::attention::Event` are the shape
to grow, not `Runtime`.

What breaks if this is done wrong: session identity changing during detach and
reconnect; delayed input delivered to a replacement shell; *seen* treated as
*answered*; duplicated desktop notifications; client-specific font and layout
state moved into the authoritative backend.

---

## 13. `bt-app`'s runtime topics — where a `Runtime` method lives

The address step between a subsystem's contract and its implementation (§1).
Every method below runs on the **window thread** and holds `&mut App` and
`&mut WindowRuntime` (§4.3); the file a method sits in is navigation, not
ownership. "Asks" names the lanes of §5.1 whose requests the file sends or
whose answers it applies; "doors and rows" names the §6 doors and the §5.3
rows its own methods reach. Counts are the census of §0.1, 2026-09-23, plus the methods K2
(T-SPLIT-2B) has moved in since, updated with each batch (through batch 27: `profiles.rs` and
`search.rs` +1 each in batch 1, `web.rs` +2 in batch 2 and +1 in batch 3, `dpi.rs` +1 in batch 3,
`palette.rs` +5 in batch 5, `terminal.rs` +2 in batch 6, `git.rs` +3 in batch 7; batch 8 moved free functions only; `clipboard.rs` +1 in batch 9; `floats.rs` +4, `frame.rs` +1 and `clipboard.rs` +1 in batch 10; `terminal.rs` +1 in batch 11; `windows.rs` +1 in batch 12; `frame.rs` +10, `terminal.rs` +1, `handoff.rs` +1, `web.rs` +1, `math.rs` +1 and `keyboard.rs` +1 in batch 13; `math.rs` +5, `profiles.rs` +1, `frame.rs` +1 and `terminal.rs` +1 in batch 14; `keyboard.rs` +7, `floats.rs` +1, `windows.rs` +1, `terminal.rs` +1 and `math.rs` +1 in batch 15; `tabs.rs` +4, `panes.rs` +1 and `mouse.rs` +1 in batch 16; `mouse.rs` +14, `files.rs` +2, `tabs.rs` +1, `tooltips.rs` +1 and `terminal.rs` +2 in batch 17; `panes.rs` +7 in batch 18; `preview.rs` +2 in batch 19; `preview.rs` +1 and `frame.rs` +1 in batch 20; `preview.rs` +21 and `panes.rs` +1 in batch 21; `keyboard.rs` +8, `preview.rs` +4, `panes.rs` +3, `mouse.rs` +3 and `handoff.rs` +1 in batch 22; `settings.rs` opened with 42 and `handoff.rs` +1 in batch 23; `settings.rs` +9 and `mouse.rs` +1 in batch 24; batch 25 moved free functions only; `tabs.rs` +1 and `terminal.rs` +1 in batch 26; `settings.rs` +5, `preview.rs` +1 and `keyboard.rs` +1 in batch 27).

| file | methods | owns | asks | doors and rows |
|---|---|---|---|---|
| `attention.rs` | 33 | toasts, pane notices, the Agents rows, terminal and turn-end notifications; raising, answering, marking seen and jumping to an attention request | ingress (the ledger the endpoint feeds, §7.2 — `bt_workbench::attention` since 2026-09-25, §12.1) | none; `notify::desktop_reach` and `interruption` decide what reaches the desktop |
| `clipboard.rs` | 21 | copy, copy on select, the paste target and its delivery, the multi-line paste card | session (bytes into `InputRing`) | the clipboard read, on this thread (§7.2) |
| `configuration.rs` | 10 | Settings ▸ About ▸ Export… and Import…, each imported part through its own door (§9) | — | `file_reads` (the settings lane, through `bt_persist::read_export`); store writes, row 20 |
| `diagnostics.rs` | 5 | the OS theme change, application-change notes, the trace drain, grid-change scheduling | ingress (trace) | — |
| `dpi.rs` | 12 | window resize, scale-factor change, DPI settling | session | row 12 (`flush_pending_pty_resize`) |
| `files.rs` | 61 | the files column and its float: the tree, rename, new, delete, locate, pins, drops, the palette's roots | observation (`bt-files-worker`, `bt-index-worker`); ingress (`files_watch`); hand-off (reveal) | `bt_platform::rename_without_replacing`, `create_dir`, `File::create_new` here, row 20; `files::read_directory` has no door (§6) |
| `first_run.rs` | 24 | the first-run card, the Explorer package row, the agent hook installers, the PowerShell integration offer (the PSReadLine invite and install retired 2026-10-17) | observation (the package probe); storage (the package job) | — (rows 3 and 4 done) |
| `floats.rs` | 66 | floating windows, popups and chevron menus; the file, terminal and page menus | observation (files, git); hand-off (reveal) | — |
| `frame.rs` | 36 | chrome refresh, frame publication and present attempts, `turn`, hyperlink activation | presentation (on this thread); session (the drain frame); observation (math); hand-off (refusals) | row 6 (the search refresh in `publish_frame`) |
| `git.rs` | 106 | the git column, graph, compare and checkout; its menus, prompts and writes to a repository | observation (`bt-git-worker`, whose `git` children go through `quiet_command`); ingress (`git_watch`) | — |
| `handoff.rs` | 7 | the `Runtime` side of the OS hand-off lane: submit, hold each request with its duty, answer a refusal at the door at once and the rest when they end | hand-off | never calls `bt_platform::handoff` itself (`no_handoff_runs_on_the_window_thread`) |
| `i18n.rs` | 2 | applying and adopting the language | — | — |
| `keyboard.rs` | 52 | `keyboard_input` and its rung order (§8), shortcuts and key hints, the IME caret, cursor blink | session (input) | IME native affinity (§5.2); `store_keybindings`, row 20 |
| `math.rs` | 53 | formulas in terminal and preview: requests, results, hover tools, toggles, copying LaTeX | observation (`bt-math-worker`) | — |
| `mouse.rs` | 83 | `mouse_input` and its rungs, hover, drag and drop, wheel, the pointer cursor, asking about the link under the pointer; the user's bytes to the shell (`send_user_input`, placed here by the multi-owner rule, not as the input path's home: "session (input)" is `keyboard.rs`'s) | session (mouse reports); observation (path verification, through `main.rs`'s asks) | — |
| `palette.rs` | 20 | the command palette | observation (`bt-index-worker`) | — |
| `panes.rs` | 142 | seat layout, split, close, duplicate, zoom and move of panes; command rails; pane menus; `present_seats_and_commit` | session (pane birth through `create_leaf_session`); presentation (on this thread) | rows 9 and 11 |
| `peek.rs` | 59 | the layout peek and the file glance card | observation (math, preview, git; video) | — |
| `preview.rs` | 315 | preview panes and documents: open, land, rename, save, watch; markdown pictures, the background picture, video seats, the drop preview, clipboard pictures, the tab strip's animation | observation (`bt-preview-worker`, `bt-math-worker`; starts `background-picture` and `clipboard-picture`); ingress (`preview_watch`); hand-off | `spawn_at_priority` ×2; `bt_platform::rename_without_replacing`, row 20; row 20 (`save_preview_on`) |
| `profiles.rs` | 25 | the profile table: launching, menus, the editor, store and re-read, the default profile, the root menu | storage; ingress (`storage_watch`) | row 2 (`add_to_profile`) |
| `quake.rs` | 9 | the summoned window: show, hide, its profile and arrangement | — | — |
| `search.rs` | 23 | the find box, its highlights and stepping | — | row 6 (`refresh_search`) |
| `settings.rs` | 56 | the settings sheet: opening, closing, scrolling, its layout, content and values, and its pointer (the four `PointerHost` methods), applying a choice, a slider and each setting's apply, the Advanced groups and rows, the profile editor's fields and their paste, scheme add, edit and delete, the schemes folder's watch and re-read, the cards' gesture hint, the font settings, focus mode's on/off | storage (`store_profiles`, the settings document's `settings_store.store`); hand-off (`open_font_settings`); observation (the Explorer package request) | the program pick (`image_picker.request(FilePickKind::Program, …)`), `bt_platform::recycle`; store writes, row 20 |
| `tabs.rs` | 77 | the tab strip: new, close, activate, rename, drag, tear out; the tab menu; tables | — | — |
| `terminal.rs` | 43 | the terminal pane: `drain_pty`, command marks, scroll and column bars, restart, fonts, selection, the PowerShell intent | session (drain, pane birth) | rows 2 (`spend_powershell_intent`), 5 (`apply_terminal_font`), 19 |
| `tooltips.rs` | 10 | tooltips | — | — |
| `web.rs` | 40 | the web pane: open, sync and advance the page, apply its outcomes, dev tools, sheets, the colour scheme, handing a URL to the browser; the engine's warm-up (`warm_web_engine`, ticket 54); the spare controller's making and adoption (`make_spare_web_controller`, `adopt_spare_web_page`, `seat_a_web_page`, ticket 60) | hand-off; `folio-web-thumb` | web view native affinity (§5.2); row 21 |
| `windows.rs` | 40 | windows: open, dress, show, restore, the dirty gate, the quit save, close, retire and vault a window, moves; the window's title (`want_title`, `flush_title`) | storage (`quit_save` through `SessionWriter`) | `let_the_system_translate_touch`; `Window::set_title` (§5.2, `flush_title` only); row 16 |

**Still in `main.rs`** — the free functions and `Runtime` methods that
`docs/plans/design/runtime-dep-map/unclassified.tsv` lists, which K2 (T-SPLIT-2B) moves
into their topics batch by batch: 269 (244 free functions, 25 methods) after batch 27; 276 (244, 32) before it, at main `27575f724`. The table of
the 2026-09-21 manifest's sort (201 methods then left) is retired (2026-10-27, plan row 59): since K2,
`docs/plans/design/runtime-dep-map/unclassified.tsv` is the list, and each item's topic is decided by
its batch (`runtime-dep-map/README.md`).

---

## Appendix — where the two reviews disagree

Two independent structural reviews were made on 2026-09-21: a **depth review**
(findings C-1…C-4) and a **breadth review** (findings K-1…K-14). Where they
agree, this file states the finding without attribution. Where they disagree,
both readings are recorded and **the coordinator decides**; the detail of each
is in the matching row of `docs/plans/structural-debt.md`.

| # | the question | depth review | breadth review | where |
|---|---|---|---|---|
| 1 | how many hops the printed-path chain has | four crates, and the layering is correct | five, because the projection hop mints the implicit hyperlink and hit-tests it | §7.1 lists five hops of code across four crates of policy |
| 2 | `bt-pty → bt-term` | target and dependency hygiene, not an inverted layer | genuinely inverted, an afternoon's work | the preparation plan adds that it is not demotable as stated; §3.2, D-13 |
| 3 | `bt-term → bt-platform`, and the `bt-platform` drawer | extract a small headless observation/effect boundary | lift the ledger, the file primitives and the process doors into a systems crate at 0.5 | undecided; D-12, D-14 |
| 4 | the ten one-shot probes | one contract, **not** one serial worker — a machine probe must not delay a user-requested operation | one probe lane with a request type and a default deadline | undecided; D-3 |
| 5 | the "22 multi-owner facts" | five distinct classes; entry 22's three publications check at different points and are related obligations, not one repair written three times; "22" is an assessment, not a census of violations | one repair written three times | §4.2 follows the depth reading |
| 6 | the asking/telling repair | keep the existing notification policy; what is missing is the allocation rule, not one widget | one ruled table enforced by a generator and a diff gate | §8 takes the table; the enforcement shape is the coordinator's call; D-8 |
| 7 | the diagnostics repair | a common operation vocabulary — identity, owner, phase, outcome, loss — and **not** one file replacing every channel | one event shape — domain, station, severity, payload | §10 states both; order undecided; D-10 |
| 8 | the failure-road repair | a preservation transaction plus recovery material kept *before* the failure; never call the quit save from the panic hook | either route the failing close through the quit transaction's vaulting half, **or** write the trade-off down as a ruling | §11 follows depth; D-4 keeps the alternative |
| 9 | the presentation lane | the existing design is stronger than "move render to a thread"; keep the surface lease and preparation permit; the platform acquire affinity is a prerequisite; do not sell the first cut as removing every stall | adopt one of the two designs and give the present mode an owner | §5.4 step 4 carries both |

**Corrections to the process and thread survey**, from the depth review, all
adopted above: `persist::SessionStore::flush_if_due` does **not** wait — it takes
receipts and hands work over, and `flush_judged` / `SessionWriter::wait_for` are
the waiting road; the blanket "the window thread never does a blocking receive"
is too strong transitively, because `macos_watch::DirWatch::start_scoped` waits
on `listening.recv()` (row 8 of §5.3); and the split inventory's destination
table holds 28 named topics rather than 26, while its 574 consumer rows are
explicitly not a structural-guard total, since they include fixtures. **Neither
count should become an architectural score.**

### The coordinator's decisions on the nine (2026-09-21)

| # | decision | reason |
|---|---|---|
| 1 | five hops | the projection hop mints the implicit hyperlink and hit-tests it; a chain document that omits it is the kind that let one fix miss a step per round |
| 2 | not demotable as stated; the probe binary moves to the tools crate and the normal dependency goes (ticketed) | the dev binary is the only production-side consumer |
| 3 | extract a small headless observation/effect boundary first; the systems-crate split of `bt-platform` waits for 0.5, after the `bt-app` move | one move at a time |
| 4 | one request/result contract, not one serial worker | a machine probe must never delay an operation the user asked for |
| 5 | five classes, one rule each | the depth reading survived being checked against the code |
| 6 | the table is the owner's to rule before 0.5; once ruled, a generator plus a diff gate enforces it | UI is the owner's; enforcement shape follows the chord table's precedent |
| 7 | the operation vocabulary first; an event shape is its carrier; no new file replaces the channels | vocabulary is what the channels lack, not a destination |
| 8 | the preservation transaction plus recovery material kept before the failure; the quit save is never called from the panic hook | the alternative ruling "accept the loss" was not taken: unsaved edits are a hard requirement |
| 9 | keep the surface lease and preparation permit of the existing presentation design; the platform acquire affinity is a prerequisite; the first cut is not sold as removing every stall | the stronger design already exists |
