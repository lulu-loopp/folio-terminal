# Browser multi-instance: one browser pane, one environment

Design note, 2026-11-30. Docs only; no product code changes with it. It writes
the plan's row **B1b** and its contract **C4** (`docs/plans/roadmap-0.5-2026-09-27.md`,
revision (h)), and the browser half of **C5**'s door. A Codex review is owed
before B1b is built, because C4 changes an owner (CONVENTIONS rule 11): the one
web environment per process becomes one per open profile.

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
A cap bounds the count: at most N blank environments live at once, N set at
B1b's ticket from these figures, and an agent that asks for one more is
refused with the reason rather than having another agent's pane closed for it.
The spare stays with Folio's own environment, where it answers the 2.3 s first
page of a run from cold (`web_spare.rs:4`); an agent's pane opens without one,
since its own environment's first controller costs 0.15–0.4 s.

## 3. Windows: an environment per profile, and its debugging endpoint

**The slot becomes a map.** The thread-local slot of `webview.rs:823` becomes a
map from profile id to an `EnvironmentSlot` (`crates/bt-platform/src/web_environment.rs:95`),
the same lifecycle type, one per key, so each environment keeps "one creation
call in flight at most" (`webview.rs:819`–`822`). `request_environment` takes
the profile id with the folder. `forget_web_environment` forgets one key on a
crash of that environment and all keys on a runtime update.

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
  checks that it answers: `/json/version`, through the house's own HTTP stack,
  must reply with the browser path the file's second line names. The endpoint
  record is dropped on `BrowserProcessExited`, and the start's sweep never
  counts a file it finds as a live port.

**The address** (spike S-1). The port listens on `127.0.0.1` only: no `[::1]`
and no `0.0.0.0` listener. Folio never passes `--remote-allow-origins`, and
without it the browser refuses with 403 every WebSocket that carries an
`Origin` header — web origins, loopback origins, `null`, `file://` and an
extension's origin alike. A `Host` header that is not an IP address or
`localhost` gets 500, the DNS-rebinding guard. A connection with no `Origin` is
let in, which is how Playwright connects. This is the reason a page in a
browser, or any other browser-based client, cannot reach the endpoint. It is
**not authentication**: any local program that sends no `Origin` connects
(§7). One thing was not checked: a plain `GET /json/list` that carries an
`Origin` still answers 200, and whether a page could read that answer (its
CORS headers) is an open item for the ticket.

**Arguments from outside Folio** (spike S-1, from Microsoft's reference for
`CreateCoreWebView2EnvironmentWithOptions`, read 2026-11-30). The environment
variable `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` and the machine policy
`Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments` are
**appended** to the arguments Folio passes; DESIGN §7.10 already measured the
variable reaching the browser's command line in this product. Either could add
`--remote-debugging-port` or `--remote-allow-origins=*` to an environment Folio
means to have no endpoint. So:

- **Folio's own environments are created with that variable removed** from the
  process environment Folio hands to WebView2, before Folio's first environment
  call. The runtime reads the variable from Folio's process, so the agents'
  Blank environments are created without it too, and get exactly the one
  argument above. DESIGN §7.10 used the variable to try browser switches in a
  test; that use ends with B1b.
- **The registry policy cannot be cleared by Folio.** It is the
  administrator's, set for every WebView2 program on the machine.
  Recommended: document it (a machine policy that adds browser arguments
  applies to Folio's panes too) and change nothing else (open decision, §11).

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
(spike S-1, 2026-12-01). So when an agent's Blank pane closes, Folio:

1. sends `Browser.close` over the endpoint it opened (Folio knows the port);
2. if the browser process has not exited within a bound set at the ticket (a
   clean exit took 170–220 ms in S-1), ends it by its process id
   (`BrowserProcessId`);
3. keeps the environment referenced until `BrowserProcessExited` fires — when
   the spike's host released it earlier, the event never arrived, as
   Microsoft's sample warns ("Release the environment only after the handler
   is invoked") — then drops the endpoint record and deletes the folder, which
   the user data folder page allows only after the session ends.

An environment with no endpoint (Folio's own, a named profile's) closes as
before: its last controller closed, `BrowserProcessExited` awaited (already
handled, `webview.rs:205`). A crash raises `ProcessFailed` and then
`BrowserProcessExited` about 70 ms later; the port stops answering and the
folder can be deleted at once (S-1). A start sweeps blank folders a crash left
behind, and a `DevToolsActivePort` found in one is no endpoint.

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
  holds; that option is the agent's choice, not Folio's.
- `browser.close()` on a CDP connection only disconnects: the pane's page, the
  endpoint and the pages `newPage` opened stay up.

**The CDP road is the agent's own disposable browser** (recommended in
revision (j); open decision, §11). Folio states its guarantees for what it
hosts, and names the rest as the agent's:

