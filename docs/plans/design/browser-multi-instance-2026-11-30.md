# Browser multi-instance: one browser pane, one environment

Design note, 2026-11-30. Docs only; no product code changes with it. It writes
the plan's row **B1b** and its contract **C4** (`docs/plans/roadmap-0.5-2026-09-27.md`,
revision (h)), and the browser half of **C5**'s door. C4 changes an owner
(CONVENTIONS rule 11): the one web environment per process becomes one per open
profile, so Codex reviewed it before B1b is built — on 2026-12-03, verdict
*rework*; revision (l) below folds that review.

**Revised 2026-11-30 after the owner's rulings on Q33–Q35** (plan revision (i),
after Codex's review): a raw debugging endpoint opens only for a Blank profile
whose pane an agent opened, and a named profile gets none in 0.5.0 (§3, §6,
§7); macOS's Playwright route is stated with what it does not do (§4); the
social-site rule holds on every route (§6).

**Revised 2026-12-01 with the spikes' facts** (plan revision (j)). The spikes
run before the first tickets are recorded in
`trace/tickets-05/spikes/SPIKES-2026-12-01.md` (the coordinator's records).
This note cites each one as *spike S-n*, with that note's numbering: S-1
WebView2's DevTools endpoint, S-2 Playwright over CDP, S-3 macOS data stores
(S-4 and S-5 are the MCP note's). They change §2 (the cost, the macOS store's
key), §3 (where the port is read, the stale file, arguments from outside, a
close that ends the whole browser, what Playwright gets), §4 (the macOS store),
§7, §8, §9, §10 (the spikes done, and two new ones, S-7 and S-8) and §11 (two
open decisions).

**Revised 2026-12-03 after Codex's review of C4** (plan revision (l), *the
contracts after Codex's reviews*; the review is
`trace/tickets-05/reviews/CODEX-REVIEW-C4-2026-12-03.md`, the coordinator's
records, verdict *rework*, twelve findings). Every finding is adopted; the
three that are product choices are written as open questions of the owner's
packet for 0.5.0 (`trace/tickets-05/00-OWNER-PACKET-0.5.0.md`, the
coordinator's records), each with the answer the tickets assume until he
rules. What changes: the cap is a count with admission refusal, not a memory
bound, its N open as the packet's Q5 (§2); one creation request per key is
stated exactly, and C4's platform slice may precede A4 (§3); **one owner per
environment** holds its exit subscription, its shutdown and its cleanup (§3);
the delayed kill goes through **a process handle kept from the start**, never
a bare process id (§3); **Folio's own crash** is recovered at the next start
(§3); the endpoint is published only for the current environment (§3); the
**complete list of overrides from outside** — four environment variables, two
script-debugger variables and the registry's policy values — with what Folio
removes, what it checks and what it refuses, the policy decision open as Q4
(§3, §7); narrower safety wording throughout, the CDP road's open as Q3 (§3,
§5, §6, §7); the loopback HTTP and WebSocket path (§8); the record (§9); the
tests (§10); the questions (§11).

**Revised 2026-12-04 with spike S-8 and the rule for downloads** (plan
revision (m), *downloads under a CDP client*). Spike S-8 ran on 2026-12-03
(`trace/tickets-05/spikes/SPIKE-S8-DOWNLOADS-2026-12-03.md`, the
coordinator's records) and answered no: the profile's download folder does not
hold against a client's `Browser.setDownloadBehavior`, and nothing on the host
side does. What does hold is Folio's own CDP connection, which is told of every
download and can cancel it. On those facts the coordinator ruled on 2026-12-03
(rule A): **an agent's Blank pane keeps no download in 0.5.0**: every download
Folio is told of is cancelled, a file that lands first is deleted, and one a
client redirects itself is the client's (the contract as revised on 2026-12-05,
§3's *One contract*); every other pane keeps today's handler; the per-pane download folder becomes a later
rule B, open. What changes: the downloads under a CDP client and the rule (§3),
the focus (§3), whether a page can read `/json/list` (§7, answered), the
held CDP session (§8, §9), the spike and the tests (§10), the questions (§11).

**Corrected 2026-12-05 by B1b's macOS ticket** (T-05-BROWSER-PROFILES-MACOS,
0.5.0 plan ticket 14; the coordinator's ruling Q1 of 2026-12-05). Its probe
(`trace/tickets-05/reports/evidence-05-14-probe/`, macOS 26.6.2) measured that
every store of an application lives in **one area per bundle identifier**,
whatever Folio data folder the process was started over, and that a removal
from one process succeeds while another process's page is on the store and
deletes its folder. A sweep that removed every listed identifier no profile of
*its* records owns would therefore delete a store another Folio is showing.
What changes: the sweep, the order a store is removed in and what was
established (§4), where a store's identifier is kept (§6) and the macOS tests
(§10).

## 1. What is asked, and what exists today

**The ask.** The owner, 2026-11-30: each browser pane is its own isolated
browser environment, so several agents' Playwright skills do not collide. The
collision is real and documented upstream: Playwright's MCP server says that
"a persistent profile can only be used by one browser instance at a time, so
concurrent MCP clients sharing the same workspace will conflict" (its README,
read 2026-11-30). The earlier rulings that still hold
(mem:browser-05-multi-instance-1103, 2026-11-03): a pane chooses a profile; a
blank profile for an agent by default; a signed-in profile goes through the
allow/deny card with a third button, *Always allow*; posting to a social site
raises a "needs you" card first; the pane is visible in the agent's tab and does
not take the focus; it is not headless by default.

**Today, on Windows.**

- There is **one WebView2 environment per process**, held in one thread-local
  slot (`crates/bt-platform/src/webview.rs:814`–`825`). The comment beside it
  records the measured reason: two environments over one user data folder with
  different options fail with `0x8007139F`, and two with the same options are
  two browser process trees for nothing.
- The folder is one persistent profile, `%LOCALAPPDATA%\Folio\WebView2`
  (`crates/bt-app/src/webhost.rs:695`, `:749`), holding the disk cache, the
  cookie jar and the crash dumps (`webhost.rs:707`–`709`).
- The environment is created by **the one** `CreateCoreWebView2EnvironmentWithOptions`
  in the program (`webview.rs:1075`–`1155`). Its options are the runtime's
  defaults plus the overlay scrollbars (`webview.rs:1067`–`1073`); it writes
  **no** browser arguments (`webview.rs:1120`–`1137`).
- A page asks for the environment through a door (`WebHost::request_environment`,
  `webview.rs:1833`), and the warm-up asks the same slot
  (`warm_web_environment`, `webview.rs:1025`). A runtime update forgets the
  cached environment (`forget_web_environment`, `webview.rs:837`).
- One spare controller per process is made ahead of time for a profile that has
  committed a page before (`docs/RULES.md:1948`–`1951`;
  `crates/bt-app/src/web_spare.rs:1`–`10`). The spare exists because the first
  page of a run measured 2.3 s from cold and 0.6 s with the environment warmed
  (`web_spare.rs:4`–`6`).
- Every navigation passes the navigation gate on `NavigationStarting`
  (`webview.rs:2339`), subresources pass `WebResourceRequested`
  (`webview.rs:2424`), and every download is cancelled (`webview.rs:1117`,
  `:2738`).

**Today, on macOS.** The view uses the application's default
`WKWebsiteDataStore`, persistent and keyed on the bundle identifier
(`crates/bt-platform/src/macos_webview.rs:1521`–`1532`). The folder Folio names
there holds only the compiled content rules (`webhost.rs:710`–`717`). The
inspector switch exists (`macos_webview.rs:1699`); it opens Safari's Web
Inspector for a person and is not an automation protocol.

## 2. The unit: a browser profile

A **browser profile** is the unit of isolation: its own cookies, cache, local
storage and sign-ins. The word is "browser profile" everywhere, because Folio
already has *profiles* — the shells of `profiles.json` (`docs/RULES.md` §32).

| kind | where its data lives | lifetime | who uses it |
|---|---|---|---|
| **Folio's own** | today's folder and today's macOS store | as today | previews and the person's own web panes; nothing changes for them |
| **Blank** | a new folder (Windows) or a new store with its own identifier (macOS) per pane | deleted when its pane closes | an agent's default |
| **Named** | a folder (Windows) or a persistent store with an identifier (macOS) per profile | until the person deletes it | the person signs in once (*my Xiaohongshu*, *school Canvas*); an agent uses it through C5's door |

The list of named profiles is a new file in Folio's data folder,
`browser-profiles.json`: per profile an id, a name, its platform store's key
(the folder's name on Windows; on macOS the store's identifier, a UUID Folio
generates, because WebKit keys a store by UUID and not by name, spike S-3),
when it was made and last used, and one flag, **Ask before acting**, on by
default for a profile the person marks as a social site (§6). It holds no
cookie and no secret; those stay in the engine's own store.