- **Folio's navigation gate, focus rule and window ownership apply to the
  pane's own view.** Windows the agent opens itself through the endpoint are
  the agent's own. They run on the Blank profile, signed into nothing of the
  person's (a `newContext` is emptier still), so what they expose is the
  agent's own session, not the person's.
- **Folio ends them all with the browser** when the pane closes (the lifetime
  above).
- **Downloads go to a per-pane folder that is deleted with the pane.** A
  download Folio sees is still cancelled, as every download is today. For the
  ones it does not see, WebView2's control over where a download lands is the
  profile's `DefaultDownloadFolderPath` (`ICoreWebView2Profile`, in the
  `webview2-com` 0.39.1 the workspace pins); Folio sets it to a folder inside
  the pane's user data folder. Whether it holds against a client's
  `Browser.setDownloadBehavior`, which Playwright's default connection sends,
  and whether the downloads bubble can be kept off the desktop, is spike
  **S-8** (§10). Until S-8 answers, B1b promises no more than this: what the
  agent's own client saves is the agent's, as for any program it runs.
- **The wording.** Settings ▸ Agents (V9b) and the `browser_open` reply say
  what the gate covers: the pane's own page is checked by Folio; windows an
  agent opens itself through Playwright are the agent's own browser, not
  checked, and closed with its pane.

**Focus.** The pane does not take the keyboard focus from the person, whatever
the page or the protocol asks. A focus change inside the page stays inside the
page; Folio's window focus moves only for a person's press. The agent's own
windows above are outside this rule; whether they take the foreground when
they open is checked at the ticket.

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
  - a named profile is removed only after every view on it is gone; an "in
    use" answer is a refusal with its reason, and the UUID is forgotten once
    removal succeeds;
  - a Blank profile is a store with a fresh UUID, removed at pane close once
    its view is released (isolation was measured between identifier stores,
    not between two non-persistent stores);
  - the start's sweep compares `fetchAllDataStoreIdentifiers` with the profile
    list and removes the identifiers no profile and no open pane owns.

  **Not yet established**, so open items for B1b's macOS ticket: the API was
  run on macOS 26 only, not on 14; and page-level storage (`localStorage`)
  could not be exercised from an ssh-launched process, so its isolation is the
  ticket's in-app test.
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
**only** to the agent that asked for the pane, in the reply to its call; it is
never put in an environment variable, a file or a log line.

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

## 6. Profiles and their door

The door is C5's (the MCP note, §5). For the browser:

- **Blank** opens for any agent without a card.
- **A named profile** raises a card: *Codex in "api" wants to use your browser
  profile "school Canvas" through Folio's browser tools: read its pages, click
  and type in them, signed in as you.* Allow · Deny · Always allow. The agent
  gets no debugging endpoint for it in 0.5.0 (Q34, §3). *Always allow* is
  recorded under the key of Q35 (the agent program, its canonical configuration
  root, the profile's stable id and the operation class), listed in Settings ▸
  Agents ▸ *Authorised*, and ends with Revoke there; a revoke ends the access in
  flight: the profile's panes that the grant opened for that agent close, and
  its calls under way are refused.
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
  switch, a grant nor a server's `readOnlyHint` lifts it. A Blank profile is
  signed into nothing of the person's, so nothing is posted as the person
  there. That is the owner's rule of 2026-11-03, enforced where Folio performs
  the action, and said where it cannot be.
- **Frozen on the card.** A `browser_propose` card shows the action, the
  element and a picture; what it shows is what runs. If the page has moved on
  when the answer comes (another address, the element gone or changed), the
  action is refused and the agent proposes again.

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
- **Web pages cannot use it**: no `--remote-allow-origins`, so a WebSocket
  with any `Origin`, loopback and `null` included, is refused with 403, and a
  foreign `Host` gets 500 (spike S-1, §3). That keeps browser-based clients
  out; it is not authentication, and a local program sending no `Origin` is let
  in.
- **Arguments from outside cannot open it on Folio's own environments**: Folio
  removes `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` from the environment it hands
  to WebView2. A machine policy that adds arguments is the administrator's and
  is documented, not overridden (§3, §11).
- **It does not outlive its pane.** Windows an agent opened through it keep
  the browser and the port alive after the pane's controller closes (S-1), so
  the pane's close ends the whole browser: `Browser.close`, then the process
  ended if it has not exited within the bound (§3).
- **What the gate covers.** Folio's navigation gate covers the pane's own
  view. Windows an agent opens itself through the endpoint are not gated
  (spike S-2); they are the agent's own disposable browser on a profile signed
  into nothing of the person's, and the wording says so (§3).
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

Nothing is added to `Cargo.lock`. WebView2's calls are the crate already used,
`DefaultDownloadFolderPath` included; reading `DevToolsActivePort` is a file
read; the port check is a GET through the house's HTTP stack; `Browser.close`
is one WebSocket message, through WinHTTP's own WebSocket calls (Windows only,
where an endpoint exists; whether the `windows` features already on cover them
is checked at the ticket); ending the browser is `TerminateProcess` on its
process id. WebKit's data-store and snapshot calls are bindings the macOS
crates already carry, or a small `extern` block where they do not (checked
when the ticket is written). Playwright, Node and any
browser Playwright launches are the agent's, never Folio's.

## 9. Where it lives, and its interface

- **`bt-platform`**: the environment map (§3) beside `EnvironmentSlot`; a
  `WebEnvironment` record per profile holding the folder, the options, the
  browser's process id, the endpoint's port and browser path if any (from the
  file, checked live, §3), the download folder of an agent's Blank pane, and
  the browser process's exit; the macOS data store per profile, by its UUID;
  the page tools' platform calls.
- **`bt-app`**: a `browser_profiles` module that owns `browser-profiles.json`
  (read, write, the sweep of blank folders); `WebSeat` gains the profile it was
  opened on; the domain API's browser verbs, called by `folio mcp` and by
  `folio browser …` alike.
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
- **S-8** (new, owed) WebView2's download control against a CDP client: whether
  the profile's `DefaultDownloadFolderPath` holds when a client sends
  `Browser.setDownloadBehavior` (Playwright's default connection does); where a
  `noDefaults` client's downloads land once Folio lets them through to that
  folder rather than cancelling them; and whether the downloads bubble can be
  kept off the desktop. On the runtime S-1 used.

**The ticket's tests:**

- `browser-profiles.json`: round trip, an unreadable file kept and not written
  over (the house's rejected-copy rule), names unique.
- The environment map: one creation call per key; two keys, two environments;
  the same key twice, one environment; options per key never differ; a runtime
  update forgets all keys, a crash one.
- The endpoint: answered on `http://127.0.0.1:<port>/json/version` through the
  house's own HTTP stack for an agent's Blank pane; absent on Folio's own
  environment, on a Blank pane the person opened, and on every named profile;
  its port in no reply but the opening agent's; gone after the pane closes.
  Its port read from `<folder>\EBWebView\DevToolsActivePort` after the
  controller exists; a stale file, left by a browser that exited or was
  killed, is no endpoint; the port told only once `/json/version` answers with
  the file's browser path.
- The close: a pane whose agent opened `newPage` and `newContext` windows
  closes with the whole browser gone — `Browser.close`, then the process ended
  after the bound — `BrowserProcessExited` awaited with the environment held,
  the port refusing, the folder deleted.
- Arguments from outside: with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` set to
  `--remote-debugging-port=0` in the environment Folio starts in, Folio's own
  environment opens no port and an agent's Blank environment opens exactly
  one.
- Downloads in an agent's Blank pane land in its own folder and go with the
  pane (written once S-8 answers).
- macOS: the profile's UUID round trip; removal with a view open refused with
  its reason; a removed UUID forgotten; the sweep removing an orphaned
  identifier; `localStorage` isolation between two profiles, in the app.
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
- Focus: no tool and no page message moves the window's focus.
- An evidence run, on a machine with Playwright installed in its own folder:
  two agents in two tabs, each with a script against its own pane, run at once.

## 11. Questions for the owner

In the plan, §6: **Q33** (macOS's browser in 0.5.0), **Q34** (which panes open
an endpoint), **Q35** (how far *Always allow* reaches, and social sites). All
three were ruled on 2026-11-30, after Codex's review: Q33 as recommended, Q34
and Q35 as the review changed them; this note carries the rulings (§3, §4, §6,
§7, §10).

**Open decisions from the spikes** (revision (j); in the plan's B1b row):

- **The CDP road is the agent's own disposable browser** (§3, spike S-2).
  Recommended: Folio's navigation gate covers the pane's own view; windows the
  agent opens itself are its own, on a profile signed into nothing of the
  person's, and end with the browser at pane close; downloads go to a per-pane
  folder deleted with the pane (S-8 owed); the wording says what the gate
  covers. The alternative the evidence note names — Folio holding its own CDP
  session and closing every target that is not its pane — was not tested,
  and would take from the agent the windows Playwright's own calls open.
- **The registry policy cannot be cleared by Folio** (§3, spike S-1).
  Recommended: document it as the administrator's and change nothing else.

**Open items, answered at the tickets or by the owed spikes:** the oldest
runtime B1b accepts (S-1 ran on 158 only); whether a page can read
`/json/list`'s answer; `bringToFront` and the agent's own windows against
Folio's window and its foreground; S-7; S-8; the macOS API on macOS 14, and
`localStorage` isolation in the app (S-3).