**Why not WebView2's profiles inside one environment.** WebView2 can host
several profiles in one environment (`ProfileName` and `IsInPrivateModeEnabled`
on the controller options; Microsoft's multi-profile page, read 2026-11-30).
They share one browser process, and a debugging port belongs to the browser
process. An agent attached to that port would see every pane's pages in every
profile — the collision the owner asked to end, moved one level down. So C4
takes **one environment per open profile**, each over its own folder, each its
own browser process tree. Two panes on one named profile share its environment,
as two windows of one browser share a profile.

**What it costs** (spike S-1, 2026-12-01, WebView2 runtime 158). Each
environment is a browser process tree of its own; nothing is shared between
two, and the user data folder page says each one "consumes additional memory
and disk space". A blank environment on `about:blank` is six processes, about
**145 MB private and 290 MB working set**; one an agent had driven with
Playwright stood at 426 MB working set. Its first controller takes
**0.15–0.4 s**, and about 0.8 s on the first launch after the machine was idle.
**A cap on the count, with refusal at admission** (revision (l), the review's
finding 11). At most N Blank environments exist at once, counted across every
window and every agent: an environment being created and one closing whose
browser has not yet exited both count, so concurrent opens and slow closes
cannot pass N. A place is freed only once a failed creation has left no
browser or the browser's exit is established. An agent that asks for one more
is refused at once, with the count, the limit and the remedy (close one of its
own panes); no other agent's pane is closed for it, and nothing idle is
evicted. **The cap bounds a count, not memory**: S-1 measured idle cost and one
driven browser, not a maximum, and the targets an agent opens inside one
environment grow it. **N is open: the owner's packet Q5.** The default the
tickets assume is **N = 4**, measured before release with four Blank
environments each driven by its own Playwright at once (idle, about 1.2 GB of
working set summed); the evidence alone supports N = 2, the one concurrent case
S-1 exercised (about 290 MB private, 580 MB working set summed), which is the
value if that measurement fails.
The spare stays with Folio's own environment, where it answers the 2.3 s first
page of a run from cold (`web_spare.rs:4`); an agent's pane opens without one,
since its own environment's first controller costs 0.15–0.4 s.

## 3. Windows: an environment per profile, and its debugging endpoint

**The slot becomes a map.** The thread-local slot of `webview.rs:823` becomes a
map from profile id to an `EnvironmentSlot` (`crates/bt-platform/src/web_environment.rs:95`),
the same lifecycle type, one per key, on the one owner thread.
`request_environment` takes the profile id with the folder.

**One creation request per key, stated exactly** (revision (l), finding 1).
What the slot guarantees is **one current, adoptable request per key**: the
spare, the warm-up and a second pane on one named profile all join it
(`ask()` joins a request already made, `warm()` does nothing once one is made
or ready, `web_environment.rs:160`). It does **not** guarantee that no two
native creation calls overlap: `forget()` empties a requested slot without
cancelling its call, and a retry then starts another while the first is still
outstanding (`web_environment.rs:235`, the test at `:1008`). The contract:

- a late completion is matched by **the entry's lifetime as well as its
  ticket**: removing a key and inserting it again starts a new lifetime, and a
  callback from an earlier lifetime is dropped (a fresh entry resets
  `next_ticket` and `epoch`, `web_environment.rs:123`–`128`, so the ticket
  alone could match);
- a new creation for a key whose earlier call is still outstanding is
  **refused** until that call completes, with its reason, rather than run beside
  it: the native call cannot be cancelled, and a timeout is not a cancellation;
- the tests take ordinary joins, a forget and retry, an erase and reinsert,
  and a late completion each separately (§10).

`forget_web_environment` forgets one key on a crash of that environment and
all keys on a runtime update — each **once per environment lifetime**, through
the environment's owner below, however many panes report it.

**C4's platform slice may precede A4** (finding 9, answering the plan's A4
edge). `ControllerSlots` stores a controller generation it is given and checks
it; it does not mint one (`web_environment.rs:277`, `:332`–`360`). `WebMachine`
mints them (`crates/bt-app/src/webhost.rs:318`, `:402`, `:445`) and
`request_controller()` receives the value (`webview.rs:1863`–`1881`); the
environment's request tickets and epochs are separate facts
(`web_environment.rs:95`–`111`). So keying environment lookup, adoption,
invalidation and the spare's epoch check by profile moves, re-keys and
duplicates no controller generation. Conditions: `ControllerSlots` stays per
host, not per shared profile; no environment epoch is ever read as a controller
generation; if the work starts minting session or controller generations,
moving their authority or deriving them from a profile entry, it waits for
A4's contract. This repays nothing of D-54 and relaxes none of Q37's
prerequisites for pane operations an agent can call.

**One owner per environment** (finding 2). Each environment has one record,
apart from every pane on it, and that record — not a pane, not a `WebHost` —
holds:

- the environment's COM reference and its `BrowserProcessExited`
  subscription, installed once when the environment is created (today the
  handlers are installed per host and a host's `close()` removes them with its
  cached environment, `webview.rs:2968`–`2998`, `:3535`);
- the browser's identity: its process handle (below), its process id and
  creation time;
- its state: *creating*, *live*, *closing*, *exited*, *cleaned*;
- the cleanup it owes: for a Blank profile, the folder's deletion.

Closing one of two panes on a named profile leaves the other running; the
environment's own close starts only when its last pane has gone. A crash
(`ProcessFailed`) invalidates the environment once, whichever pane reports it
first; the others' reports find it already invalidated, so no pane runs a
second `forget_web_environment` and restart (today each affected seat can,
`webhost.rs:3549`–`3556`). A runtime update is coalesced the same way:
the environments it affects are quiesced, then replaced. An exit notification
from an earlier environment never invalidates the one that replaced it: each
notification carries the lifetime it was subscribed under.

**The options are fixed per folder.** Because two environments over one folder
must have equal options (`webview.rs:816`), an environment's options are decided
when it is created and never differ for the same folder. An environment
**with** an endpoint is created with these additional browser arguments, and
nothing else is added:

```text
--remote-debugging-port=0
```

Port `0` asks Chromium for a free port, and WebView2 honours it: every
environment got a free port of its own (spike S-1, 2026-12-01; Microsoft's
WebView2 pages say nothing about port 0 or the file below). Chromium writes
the port into a file named `DevToolsActivePort`, its first line the port and
its second the browser's WebSocket path (`/devtools/browser/<id>`), but **not**
in the folder Folio passes: WebView2 starts its browser with
`--user-data-dir="<folder>\EBWebView"`, so the file is
**`<folder>\EBWebView\DevToolsActivePort`**. It appears only while the
environment's **first controller** is being created, because an environment
with no controller starts no browser process at all. And it **stays behind**,
the dead port in it, after a clean exit and after a crash (S-1). So:

- Folio reads the port from `<folder>\EBWebView\DevToolsActivePort` after the
  pane's controller exists, never before.
- **A stale file is no endpoint.** Before the port is told to the agent, Folio
  checks that it answers: `/json/version`, through the loopback path of §8,
  must reply with the browser path the file's second line names. The endpoint
  record is dropped on `BrowserProcessExited`, and the start's sweep never
  counts a file it finds as a live port.
- **Published only for the current environment** (revision (l), finding 5).
  The file-and-answer match shows that two observations agree, not that they
  belong to the current environment: an earlier browser still running, or a
  check that completes late, would pass it. So the read and the check are
  made for one profile entry, one environment lifetime and the browser
  identity that record holds, and when the result comes back Folio checks
  again that the entry, the lifetime and the identity are still current, that
  the pane's controller is live, and that the pane is not closing; otherwise
  the result is dropped. The file's parse and the check's retries are bounded;
  a malformed port, path or answer is no endpoint. A start never makes an
  endpoint record from a file it finds, even one whose port answers. "Live"
  names what was observed when it was checked; it does not promise that the
  browser cannot exit a moment later.

**The address** (spike S-1). The port listens on `127.0.0.1` only: no `[::1]`
and no `0.0.0.0` listener. Folio never passes `--remote-allow-origins`, and
without it the browser refuses with 403 every WebSocket that carries an
`Origin` header — web origins, loopback origins, `null`, `file://` and an
extension's origin alike. A `Host` header that is not an IP address or
`localhost` gets 500, the DNS-rebinding guard. A connection with no `Origin` is
let in, which is how Playwright connects. What this establishes is exactly
the measured behaviour: **a WebSocket that carries an `Origin` is refused**, so
a page in a browser cannot open the protocol's connection. It is **not
authentication**: any local program that sends no `Origin` connects (§7). And
it is narrower than "a web page cannot reach the endpoint": a plain
`GET /json/list` that carries an `Origin` still answers 200. A page cannot
read that answer: the endpoint sends no `Access-Control-Allow-Origin`, so a
page's `fetch` of `/json/list` or `/json/version` fails and a `no-cors` one is
opaque (spike S-8, 2026-12-03).

**Overrides from outside Folio** (spike S-1; the complete list, revision (l),
findings 6 and 8). Microsoft's *Globals* reference for the WebView2 Win32 API
(<https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/webview2-idl>,
documenting SDK 1.0.4314.35, read 2026-12-03) says that the options of
`CreateCoreWebView2EnvironmentWithOptions` "may be overridden by values either
specified in environment variables or in the registry", the environment
variables first: "If none of those environment variables exist, then the
registry is examined next." Its list:

| override | environment variable | registry value | what it does to the call |
|---|---|---|---|
| additional browser arguments | `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` | `AdditionalBrowserArguments` | **appended** to Folio's arguments |
| user data folder | `WEBVIEW2_USER_DATA_FOLDER` | `UserDataFolder` | **replaces** the folder Folio passes |
| browser executable folder | `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` | `BrowserExecutableFolder` | **replaces** the runtime Folio would use |
| release channels | `WEBVIEW2_RELEASE_CHANNELS` | `ReleaseChannels` | which channels of the runtime are searched |
| channel search order | `WEBVIEW2_CHANNEL_SEARCH_KIND` | `ChannelSearchKind` | reverses the search order |
| a script debugger | `WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER`, `WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER` | none | pauses each WebView for a debugger; opens a named pipe to one |

The registry values live under `Software\Policies\Microsoft\Edge\WebView2\<name>`,
read first under `HKLM` and then `HKCU`, each a value named for the program:
first its Application User Model ID, then its executable's name, then `*`,
which applies to every WebView2 program and "cannot be used for the
`userDataFolder` option" (the same page). So a policy may be machine-wide or
the current user's own, and may name Folio alone — not necessarily the
administrator's. The page also warns that the debugger pipe together with
additional arguments may expose a program's WebViews "to 3rd party apps such as
debuggers". (The coordinator's brief named a channel-preference variable; the
page's names are the two in the table, and no other.) DESIGN §7.10 already
measured the arguments' variable reaching the browser's command line in this
product. An argument could add `--remote-debugging-port` or
`--remote-allow-origins=*` to an environment Folio means to have no endpoint;
a folder override defeats "each profile its own folder", and a Blank pane's
folder deletion would then delete the folder the override names. So:

- **The six environment variables are removed once, at process entry**, before
  anything can create an environment: the spare, the warm-up, a preview, a
  page and the test hosts that call the platform directly
  (`webview.rs:4499`). Every creation route requires that state, so a route
  reached before it is an error, not a silent success. No temporary removal
  and restoration around one call. The runtime reads them from Folio's
  process, so the agents' Blank environments are created without them too and
  get exactly the one argument above. DESIGN §7.10 used the arguments'
  variable to try browser switches in a test; that use ends with B1b. This is
  an entry-time change of Folio's own environment, consistent with
  `docs/plans/ENV-DOORS.tsv`, which governs reads: it adds no reader, no
  enumeration, no ledger row and no grammar exception
  (`docs/ARCHITECTURE-GUARDS.md`, *Environment doors*).
- **The registry's values are not Folio's to change**: Folio does not modify
  policy someone else owns. Before an environment is created, Folio reads the
  five values the page lists, under both roots and the three value names, and
  after creation it compares the environment's effective user data folder with
  the one it passed. **What it does with what it finds is open: the owner's
  packet Q4.** The default the tickets assume (the packet's recommendation):
  - **additional arguments** present: an agent's Blank environment is not
    created, and `browser_open` is refused with the reason; Folio's own
    panes and the person's open as before, and Settings ▸ Agents says that a
    policy on this machine adds browser arguments;
  - **a user data folder override**, or an effective folder that is not the
    one Folio passed: no Blank and no named profile opens (each depends on a
    folder of its own), with the reason; Folio deletes no folder it has not
    verified as its own;
  - **a runtime or channel override**: reported in Settings, not refused; the
    minimum runtime the ticket names (below) is checked against the runtime
    actually started, by its version string.
  If the owner refuses (document only, no check), every sentence of this note
  that says Folio's own environments have no endpoint, or that each profile has
  a folder of its own, gains "unless a policy on this machine says otherwise".

**Which environments have one** (Q34, ruled 2026-11-30, as Codex's review
changed it). **Only the environment of a Blank profile whose pane an agent
itself opened**, only while that pane lives, on the loopback address only, and
its port is told only to the agent that opened the pane. A Blank environment
holds one pane, so no other pane is reachable through its endpoint. Folio's own
environment never has one, so no preview, no person's own web pane and no spare
is ever reachable this way.

**A named (signed-in) profile gets no endpoint in 0.5.0.** An agent drives it
only through Folio's own browser tools (§5), which pass C5's door call by call.
The reasons, from the review: the DevTools protocol has no authentication;
loopback limits who can reach the port over the network, not which local
program connects; a card authorises one agent, not the other local processes
that could connect while the port is open; and a named profile's environment
is shared by every pane on that profile, which an endpoint would expose too.
Since no named environment ever has an endpoint, the person and an agent can
use one named profile at once without the options differing under one folder.

The endpoint's facts were measured on WebView2 runtime 158.0.4370.45, the
current Evergreen release (spike S-1, 2026-12-01): port 0, the file's place and
staleness, the loopback binding, the `Origin` refusal, and the shutdown below.
No older runtime was tested, and the product states no minimum runtime version
for this (the only floor it names, 125.0.2535.41, is the overlay scrollbars');
B1b's ticket names one and re-runs S-1 on it.

**Lifetime: the pane's close ends the whole browser.** The endpoint lives as
long as its browser process, and that is not always as long as its pane.
Windows an agent opened through the endpoint — Playwright's `newPage` or
`newContext`, an unhandled popup, the downloads bubble — keep the browser and
its port alive after Folio's last controller is closed: in one run for over two
minutes, the agent's page still listed, until a CDP `Browser.close` ended it
(spike S-1, 2026-12-01).

**The browser's identity is a process handle, kept from the start**
(revision (l), finding 3). A process id alone is no authority to end a
process later: once the browser has exited, the number can name another
program. So when the environment's browser starts, its owner opens a handle to
the process `BrowserProcessId` names, with the rights to wait on it and end it,
and checks it before keeping it: the process is alive, its executable is the
runtime's browser, and its creation time is recorded. That handle is kept until
the environment is cleaned. The kill goes **only through that handle**, never
through a later lookup of the saved number; if the identity could not be
established, there is no kill, and the close waits for the exit or reports the
browser as left running. A process identity carried across a restart (below)
is checked again before anything acts on it.

**The close, step by step.** When an agent's Blank pane closes, its
environment's owner:

1. **withdraws the endpoint** at once: no tool reply names it from this point,
   though the owner keeps the port and path privately until cleanup;
2. sends `Browser.close` over the endpoint (§8's WebSocket path), its
   connection and send counted inside the bound;
3. if the browser has not exited within a bound set at the ticket (a clean exit
   took 170–220 ms in S-1), ends it through the kept handle with
   `TerminateProcess` — which only **starts** the termination
   (<https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess>):
   neither its return nor the handle becoming signalled stands in for the next
   step *(2026-12-05, ticket 6c: a termination refused with
   `ERROR_ACCESS_DENIED`, which Windows also answers for a process already
   ending, counts as the browser's exit when the kept handle shows it ending or
   ended — signalled, or its exit code set — and stands, the browser left
   running, when the handle shows it still active; the error alone decides
   nothing.)*;
4. keeps the environment referenced until `BrowserProcessExited` fires — when
   the spike's host released it earlier, the event never arrived, as
   Microsoft's sample warns ("Release the environment only after the handler
   is invoked") — then drops the endpoint record and deletes the folder, which
   the user data folder page allows only after the session ends; a deletion
   that fails is retried, bounded, and then left to the next start's cleanup.

Each step is idempotent and records that it ran, so a close that fails or is
repeated at any step — before the CDP message, during it, before or after the
kill, after the exit, during the deletion — resumes from where it stopped.
`ProcessFailed` and `BrowserProcessExited` are not interchangeable: only the
exit authorises the folder's deletion.

An environment with no endpoint (Folio's own, a named profile's) closes as
before: its last controller closed, `BrowserProcessExited` awaited
(`webview.rs:205`), now through the environment's owner rather than a host. A
crash raises `ProcessFailed` and then `BrowserProcessExited` about 70 ms
later; the port stops answering and the folder can be deleted once the exit
has fired (S-1).

**One handler per environment event** (2026-12-05, ticket 6b; measured on the
clean Windows 11 guest, WebView2 runtime 158.0.4370.61). Taking **one**
`BrowserProcessExited` handler off an environment silences that event for every
handler on the environment, those added before and after it alike. Each pane
used to put its own handler on the environment and take it off in its close,
before the browser had exited, so the owner's watch never heard the exit: a
Blank's folder and record stayed, and a named profile stayed "running". So the
owner puts exactly one `BrowserProcessExited` and one
`NewBrowserVersionAvailable` handler on each environment it adopts and takes
them off only when the environment itself is let go of; the panes are its
listeners and hear both events through it (`crate::ExitWatches`). A pane's
close removes no handler.

**After Folio's own crash** (finding 4). S-1 measured the browser's close and
crash, not Folio being killed at each step of a close, so nothing here claims
that a Blank browser ends the moment Folio dies: an in-process timer cannot
promise that, and an operating-system mechanism that would (a job the runtime's
browser stays inside) is not established for WebView2 — a test at the ticket,
not a promise. What C4 promises is **cleanup at the next start**:

- before an agent's Blank environment is created, its owner writes a small
  **cleanup record** in Folio's data folder: the profile id, the folder, and,
  once the browser has started, its process id and creation time; the record
  is removed only when the folder is gone;
- at the next start, for each record whose Folio instance is no longer
  running: a browser still running is ended only if a handle opened then shows
  the same process id, the same creation time and the runtime's browser
  executable; then the folder is deleted, retried and reported if it cannot
  be; the record goes last;
- a folder of a Blank pane is deleted **only through its record**: the sweep
  never deletes a folder no record names, never one another running Folio
  instance owns, and never a named profile's;
- a `DevToolsActivePort` found during this is never an endpoint.

So "the endpoint does not outlive its pane" holds while Folio runs; after a
Folio crash it is **ended at the next start**, and the plan's wording says so.

**What Playwright gets** (spike S-2, 2026-12-01, Playwright 1.65.1). The
documented route (Playwright's WebView2 page, read 2026-11-30) is
`chromium.connectOverCDP("http://127.0.0.1:<port>")`, then
`browser.contexts()[0].pages()`: one default context holding one page, the
pane. Playwright warns that a CDP connection is "significantly lower fidelity
than the Playwright protocol"; that is the price of driving Folio's own pane
rather than a browser Playwright launched. On the pane's page `goto`, `fill`,
`click`, `evaluate`, `screenshot` (from an off-screen window too),
`setViewportSize`, `goBack`, `reload`, request interception (`page.route`) and
tracing work. **Every navigation of the pane** started over CDP raises the
pane's `NavigationStarting` and so passes the navigation gate; a cancelled one
fails in Playwright with `net::ERR_ABORTED` and the page stays where it was.
`setContent` replaces the document without a navigation, so the gate never
sees it; the new content keeps the page's origin. `bringToFront()` resolved
without taking the foreground in the spike's harness; it is checked again with
Folio's own window at the ticket.

What the pane's host does not see (S-2):

- `context.newPage()` and `browser.newContext()` open **new browser windows**
  of the runtime, visible on the desktop, and raise no `NewWindowRequested` and
  no `NavigationStarting` in Folio: their navigations pass no gate, and Folio's
  focus rule and window ownership do not reach them. `newContext` is a fresh
  in-memory context with no cookies; `newPage` shares the pane's context.
- Under Playwright's default connection a **download** raises no
  `DownloadStarting`, so Folio's cancel never runs: the file is saved into
  Playwright's own artifacts folder, and the runtime shows its downloads bubble
  as a window of its own. Connected with `noDefaults: true`, Folio's cancel
  holds; that option is the agent's choice, not Folio's. Spike S-8 measured
  why, and what Folio does about it (*Downloads under a CDP client*, below).
- `browser.close()` on a CDP connection only disconnects: the pane's page, the
  endpoint and the pages `newPage` opened stay up.

**The CDP road is the agent's own disposable browser** (recommended in
revision (j), with revision (l)'s narrower guarantees, finding 7; **open: the
owner's packet Q3**, and the tickets assume this recommendation). Folio states
its guarantees for what it hosts, and names the rest as the agent's:

- **Folio gates the pane's own navigations**: the `NavigationStarting` events
  of the pane's own view, which is what S-2 showed every CDP-started
  navigation of the pane raising. It does not mediate the protocol's other
  actions — `setContent`, script, input — nor anything in windows the agent
  opens itself through the endpoint, which are the agent's own. Folio's focus
  rule and window ownership likewise reach the pane's view only.
  *As built (2026-12-06, T-05-MCP-PANE-TOOLS' guest run):* the gate on an
  agent's pane is the browsing rule a person's browsing seat has — a web
  address passes, a `file:` or browser-internal address is refused — and once
  the pane leaves the host's blank page it rests browsing. Until then the
  product had refused every navigation of the agent's own page that Folio had
  not minted, which is not what this sentence says; the two-agent acceptance
  is measured under the gate as built.
- **The Blank profile starts with none of the person's sign-ins** (a
  `newContext` is emptier still). That is how it is created, not a lock: what
  the agent signs into there afterwards is its own doing, and Folio does not
  claim it can never hold a credential.
- **Folio ends them all with the browser** when the pane closes, or at the
  next start after a Folio crash (the lifetime above).
- **No download kept in an agent's Blank pane** (rule A, the coordinator's
  ruling of 2026-12-03, on spike S-8; revision (m); revised 2026-12-05 on
  ticket 20's guest run and Codex's review). Every download Folio is told of
  is cancelled and no downloads bubble opens; a file a client's own download
  behaviour lets land first is deleted when Folio is told of it; a download
  whose answer Folio's lost connection took has an outcome unknown to Folio.
  How, and the
  one contract this comes to, is *Downloads under a CDP client* below. The
  per-pane download folder is not offered in 0.5.0 (rule B, open).
- **The wording.** Settings ▸ Agents (V9b) and the `browser_open` reply say
  what the gate covers: the pane's own navigations are checked by Folio;
  windows an agent opens itself through Playwright are the agent's own
  browser, not checked, and closed with its pane.
- **If the owner refuses the recommendation**, raw CDP cannot stay exposed
  under stronger words. The alternative the evidence note names — Folio
  holding its own CDP session and closing every target that is not its pane —
  is untested and reactive: it would not prevent a navigation or a focus
  change before it acts (a download is the one action such a session was
  measured to stop first, S-8 below), and it would take from the agent the windows
  Playwright's own calls open. It would need its own design, review and
  evidence first; until then no endpoint is offered, and on Windows an agent
  drives its Blank pane through Folio's browser tools only.

**Downloads under a CDP client** (spike S-8, 2026-12-03, runtime
158.0.4370.45, Playwright 1.65.1; revision (m)). Three triggers were measured,
each from a user gesture in the pane: a navigation to an attachment, an
`<a download>`, and a `fetch` turned into a blob and saved through
`<a download>`. What was observed:

- **Folio's handler today cancels every download, but is not always raised.**
  `DownloadStarting` is added on every web view and calls `SetCancel(true)`
  unconditionally (`webview.rs:2738`); raised, it stops all three triggers at
  0 bytes. It is **not raised at all** while any CDP client has set a download
  behaviour other than the default through `Browser.setDownloadBehavior` —
  which Playwright's default connection does on connect (`allowAndName` into
  its own artifacts folder). The file is then written where that client says.
- **The setting is one per browser, and the last caller wins.** It is not per
  connection and has no lock: a client that connects after Folio set a
  behaviour replaces Folio's, and Folio's next call replaces the client's;
  the client can always undo Folio's setting. When the connection that made
  the current setting closes, the browser returns to the default (the
  handler), not to an earlier caller's value. `Page.setDownloadBehavior`
  (deprecated upstream) shares the same slot and offers nothing more.
- **The host itself cannot set it.** The host's own DevTools call
  (`CallDevToolsProtocolMethod`) is refused both methods with "Not allowed".
  The profile's `DefaultDownloadFolderPath` is ignored once a client has set
  a behaviour, so it does not hold against one.
- **Folio's own connection is told of every download, and can stop it.** A
  CDP connection of Folio's to the endpoint, opened with
  `Browser.setDownloadBehavior { behavior: "default", eventsEnabled: true }`,
  receives `Browser.downloadWillBegin` for every download in that browser,
  whoever set the behaviour since and after such a client disconnects; in the
  default state the event arrives before the host's `DownloadStarting`.
  `Browser.cancelDownload` sent from that event stopped all three triggers at
  0 bytes, with no bubble and no change of foreground, while a Playwright
  client with its default connection held the behaviour — a 64 MiB file
  included; Playwright reported the download as cancelled. Since the session
  asks for `default`, it leaves the handler in charge whenever no client has
  set anything.
- **The downloads bubble takes the foreground.** A download no one handles
  opens the runtime's downloads bubble, which becomes the foreground window;
  closing it from the host 4–11 ms later does not give the focus back, which
  then lands on the host's own never-activated window. Only `SetHandled(true)`
  in a raised `DownloadStarting`, or a cancel over CDP before the download
  starts, keeps the bubble from opening.
- **Where a file lands when nothing decides.** With no handler and no
  behaviour set, a download is saved in the account's Downloads folder, or in
  the profile's `DefaultDownloadFolderPath` when that is set; no save-as
  prompt opens, only the bubble.
- **A page in the pane cannot read `/json/list`** or `/json/version`: the
  endpoint sends no `Access-Control-Allow-Origin`, so a page's `fetch` fails
  and a `no-cors` one is opaque.

**The rule for 0.5.0** (rule A; the coordinator's ruling of 2026-12-03). The
tickets named are the 0.5.0 ticket plan's
(`trace/tickets-05/00-PLAN-05-TICKETS.md`, the coordinator's records): 6, the
web environments; 20, the agent's Blank endpoint; 25, Folio's browser tools.

- **An agent's Blank pane cancels every download Folio is told of.** Its handler cancels,
  as today. Folio also holds its own CDP connection to that browser, opened
  with `{ behavior: "default", eventsEnabled: true }` once the endpoint
  answers and **before the endpoint is told to anyone**, kept until
  `BrowserProcessExited`, and it sends `Browser.cancelDownload` for every
  `downloadWillBegin` it is told of. So a client that sets `allow` or
  `allowAndName` has each download cancelled, and one its own behaviour lets
  complete first is deleted (below). Folio never sets `allow` or `allowAndName` itself (that switches
  the handler off and brings the bubble back). It is the same connection that
  sends `Browser.close` at the pane's close (§8).
- **If a download completes anyway** — the cancel racing the file, which the
  spike could not provoke on loopback and ticket 20's guest run measured as
  common under Playwright (below) — Folio sees
  `downloadProgress` `completed` with its `filePath`, deletes that file and
  reports it in the action log.
- **Measured on a clean guest, 2026-12-05 (ticket 20's evidence run; runtime
  158.0.4370.61, Playwright 1.65.2 over `connectOverCDP`):** the race is not
  rare. A CDP client's own `Browser.setDownloadBehavior` — Playwright sets one
  on every context it attaches to — has the file written before WebView2's
  cancel acts: in five runs of two agents at once, 6 of 10 anchor downloads
  landed in Playwright's artifacts folder (ticket 6's `BlankDownload::Landed`)
  and 4 were cancelled outright; every landed file was deleted by Folio's
  recovery (`deleted: Ok`) and the download then reported cancelled, and
  Playwright's own `download.failure()` said it completed. The reply's
  sentence says this (the coordinator's ruling of 2026-12-05): "Downloads in
  this pane are cancelled; a file that lands first is deleted." A landed file
  is not a reason to close the pane while Folio deletes it.
- **Where a download no cancel reached lands: inside the Blank's own folder**
  (the coordinator's ruling of 2026-12-05, ticket 20). The same guest run
  found ticket 6's case 9, Folio's own connection lost, leaving a 1.2 MB file
  in the account's Downloads folder on every run: with the connection gone,
  nothing cancels a download in a browser context the agent made, and the
  browser's default folder was the account's. In its first controller's
  completion, before the keeper identifies the browser (so before any
  endpoint can be told), an agent's Blank now sets its profile's
  `DefaultDownloadFolderPath` to `<the Blank's folder>\Downloads`
  (`blank_downloads_folder`); an endpoint claim is published only once that
  held (`EndpointNow::downloads_inside`). Such a download then lands there and
  goes with the folder; the account's Downloads folder is never written. Rule
  A's cancel stays the first line; a CDP client's own download path still
  wins over the profile's (S-8), and then the client's own folder applies.
- **If Folio's connection is lost** while the browser runs, the rule no longer
  holds, so the pane is closed as above (the whole browser ended) and the
  agent is told why. This is the note's choice, for ticket 6's review.
- **Every other pane keeps today's behaviour**: Folio's own panes, a person's
  browser pane, and a named profile an agent drives through Folio's own
  browser tools (ticket 25) have no endpoint and so no client; the handler
  governs alone and cancels. Ticket 25 may later offer a download through
  `SetResultFilePath` and `SetHandled(true)`, never by leaving one unhandled.
- **The per-pane download folder** (ticket 20's) becomes **rule B, a later
  rule, open (2026-12-03)**: downloads into a folder inside the pane's user
  data folder, deleted with it. It waits until a filtering proxy in front of
  the endpoint or an engine change lets Folio keep that folder authoritative;
  on S-8's facts a client's own setting always wins over it.
- **One contract** (the coordinator's rulings of 2026-12-05 on Codex's two
  reviews of ticket 20; it supersedes every absolute wording above and below).
  Rule A cancels every download Folio's own connection is told of. A file that
  lands first is deleted, and reported, when Folio is told where it landed.
  With the browser's default behaviour that place is inside the Blank's own
  folder, which goes with the folder whatever Folio heard. A download whose
  cancel Folio's lost connection left unanswered is reported as one **whose
  outcome is unknown to Folio** (`BlankDownload::OutcomeUnknown`): Folio names
  no owner for it, because a client's `Browser.setDownloadBehavior` is not told
  to Folio's session, and deletes no file for it. Under the default behaviour
  such a file lands in the Blank's folder and is removed with it; a file the
  client redirected with `allow` or `allowAndName` stays where the client put
  it. The browser is closed and the Blank's folder removed as for any loss. The reply says
  exactly this: "Downloads in this pane are cancelled; a file that lands
  first is deleted. A download you redirect yourself through this endpoint is
  yours."
- **Endpoint-free panes, as the engine does it** (2026-12-06, ticket 25's guest
  runs on the clean Windows 11 guest, runtime 158; Codex's review of the
  ticket). With no client attached, the handler governs alone and cancels, and
  three facts qualify "no file" and "every trigger raises the event":
  - **A cancelled download can leave the engine's intermediate for a moment.**
    Chromium writes a `<guid>.tmp` into the account's Downloads folder before
    the cancel reaches it; it was there at the moment of the check in some
    runs and gone by the next listing in every run. No file ever lands under a
    download's own name. What the contract promises for an endpoint-free pane
    is that nothing is kept: the probe asserts the intermediate is gone once
    the profile's browser has exited, not that the folder is never touched.
    (§3's stronger statement — that a download lands only inside the Blank's
    own folder — is the endpoint Blank's, whose download folder is set.)
  - **A second download from the same page without a person's gesture is
    denied silently.** It meets Chromium's multiple-downloads permission, which
    the pane's permission handler denies: no file, and no `DownloadStarting`
    to count.
  - **A blob saved through an `<a download>` made by the page's own click
    handler, clicked by the tools' script event, raised no `DownloadStarting`
    and wrote no file** — the handler's click carries no person's activation.
    This is an observation, kept out of the automated pass: an event that
    never comes cannot end a test's wait.

**Focus.** The pane does not take the keyboard focus from the person, whatever
the page or the protocol asks. A focus change inside the page stays inside the
page; Folio's window focus moves only for a person's press. The downloads
bubble is the one runtime window S-8 saw take the foreground; rule A keeps it
from opening in an agent's Blank pane, and the handler's cancel keeps it from
opening elsewhere. The agent's own windows above are outside this rule;
whether they take the foreground when they open is checked at the ticket.

## 4. macOS: isolation without a debugging protocol

WKWebView has no protocol Playwright can attach to. What macOS gets:

- **A data store per profile** (spike S-3, 2026-12-01, macOS 26.6.2 with the
  26.5 SDK). `WKWebsiteDataStore(forIdentifier:)` and
  `remove(forIdentifier:)` are available from macOS 14 by the SDK's
  annotation, the product's minimum (`packaging/macos/README.md:85`–`87`). A
  store is keyed by a **UUID**, not a name, and its data lives under
  `~/Library/WebKit/<bundle id>/WebsiteDataStore/<uuid>/`, apart from the
  default store Folio uses today. Cookies are isolated between two identifier
  stores, the default store and a non-persistent store, and an identifier
  store's cookies persist across processes. Removal fails with "Data store is
  in use" while any WKWebView uses the store, and opening a removed UUID again
  silently creates a new, empty store. So:
  - the profile's record in `browser-profiles.json` holds the store's UUID,
    which Folio generates; the profile's name is Folio's label (§2);
    *(2026-12-05: the record is `settings.json`'s, as ticket 10 built it —
    `browser.profiles[].store`, schema 46, minted when the profile is added
    and written only on a Mac)*;
  - a named profile is removed only after every view on it is gone; an "in
    use" answer is a refusal with its reason, and the UUID is forgotten once
    removal succeeds;
  - a Blank profile is a store with a fresh UUID, removed at pane close once
    its view is released (isolation was measured between identifier stores,
    not between two non-persistent stores);
  - ~~the start's sweep compares `fetchAllDataStoreIdentifiers` with the
    profile list and removes the identifiers no profile and no open pane
    owns.~~ **Corrected 2026-12-05 (ruling Q1):** the start's sweep removes
    only what records name — a Blank's store whose cleanup record
    (`Folio/BrowserProfiles/Blank/<id>.record`, written before the store is
    first made) names a Folio that has exited, then the record; a named
    profile's store whose record is marked `Removing` is removed by the
    deletion's own road, begun again at the start. An identifier no record
    names is **counted and left**, and logged by count, never by UUID: one
    store area is shared by every Folio data folder on the Mac, and a removal
    reaches across processes, so such a store may be another Folio's. The
    listing is asked only after a WebKit object exists: as the process's first
    WebKit call `fetchAllDataStoreIdentifiers` crashes it (SIGSEGV in
    `WTF::RunLoop::dispatch`, macOS 26.6.2, 2026-12-05).
  - **The order a store is removed in** (measured 2026-12-05): WebKit refuses
    with "Data store is in use" while a view of this process is alive on the
    store, and with "… (by network process)" while the store object is alive
    or died in the same turn — a view is released when its autorelease pool
    drains, at the end of the AppKit event that closed it, not when the
    reference is dropped. So a closed page's view and store object are held
    weakly, the removal is asked on a later turn once both read empty, and a
    refused answer is asked again a bounded number of times (three) before the
    store is left: a Blank's record stays for the next start's sweep, a named
    profile's deletion says its folder could not be deleted. A removed UUID is
    refused for the rest of the process, so it is never opened again.

  **Not yet established**, so open items for B1b's macOS ticket: the API was
  run on macOS 26 only, not on 14; and page-level storage (`localStorage`)
  could not be exercised from an ssh-launched process, so its isolation is the
  ticket's in-app test. *(2026-12-05: `localStorage` isolation between two
  named profiles and Folio's own is the ticket's in-app test
  (`crates/bt-platform/tests/macos_browser_stores.rs` ①). macOS 14 itself is
  still not run — the stated gap, accepted under ruling Q3: the capability
  asks the class at run time whether the three selectors answer, so a Mac
  before 14 offers no profile but Folio's own.)*
- **Folio's own browser tools**, through MC1 (§5), implemented over WebKit's
  script evaluation and snapshot calls. They are the same tools Windows offers,
  so an agent written against them works on both.
- **No endpoint.** A Playwright skill on macOS keeps launching its own browser.
  What Folio can do for it is MC2's: host Playwright's MCP server for that agent
  with `--user-data-dir` pointing at a folder of its own, so two agents' skills
  still do not collide (Q33, ruled 2026-11-30). Folio ships no Chromium and
  launches none itself.
- **What that route does not do** (stated at the review's request). It does
  not attach Playwright to Folio's WKWebView panes: the hosted server drives a
  browser Playwright launched, in its own windows. It does not redirect an
  arbitrary Playwright script an agent runs by itself; only the agent's calls
  through Folio's hosted server are isolated this way. Safari's WebDriver is
  not a route either: it allows one attached session at a time and drives
  Safari's own windows, not a WKWebView inside another program.
- **Verified at the ticket:** the pinned Playwright MCP release's profile and
  browser options (the user-data-folder and isolation flags as that release
  spells them), its browser installation and its shutdown with the agent's
  session (§10, S-7).

## 5. The surface: the CLI and the MCP tools

Both are adapters of one domain API (T1). A call from a pane carries that
pane's tool credential (T2), which names the caller (C6). The endpoint is handed
**only** to the agent that asked for the pane, in the reply to its call. Folio
puts it in no environment variable, writes it into no file of its own and logs
it in no line; the runtime's own `DevToolsActivePort` (§3) is the one file
that holds it, and Folio does not copy it anywhere.

| tool (MCP) | CLI | what it does | card (C5) |
|---|---|---|---|
| `browser_open` | `folio browser open [--profile <name>] [--json]` | opens a browser pane in the caller's tab, unfocused; returns the pane's id and, on Windows and for a *Blank* profile only, `http://127.0.0.1:<port>` | *Blank*: none. A named profile: asked, naming what the agent gets (no endpoint) |
| `browser_list` | `folio browser list [--json]` | the caller's browser panes, their profiles, their addresses (a Blank pane's endpoint, to the agent that opened it) | none |
| `browser_close` | `folio browser close <pane>` | closes one of the caller's browser panes | none |
| `browser_navigate` | — | loads an address in one of the caller's panes, through the navigation gate | none |
| `browser_read` | — | the page's text, or its accessibility outline, bounded, in C6's untrusted envelope | none |
| `browser_screenshot` | — | a picture of the page, through `CapturePreview` on Windows (`webview.rs:3398`) and WebKit's snapshot on macOS | none |
| `browser_act` | — | click, type or press in the page, by an element the last `browser_read` named | none, except on a profile marked *Ask before acting* |
| `browser_propose` | — | on a profile marked *Ask before acting*: describes one action (post, reply, like) and the element; Folio shows a "needs you" card with the description and a picture, and on Allow performs it | every time (Q35) |
| — | `folio browser profiles` | the named profiles, for the person | — |

On Windows the tools after `browser_close` are implemented over WebView2's own
calls, not over the debugging port, so they work in an environment without an
endpoint — which every named profile's is in 0.5.0 (Q34).

*(2026-12-06, ticket 25's rework of Codex's review: the element and the page an
act is on.)* A read's elements are kept by the page tools' script **as the
nodes themselves**, in Folio's own world for the document it read — never in
the page, whose scripts do not share that world — under the read's token, with
what an act on each depends on: where a link goes, the form that owns it and
that form's own four settings, and each frame's document and address. An act,
and a proposal's Allow, acts only on **that node**, and only if, in the task
that acts, it is still connected and in its document, visible as the browser
says (`checkVisibility`), its tag, role and name unchanged, going where it went
and owned by the form that owned it, every frame up to the top still holding
the document it held at the address it had, and the top document still at the
read's address; otherwise nothing is done (what this promises, and what it
does not, is §6's *What the card guarantees in 0.5.0*). So a row removed under a read never lets its identical twin
stand in for it, a reload of the same address — another document, another
world — acts on nothing read before it, and a page moved within its document
to another address refuses. A proposal's element is kept the same way under a
token of its own, found again where the picture shows it before its card is
raised, and its card offers *Allow* only while its own picture — kept under
its own call, never found by its pixels — is drawn under its record.

*(2026-12-05, ticket 25, the coordinator's ruling 2 on its §1: the classes.)*
On a named profile `browser_read` and `browser_screenshot` are *read*,
`browser_navigate` and `browser_act` are *operate* — an Allow holds for the
pane it opened or acted on (the MCP note §5's table, "read, operate (read,
click, type)", and the grant door's lifetime as ticket 22 built it) — and
`browser_propose` is a *write* with its execution record, asked every time.
The ticket's brief said *write* for navigate and act too; as a write, every
click on an unmarked named profile would be a card of its own, against this
table's "none, except on a profile marked *Ask before acting*". On a Blank
nothing is asked but `browser_propose`, which is asked every time there too.
The tools reach only the caller's own browser panes (those it opened); a
person's own pane is reached by none.

## 6. Profiles and their door

The door is C5's (the MCP note, §5). For the browser:

- **Blank** opens for any agent without a card.
- **An agent's Blank pane is not saved** (the coordinator's ruling 9 on ticket
  20, 2026-12-05). Its page puts no row in the tab's switcher and is never
  written into the session's layout: after a restart its slot comes back as an
  empty preview pane, and its page, its profile and its endpoint do not. When
  its opener's run ends the pane stays, moved to a fresh Blank of the person's
  with no endpoint, and no tool reaches it again (ruling 5).
- **A named profile** raises a card: *Codex in "api" wants to use your browser
  profile "school Canvas" through Folio's browser tools: read its pages, click
  and type in them, signed in as you.* Allow · Deny · Always allow. The agent
  gets no debugging endpoint for it in 0.5.0 (Q34, §3). *Always allow* is
  recorded under the key of Q35 (the agent program, its canonical configuration
  root, the profile's stable id and the operation class), listed in Settings ▸
  Agents ▸ *Authorised*, and ends with Revoke there; a revoke ends the access in
  flight: the profile's panes that the grant opened for that agent close, its
  calls not yet sent are cancelled, and one already sent is reported as
  cancelled with its effect possibly done (below).
- **A later opt-in, not 0.5.0.** If a named profile's endpoint is ever offered,
  its card is this design, marked so: *… It will have full control of that
  browser, its sign-ins included, and so will any program on this computer
  that connects while it is open.* It needs its own review first, for the
  reasons in §3.
- **The master switch** *Signed-in profiles are always allowed* is off by
  default, and turning it on is the person's statement, not a hidden default.
- **Ask before acting, on every route** (Q35, ruled 2026-11-30). Raw control
  through a debugging endpoint cannot be told apart: a click that posts and a
  click that scrolls are the same message. So Folio keeps "a social site's
  write raises a card first" by performing every action on a signed-in profile
  itself: a named profile has no endpoint, so its only actions are
  `browser_act` and `browser_propose`. A profile marked *Ask before acting* —
  the default when the person names it as a social site — is read freely
  through `browser_read` and `browser_screenshot` and acted on only through
  `browser_propose`. A flag on a profile cannot follow a navigation, as the
  review notes, so the check is also made on the page's site at the moment of
  each `browser_act`: on a site the person has listed as social, on any named
  profile, `browser_act` is refused with *use `browser_propose`*. The same rule
  binds a hosted server's tools (the MCP note §5), and neither the master
  switch, a grant nor a server's `readOnlyHint` lifts it. A Blank profile
  starts with none of the person's sign-ins, which is the premise for leaving
  it out of this rule — not a promise that it can never hold one (§3). That is
  the owner's rule of 2026-11-03, enforced where Folio performs the action, and
  said where it cannot be: in an agent's own windows on a Blank browser (§3)
  and inside a hosted server's own code (the MCP note §5), Folio cannot tell a
  post from a scroll.
  *(2026-12-06, ticket 25's rework of Codex's review: "read freely" as built.)*
  An open on a profile marked *Ask before acting* or *Social sites* is asked
  every time, and its Allow holds for the pane it opened for *read* —
  `browser_read` and `browser_screenshot` run without another card — while
  each act is asked again. A social mark makes every call on the profile but a
  read social. When an agent's run hands a named pane to the person (ruling 5)
  the grant door lets go of it as of a closed pane, so no later revoke closes
  the person's pane; a revoke that does close a pane ends every call on it —
  a read, a proposal waiting on its card or still being prepared — whatever
  key it waits under.
  *(2026-12-05, ticket 25, the coordinator's ruling 1: the list as built.)*
  The sites the person has listed as social are `settings.json`'s
  `browser.social_sites`, a list of host names matched by the page's host or
  any subdomain of it (lowercase ASCII, no public-suffix list), shipped with a
  seed (xiaohongshu.com, douyin.com, weibo.com, zhihu.com, bilibili.com, x.com,
  twitter.com, facebook.com, instagram.com, threads.net, tiktok.com,
  youtube.com, reddit.com, linkedin.com, mastodon.social) that goes to the
  owner for approval; 0.5.0 has no editor for it but the file (ticket 26 or
  0.5.1). The page's site is the address the host holds for the pane at the
  moment of acting, never what a page script says; and the script that acts
  checks, in the same task, that the page is still at that address.
- **Frozen on the card.** A `browser_propose` card is rendered from the
  proposal's execution record (the MCP note §5, revision (l)): the profile, the
  pane and its page's address and frame, the element, the action and its text,
  and the picture. What runs is that record. If the page has moved on when the
  answer comes (another address or frame, the element gone or changed), the
  action is refused and the agent proposes again. The picture shows the page;
  it cannot prove what the site does with the action afterwards.
- **What the card guarantees in 0.5.0** (2026-12-06, the coordinator's ruling
  on Codex's fourth review of ticket 25 — the contract narrowed, under the
  owner's rule *不防人*: Folio builds no security boundary against a hostile
  page). `browser_act` and an allowed `browser_propose` act on **the kept
  element and its document**, and on nothing else: the node the read (or the
  proposal) kept, still connected, in the document its frame held at the
  read, visible as the browser says, with its tag, role, name, link and form
  owner unchanged. A page that reacts differently to the click — a handler
  that changes where its form sends, an overlay drawn after the picture, a
  slot or a motion that moves what is shown — is the page's doing, and outside
  the promise. Within it:
  - **One submission per act.** A click on a submit control is that control's
    own `click()`: the browser's one submission with it as the submitter, and
    no second from Folio. `submit: true` is for a field: after the field's own
    events, Folio looks its form up again, compares that form's own four
    settings (where it sends, how, its encoding, its target — each read through
    the browser's own getters, field by field) with the read's, and sends it
    with `requestSubmit()` and no submitter. `submit: true` is for a field
    only — an input that is no button of any kind, a text area, a select —
    that a form owns; anything else with `submit: true` (a submit control, a
    `type=button` or reset button, an element that is no field) is refused
    `not_supported` before any card is prepared and before any click
    (Codex's fifth review, P1-b).
  - **The picture's outline.** A proposal is located by the element's box,
    clipped by each frame it is in and mapped out through each frame's plain
    scale; one hit test at the box's centre must find the element (or what it
    holds) — something else there is refused `obscured`. An element placed
    through a slot, or in a frame whose element or any ancestor of it is placed
    by anything but a positive axis-aligned scale (a rotation, a skew, a
    negative or 3-D scale, the `rotate` property or a motion path), is refused
    `not_supported`; a frame the browser says is not visible (an `opacity: 0`
    one, say), or an element wholly outside the viewport, `not_visible`. The
    individual `scale`, `rotate` and `translate` properties are read with the
    matrix, each split into its top-level components (a `calc()` is one): a
    `scale` with a depth other than 1, any `rotate`, a `translate` in depth are
    refused `not_supported` (Codex's fifth and sixth reviews). The
    card's ring is drawn inset, inside the box. **The same check runs in the
    task that acts** — a direct `browser_act` (its element brought to the
    centre of the view first, at once and not smoothly, so the check sees it
    where it landed) and a proposal's Allow (where its card showed it,
    unmoved) —
    so an act whose centre hits something else is refused `obscured`, and
    nothing is clicked (P1-a). Each of the three words reaches the agent as
    itself: `obscured`, `not_supported`, `not_visible` (P2-c). **What a slot
    check cannot see:** a light-DOM element projected through a *closed*
    shadow root has no `assignedSlot` the page's scripts can read, so Folio
    cannot tell it is slotted; such content is treated as ordinary light DOM
    (its box and its centre hit test still apply).
  - **One agent navigation per pane at a time.** A `browser_navigate` asked
    while the pane's agent navigation — or `browser_open`'s first load — is on
    its way is refused `busy`. Each is answered by its own navigation's end,
    never by another's (but for the Windows attribution window below), and
    nothing is matched by address. On Windows,
    WebView2 raises a navigation's start after `Navigate` returns (measured on
    runtime 158, every time), so the agent's navigation is the first
    main-frame start after the call (a start inside the call would be taken
    too; a frame's start never is). A navigation the page itself starts in
    the instant between the host's call and the engine's start is taken for
    the agent's, and since the engine reports the host's own call as
    user-initiated, so is a person's click in that instant; Folio accepts
    this because `busy` guarantees one agent navigation in flight and the
    host's `Navigate` cancels any page navigation then pending (the
    coordinator's ruling of 2026-12-06, option (a)). On
    macOS it is the handle of the load the host issued (or parked until the
    third door stands). The pane closing, or its controller changing, also
    answers it — `uncorrelated` when the engine never began it; a navigation
    the page starts never does, but for one taken in the Windows attribution
    window above. Every other end is terminal too (Codex's fifth and sixth
    reviews): a host navigation whose address differs from the page's only in
    its fragment, for which WebView2 raises no start, is answered when the
    engine says in so many words that the address changed with no new
    document — the page is there, the same document; a new document's ask is
    never answered by the old page moving its own fragment, and no word (no
    arguments, a getter that failed) settles nothing. An engine failure — the
    `Navigate` call's own, a rewrite's substitute the engine refused or that
    had no view to be asked on, a WebKit load with no handle, rules that would
    not compile while a load waited — answers it failed, with the engine's
    words, and fails a first open the same way. A person's navigation of the
    pane that the door admits, while the agent's is on its way, answers it
    `interrupted` (a refused one replaces nothing: the agent's goes on), and a
    number still waiting is said displaced, never overwritten. The engine's
    navigation ids are its controller's: a controller the host has moved past
    touches none of the host's numbers, even with an id the next one reuses,
    and a new controller starts with none.
  - **Names.** An element's name is computed once per answer, under a budget
    of its own (the nodes its text walk visits, the characters it keeps), and
    the same name is the outline's, the fingerprint's and the one shown; a
    name, a list of label ids or a text cut short sets `truncated`. The name's
    walk is charged for every node it crosses (comments included); an
    element's labels are found within a bound — the label around it, and,
    when it has an id, those whose `for` names it, at most sixteen and more
    said cut — and never through the browser's live `labels` list, whose
    length alone can walk the whole document for a control with none; a text
    node cut before its whitespace is collapsed says so (Codex's fifth and
    sixth reviews).
- **The grant's lifetime and revoke** follow the MCP note §5: Allow on a named
  profile holds for the pane it opens (open: the owner's packet Q9), and a
  revoke stops new calls, cancels those not yet sent and closes the panes the
  grant opened for that agent, wherever they have moved; an action already
  sent to the page is reported as possibly done (open: Q10).

## 7. Security notes

- **The debugging endpoint is a full-control door to that browser.** It has no
  password: the DevTools protocol has no authentication, and Folio does not own
  the socket, so it cannot add a per-pane token in front of it. The pipe form of
  the protocol (`--remote-debugging-pipe`) needs the handles of the program that
  starts the browser, and WebView2 starts its browser itself. While it is open,
  any program on the machine can connect to the loopback port, including a
  program of another account on the same machine.
- **So the endpoint is narrow in four ways** (Q34, ruled 2026-11-30): only for
  a Blank profile whose pane an agent opened; only for the pane's lifetime;
  loopback only, on a random port; and its port told only to the opening agent.
  What stays exposed, and is accepted: while it is open, a local program that
  finds the port can drive that one pane's page, which holds no sign-in of the
  person's.
- **No named profile has one in 0.5.0.** A named profile with an endpoint would
  expose its sign-ins to whoever connects, and to every sibling pane on that
  profile; a card cannot authorise the other local processes. The "full
  control … its sign-ins included" card (§6) is kept as the design of a later
  opt-in, not offered in 0.5.0.
- **A page's WebSocket is refused**: no `--remote-allow-origins`, so a
  WebSocket with any `Origin`, loopback and `null` included, is refused with
  403, and a foreign `Host` gets 500 (spike S-1, §3). That is the measured
  behaviour and no more: it is not authentication, a local program sending no
  `Origin` is let in. A page's plain HTTP read of `/json/list` or
  `/json/version` fails too: the endpoint sends no
  `Access-Control-Allow-Origin` (spike S-8, 2026-12-03).
- **Downloads in an agent's Blank pane are refused** (rule A, §3): the
  handler cancels and Folio's own CDP connection cancels every download it is
  told of; a file a client's `Browser.setDownloadBehavior` lets land first is
  deleted, and a download whose answer a lost connection took has an outcome
  unknown to Folio (§3, *One contract*).
  Whether a client can stop Folio's connection from receiving events was not
  tested; CDP gives one session no command over another's attachment (read,
  not measured). A lost connection closes the pane (§3).
- **Overrides from outside**: Folio removes the six WebView2 environment
  variables at its process entry, so an inherited variable cannot open an
  endpoint on Folio's own environments. A registry policy that adds arguments
  or moves the folder is not Folio's to change; Folio detects it and (the
  owner's packet Q4's default) refuses the profiles it would defeat, with the
  reason (§3). Without that check, the guarantee would read "unless a policy
  on this machine says otherwise".
- **It does not outlive its pane while Folio runs.** Windows an agent opened
  through it keep the browser and the port alive after the pane's controller
  closes (S-1), so the pane's close ends the whole browser: `Browser.close`,
  then the process ended through its kept handle if it has not exited within
  the bound. After a crash of Folio itself, it is ended at the next start
  (§3).
- **What the gate covers.** Folio's navigation gate covers the pane's own
  navigations. It does not mediate every CDP action, and windows an agent
  opens itself through the endpoint are not gated (spike S-2); they are the
  agent's own disposable browser on a profile that starts with none of the
  person's sign-ins, and the wording says so (§3).
- **Chrome's 2025 change** (`--remote-debugging-port` refused for Chrome's
  default data directory, to stop cookie theft after app-bound encryption;
  Chrome's note of 2025-03-17) concerns Chrome's own default profile. WebView2
  folders are never that directory; the reasoning is the same one this note
  applies to named profiles.
- **Not a sandbox.** An agent already runs code as the person (WB §6: no string
  in this product may imply containment). A profile keeps an agent's browsing
  apart from the person's sign-ins and from other agents; it does not keep the
  agent from the machine. The house's ruling that a preview is not a security
  boundary (mem:preview-is-not-a-security-boundary, 2026-09-21) applies
  unchanged: Folio's own environment shows what a browser would.

## 8. The zero-dependency rule

Nothing is added to `Cargo.lock`. WebView2's calls are the crate already used;
reading `DevToolsActivePort` is a file read; the port check is a GET, both
through WinHTTP. **Folio's own CDP connection** to an agent's Blank browser
(§3, revision (m)) is one WinHTTP WebSocket held from before the endpoint is
told to anyone until `BrowserProcessExited`: it sends
`Browser.setDownloadBehavior` once, receives `Browser.downloadWillBegin` and
`Browser.downloadProgress`, sends `Browser.cancelDownload` for each, and at
the pane's close sends `Browser.close`; its receive loop runs off the COM
thread, bounded per message. **The features are already on** (revision (l), finding 10):
`Win32_Networking_WinHttp`, `Win32_Foundation` and `Win32_System_Threading`
(`crates/bt-platform/Cargo.toml:1029`, `:1040`, `:1168`), and the `windows`
0.62.2 bindings in the lock file carry WinHTTP's WebSocket upgrade, send,
receive and close; no other feature or package is needed. **The path is not
today's `https_get`**, which uses the automatic proxy, port 443 and TLS
(`crates/bt-platform/src/http.rs:194`–`240`): a loopback path of its own, to
the literal `127.0.0.1` and the checked port and path, no proxy, no redirects,
every step bounded and cancellable, its handles closed on every outcome. The
connection performs WinHTTP's upgrade
(<https://learn.microsoft.com/en-us/windows/win32/api/winhttp/nf-winhttp-winhttpwebsocketcompleteupgrade>)
when it opens, and the close sends the CDP command `Browser.close` over it; closing the WebSocket alone
does not close the browser. The blocking calls run off the thread that pumps
COM messages. Ending the browser is `TerminateProcess` through the kept handle
(§3). WebKit's data-store and snapshot calls are bindings the macOS
crates already carry, or a small `extern` block where they do not (checked
when the ticket is written). Playwright, Node and any
browser Playwright launches are the agent's, never Folio's.

## 9. Where it lives, and its interface

- **`bt-platform`**: the environment map (§3) beside `EnvironmentSlot`; a
  `WebEnvironment` record per environment lifetime — its one owner (§3) —
  holding the folder, the options, the COM reference and the exit
  subscription, the browser's kept process handle with its id and creation
  time, the state (*creating*, *live*, *closing*, *exited*, *cleaned*), the
  endpoint's port and browser path if any (from the file, checked live, and
  withdrawn from replies when closing starts, §3), Folio's own CDP connection
  to an agent's Blank browser with its download rule (§3, rule A; its download
  folder inside the Blank's own folder, ticket 20), and the cleanup it owes; the overrides' entry-time
  removal and the policy read (§3); the loopback HTTP and WebSocket path (§8);
  the macOS data store per profile, by its UUID; the page tools' platform
  calls. `ControllerSlots` stays per host.
- **`bt-app`**: a `browser_profiles` module that owns `browser-profiles.json`
  and the Blank panes' cleanup records (read, write, the next start's cleanup
  through those records only, §3); `WebSeat` gains the profile it was opened
  on; the domain API's browser verbs, called by `folio mcp` and by
  `folio browser …` alike; the cap's count, global across windows (§2).
- **Out of the `Runtime`**: the profile list and the endpoint records are their
  own module, read by the window and by the tool face, as AR §12.3 asks of every
  0.5 subsystem.

## 10. Test plan

**The spikes** (evidence notes, not a ticket's tests). S-1 to S-3 ran on
2026-11-30 and 2026-12-01 and are recorded in
`trace/tickets-05/spikes/SPIKES-2026-12-01.md` (the coordinator's records).
This list numbered them differently before revision (j); the evidence note's
numbers are used everywhere now, and the old ones are given in brackets.

- **S-1** WebView2's DevTools endpoint — **done** (2026-12-01; old S-1, S-2,
  S-4, S-5): port 0, the file's place and its staleness, the loopback address
  and the `Origin` refusal, two environments' isolation, memory and cold
  start, the close, a crash, and the extra windows that outlive the pane (§2,
  §3).
- **S-2** Playwright's `connectOverCDP` against one pane — **done**
  (2026-12-01; old S-3): what works, the gate on the pane's navigations, and
  what escapes the host (§3).
- **S-3** macOS data stores with identifiers — **done on macOS 26**
  (2026-12-01; old S-6): isolation, persistence, the folder, removal (§4).
- **S-4**, **S-5**: the MCP note's (Claude Code's and Codex's registration).
- **S-7** (owed; not run with the others) The pinned Playwright MCP release on
  macOS: its profile and browser options, two hosted instances with folders of
  their own not sharing a cookie, its browser installation, and its exit with
  the agent's session (Q33).
- **S-8** WebView2's download control against a CDP client — **done**
  (2026-12-03, runtime 158.0.4370.45, Playwright 1.65.1;
  `trace/tickets-05/spikes/SPIKE-S8-DOWNLOADS-2026-12-03.md`, the
  coordinator's records): the handler bypassed under any client's download
  behaviour; one browser-wide setting, last caller wins; the host's own calls
  refused; the profile's folder not holding; Folio's own connection told of
  every download and able to cancel it at 0 bytes; the bubble taking the
  foreground; where files land by default; `/json/list` unreadable from a page
  (§3, §7). Not measured, and so tested at the ticket: an older runtime, a
  download Chromium marks dangerous, `data:` URLs, downloads from a popup or a
  `newPage` window, service-worker downloads, the multiple-downloads prompt,
  and the cancel racing a tiny file over a slow connection.

**The ticket's tests:**

- `browser-profiles.json`: round trip, an unreadable file kept and not written
  over (the house's rejected-copy rule), names unique.
- The environment map: ordinary joins (spare, warm-up, a second pane on one
  named profile) share one request; two keys, two environments; the same key
  twice, one environment; options per key never differ; a forget and retry
  while the first call is outstanding is refused until it completes; an erase
  and reinsert drops the earlier lifetime's late completion; a runtime update
  forgets all keys and a crash one, each once however many panes report it;
  an earlier environment's exit never invalidates its replacement.
- The owner: closing one of two panes on a named profile leaves the other
  running; the exit subscription survives every host's close.
- The cap: N + 1 refused with the count, the limit and the remedy, no pane
  closed; environments being created and closing ones counted; concurrent
  opens from two windows never pass N.
- The endpoint: answered on `http://127.0.0.1:<port>/json/version` through the
  house's own HTTP stack for an agent's Blank pane; absent on Folio's own
  environment, on a Blank pane the person opened, and on every named profile;
  its port in no reply but the opening agent's; gone after the pane closes.
  Its port read from `<folder>\EBWebView\DevToolsActivePort` after the
  controller exists; a stale file, left by a browser that exited or was
  killed, is no endpoint; the port told only once `/json/version` answers with
  the file's browser path. Not published: for an earlier browser still
  running, for a reused port, for a check that completes after the pane
  closed, or for one that completes after the environment was replaced; a
  malformed file or answer is no endpoint.
- The close: a pane whose agent opened `newPage` and `newContext` windows
  closes with the whole browser gone — the endpoint withdrawn from replies,
  `Browser.close`, then the process ended through the kept handle after the
  bound — `BrowserProcessExited` awaited with the environment held, the port
  refusing, the folder deleted. Interrupted at each step and resumed; a
  failed deletion retried. A kill never reaches a process whose identity
  differs from the one kept (a fake browser whose id is reused).
- Folio's own crash: Folio killed at each step of a close, with extra targets
  open; at the next start the browser ended only after its identity checks,
  the folder deleted, the record removed; a folder no record names, another
  running instance's folder and a named profile left alone.
- Overrides from outside, each in a fresh process, first entered through the
  warm-up, the spare, a preview and a test host: with each of the six
  variables set where Folio starts (the arguments' one to
  `--remote-debugging-port=0`, the folder's to another folder), Folio's own
  environment opens no port and uses its own folder, and an agent's Blank
  environment opens exactly one port. With each registry value set under
  `HKCU` for Folio's executable name, the behaviour Q4 rules (by default: an
  agent's Blank refused with its reason for added arguments; no profile
  opened, and no folder deleted, for a folder override).
- Downloads (rule A, §3; revision (m)). In an agent's Blank pane, with a
  Playwright client connected through `connectOverCDP` that calls
  `Browser.setDownloadBehavior` with `allow` (and again with Playwright's
  default connection, which sends `allowAndName`), and that triggers in the
  pane a navigation to an attachment, an `<a download>`, and a `fetch` turned
  into a blob and saved through `<a download>`: **no file kept** — each
  download cancelled (Playwright's `download` event with `failure`
  `canceled`), or, where the client's own behaviour lets it complete first,
  its file deleted by Folio and reported (measured 2026-12-05: Playwright
  then sees it completed); nothing in the account's Downloads folder; **no
  downloads bubble** and no change of foreground (§3, *One contract*).
  Ticket 6: Folio's connection is open with `{ behavior: "default",
  eventsEnabled: true }` before the endpoint is told to anyone, and Folio
  never sends `allow` or `allowAndName`. Ticket 20: the same three triggers
  with the client calling `setDownloadBehavior` after Folio's connection
  opened, after the client reconnects, and from a page CDP session through
  `Page.setDownloadBehavior`; the same from a popup and from a `newPage`
  window; a download that completes before its cancel deleted and logged;
  Folio's connection dropped while the browser runs closes the pane; the
  focus test includes a download under a default Playwright connection.
  Ticket 25 (no endpoint): with no client, the three triggers raise
  `DownloadStarting` and are cancelled, with no file in the account's
  Downloads folder and no bubble; a person's browser pane the same.
  *(2026-12-06, ticket 25's rework: as run.)* The attachment and the
  `<a download>`, each on a page of its own, raise `DownloadStarting` and are
  cancelled; nothing new is in the account's Downloads folder once the
  profile's browser has exited (an intermediate `<guid>.tmp` may stand there
  before); the foreground does not move. The blob trigger is recorded, not
  asserted (§3, *Endpoint-free panes*).
- macOS: the profile's UUID round trip; removal with a view open refused with
  its reason; a removed UUID forgotten; the sweep removing an orphaned
  identifier; `localStorage` isolation between two profiles, in the app.
  *(2026-12-05, ruling Q1: "an orphaned identifier" is one a Blank record of
  an exited Folio names; one no record names is counted and left, and a sweep
  that removes it is a planted red.)*
- Where they run: the real-engine tests need a signed-in desktop session.
  Session 0 (a service, an ssh login) creates the environment but refuses the
  controller with `0x80070578`, `ERROR_INVALID_WINDOW_HANDLE` (S-1), so that
  refusal joins their skip reasons (`cannot_host`,
  `crates/bt-platform/src/webview.rs:4281`). On the build box they run through
  an interactive scheduled task with off-screen, never-activated windows, as
  S-1 did.
- The door: a blank profile opens without a card; a named one raises the card
  and returns no endpoint; *Always allow* recorded under Q35's key and revoked,
  the revoke closing the panes and refusing the calls in flight; *Ask before
  acting* refuses `browser_act`, and `browser_propose` raises the card each
  time; `browser_act` on a listed social site refused on any named profile;
  a proposal whose page changed before the answer refused.
  *(2026-12-06, ticket 25's narrowed contract, §6.)* On both engines: a
  submit control's click and a field's `submit: true` each raise one `submit`
  event; a submit control with `submit: true` refused `not_supported`, as an
  act and as a proposal; something drawn over an element's centre `obscured`;
  an element through a slot and one in a rotated frame `not_supported`; one in
  an `opacity: 0` frame `not_visible`; an element in a bordered, half-scaled
  frame located where the top viewport shows it; every test load completed
  as the host's own numbered navigation. In the app: a second
  `browser_navigate` while one is on its way — or while the open's first load
  is — refused `busy`; a navigation the engine never began answered
  `uncorrelated` when its controller goes, and a waiting open answered, not
  re-armed. On Windows: the first main-frame start after the call takes the
  number, user-initiated or not, a frame's start does not, and a number no
  start took is let go of at the close.
- Focus: no tool and no page message moves the window's focus.
- An evidence run, on a machine with Playwright installed in its own folder:
  two agents in two tabs, each with a script against its own pane, run at once.

## 11. Questions for the owner

In the plan, §6: **Q33** (macOS's browser in 0.5.0), **Q34** (which panes open
an endpoint), **Q35** (how far *Always allow* reaches, and social sites). All
three were ruled on 2026-11-30, after Codex's review: Q33 as recommended, Q34
and Q35 as the review changed them; this note carries the rulings (§3, §4, §6,
§7, §10).

**Open decisions, now in the owner's packet for 0.5.0** (revision (j)'s two,
and the cap, after Codex's review; revision (l); in the plan's B1b row). The
tickets assume each recommended answer until he rules:

- **Q3 — the CDP road is the agent's own disposable browser** (§3, spike S-2).
  Recommended, with the review's narrower words: Folio gates the pane's own
  navigations and mediates no other CDP action; windows the agent opens itself
  are its own, on a profile that starts with none of the person's sign-ins,
  and end with the browser at pane close (or at the next start after a Folio
  crash); every download Folio is told of in an agent's Blank pane is
  cancelled, or deleted if it lands first, and one a client redirects itself
  is the client's (rule A, ruled by the coordinator on 2026-12-03 after S-8,
  revised 2026-12-05); the wording says what the gate
  covers. If refused: no endpoint until a separately designed, reviewed and
  evidenced enforcement exists (§3).
- **Q4 — a policy from outside is not changed, but checked** (§3, spike S-1,
  Microsoft's *Globals* page). Recommended: Folio does not modify policy that
  is not its own; it reads the registry's values before creating an
  environment and refuses the profiles a value would defeat, with the reason
  (an agent's Blank for added arguments; every profile but Folio's own for a
  folder override); Settings says a policy is present. If refused (document
  only): the endpoint and folder guarantees gain "unless a policy on this
  machine says otherwise".
- **Q5 — the cap N** (§2, spike S-1). Default **4**, measured before release
  with four Playwright-driven Blank environments at once; **2**, the one case
  measured, if that measurement fails. Refusal at the count, never eviction.

**Open: rule B, downloads into a per-pane folder** (open since 2026-12-03;
revision (m)). Ticket 20's per-pane download folder — a folder inside the
pane's user data folder, set as the profile's `DefaultDownloadFolderPath`,
the handler redirecting into it with `SetHandled(true)`, deleted with the
pane — is a later rule, for when a filtering proxy in front of the endpoint
(refusing `*.setDownloadBehavior`) or an engine change lets Folio keep that
folder authoritative. On S-8's facts a client's own setting always wins over
it, so until then rule A stands (§3). Widening to B is the owner's to rule.

**Open items, answered at the tickets or by the owed spikes:** the oldest
runtime B1b accepts (S-1 and S-8 ran on 158 only; S-8 is re-run on that
floor); `bringToFront` and the agent's own windows against Folio's window and
its foreground; S-7; the macOS API on macOS 14, and `localStorage` isolation
in the app (S-3). Whether a page can read `/json/list`'s answer is answered:
no (S-8, §7).
