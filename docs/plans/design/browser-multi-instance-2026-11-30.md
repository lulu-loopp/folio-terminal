# Browser multi-instance: one browser pane, one environment

Design note, 2026-11-30. Docs only; no product code changes with it. It writes
the plan's row **B1b** and its contract **C4** (`docs/plans/roadmap-0.5-2026-09-27.md`,
revision (h)), and the browser half of **C5**'s door. A Codex review is owed
before B1b is built, because C4 changes an owner (CONVENTIONS rule 11): the one
web environment per process becomes one per open profile.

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
| **Blank** | a new folder (Windows) or a non-persistent store (macOS) per pane | deleted when its pane closes | an agent's default |
| **Named** | a folder (Windows) or a persistent store with an identifier (macOS) per profile | until the person deletes it | the person signs in once (*my Xiaohongshu*, *school Canvas*); an agent uses it through C5's door |

The list of named profiles is a new file in Folio's data folder,
`browser-profiles.json`: per profile an id, a name, its platform store's name,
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

**What it costs.** Each environment is a browser process tree, and the user
data folder page says each one "consumes additional memory and disk space". A
cap bounds it: at most N blank environments live at once (N measured in the
spike, §10), and an agent that asks for one more is refused with the reason
rather than having another agent's pane closed for it. A cold environment pays
the 2.3 s first-controller cost (`web_spare.rs:4`); the spare stays with Folio's
own environment, and an agent's pane opens without one (§10 measures whether a
per-environment spare is worth it).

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

Port `0` asks Chromium for a free port. Chromium then writes the port it chose
into a file named `DevToolsActivePort` in its user data directory (its first
line the port, its second the browser's WebSocket path). Microsoft's pages say
nothing about port 0 or that file for WebView2, so **the spike verifies both**
(§10, S-1) before the ticket is written. If WebView2 does not honour port 0,
this section is rewritten: Folio would choose a port in the ephemeral range,
pass it, and treat a creation failure on a taken port as a refusal with its
reason, not retry it silently.

**The address.** Chromium binds the debugging port to the loopback address;
the spike confirms it on WebView2 (`netstat`, §10). Folio never passes
`--remote-allow-origins`: without it, Chromium refuses a WebSocket that carries
a web page's `Origin`, so a page in any browser on the machine cannot drive the
pane. Playwright sends no `Origin` and is let in.

**Which environments have one.** Only an environment whose first pane an agent
opened (Q34). Folio's own environment never has one, so no preview, no person's
own web pane and no spare is ever reachable this way. A named profile already
open in a pane of the person's has an environment without an endpoint; an
agent's request for that profile is then refused with the reason (*this profile
is open in your pane; close it to give it to an agent*), because the options
cannot change under a live folder.

**Lifetime.** The endpoint lives as long as its environment, and the
environment as long as its last pane. When the last pane closes, Folio closes
the environment, waits for its browser process to exit (WebView2's
`BrowserProcessExited`, already handled, `webview.rs:205`) and, for a blank
profile, deletes the folder — the user data folder page says a folder can be
deleted only after its session ends. A start sweeps blank folders a crash left
behind.

**What Playwright gets.** The documented route (Playwright's WebView2 page,
read 2026-11-30) is `chromium.connectOverCDP("http://127.0.0.1:<port>")`, then
`browser.contexts()[0].pages()`. In B1b each environment of a blank profile has
one pane and one page, so the list is that pane's page. Playwright warns that a
CDP connection is "significantly lower fidelity than the Playwright protocol",
and that a browser started without Playwright's own arguments may break some of
its features; that is the price of driving Folio's own pane rather than a
browser Playwright launched. The spike lists what breaks (§10, S-3): a
`context.newPage()` (CDP's `Target.createTarget`), downloads (cancelled, as
every download is today), `page.bringToFront()` against Folio's focus rule, and
a navigation started over CDP, which must still raise `NavigationStarting` and
so still pass the navigation gate.

**Focus.** The pane does not take the keyboard focus from the person, whatever
the page or the protocol asks. A focus change inside the page stays inside the
page; Folio's window focus moves only for a person's press.

## 4. macOS: isolation without a debugging protocol

WKWebView has no protocol Playwright can attach to. What macOS gets:

- **A data store per profile.** A named profile is a persistent
  `WKWebsiteDataStore` made for an identifier, and deleting the profile removes
  that store; a blank profile is a non-persistent store. These are WebKit's
  data-store identifiers, which this note takes to be available from macOS 14,
  the product's minimum (`packaging/macos/README.md:85`–`87`). Apple's pages did
  not load when this note was written, so **the spike checks the availability
  and the removal call against the SDK** (S-6).
- **Folio's own browser tools**, through MC1 (§5), implemented over WebKit's
  script evaluation and snapshot calls. They are the same tools Windows offers,
  so an agent written against them works on both.
- **No endpoint.** A Playwright skill on macOS keeps launching its own browser.
  What Folio can do for it is MC2's: host Playwright's MCP server for that agent
  with `--user-data-dir` pointing at a folder of its own, so two agents' skills
  still do not collide (Q33). Folio ships no Chromium and launches none itself.

## 5. The surface: the CLI and the MCP tools

Both are adapters of one domain API (T1). A call from a pane carries that
pane's tool credential (T2), which names the caller (C6). The endpoint is handed
**only** to the agent that asked for the pane, in the reply to its call; it is
never put in an environment variable, a file or a log line.

| tool (MCP) | CLI | what it does | card (C5) |
|---|---|---|---|
| `browser_open` | `folio browser open [--profile <name>] [--json]` | opens a browser pane in the caller's tab, unfocused; returns the pane's id and, on Windows, `http://127.0.0.1:<port>` | *Blank*: none. A named profile: asked, naming what the agent gets |
| `browser_list` | `folio browser list [--json]` | the caller's browser panes, their profiles, their addresses | none |
| `browser_close` | `folio browser close <pane>` | closes one of the caller's browser panes | none |
| `browser_navigate` | — | loads an address in one of the caller's panes, through the navigation gate | none |
| `browser_read` | — | the page's text, or its accessibility outline, bounded, in C6's untrusted envelope | none |
| `browser_screenshot` | — | a picture of the page, through `CapturePreview` on Windows (`webview.rs:3398`) and WebKit's snapshot on macOS | none |
| `browser_act` | — | click, type or press in the page, by an element the last `browser_read` named | none, except on a profile marked *Ask before acting* |
| `browser_propose` | — | on a profile marked *Ask before acting*: describes one action (post, reply, like) and the element; Folio shows a "needs you" card with the description and a picture, and on Allow performs it | every time (Q35) |
| — | `folio browser profiles` | the named profiles, for the person | — |

On Windows the tools after `browser_close` are implemented over WebView2's own
calls, not over the debugging port, so they work in an environment without an
endpoint.

## 6. Profiles and their door

The door is C5's (the MCP note, §5). For the browser:

- **Blank** opens for any agent without a card.
- **A named profile** raises a card: *Codex in "api" wants to use your browser
  profile "school Canvas". It will have full control of that browser, its
  sign-ins included.* Allow · Deny · Always allow. *Always allow* is recorded
  for that agent program and that profile (Q35), listed in Settings ▸ Agents ▸
  *Authorised*, and ends with Revoke there.
- **The master switch** *Signed-in profiles are always allowed* is off by
  default, and turning it on is the person's statement, not a hidden default.
- **Ask before acting.** Raw control through a debugging endpoint cannot be
  told apart: a click that posts and a click that scrolls are the same message.
  So Folio can keep "a social site's write raises a card first" only where it
  performs the action itself. A profile marked *Ask before acting* — the default
  when the person names it as a social site — is never given an endpoint; an
  agent reads it freely through `browser_read` and `browser_screenshot`, and
  acts on it only through `browser_propose`. That is the owner's rule of
  2026-11-03, enforced where it can be enforced, and said where it cannot.

## 7. Security notes

- **The debugging endpoint is a full-control door to that browser.** It has no
  password: the DevTools protocol has no authentication, and Folio does not own
  the socket, so it cannot add a per-pane token in front of it. The pipe form of
  the protocol (`--remote-debugging-pipe`) needs the handles of the program that
  starts the browser, and WebView2 starts its browser itself. While it is open,
  any program on the machine can connect to the loopback port, including a
  program of another account on the same machine.
- **So the endpoint is narrow in four ways:** only for an agent's pane (Q34);
  only for the pane's lifetime; a random port; and never for a profile marked
  *Ask before acting*. A named profile with an endpoint exposes its sign-ins to
  whoever connects, which is why the card says "full control … its sign-ins
  included" in those words.
- **Web pages cannot use it**: no `--remote-allow-origins`, so a WebSocket with
  a page's `Origin` is refused (§3).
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
reading `DevToolsActivePort` is a file read; WebKit's data-store and snapshot
calls are bindings the macOS crates already carry, or a small `extern` block
where they do not (checked when the ticket is written). Playwright, Node and any
browser Playwright launches are the agent's, never Folio's.

## 9. Where it lives, and its interface

- **`bt-platform`**: the environment map (§3) beside `EnvironmentSlot`; a
  `WebEnvironment` record per profile holding the folder, the options, the
  endpoint's port if any, and the browser process's exit; the macOS data store
  per profile; the page tools' platform calls.
- **`bt-app`**: a `browser_profiles` module that owns `browser-profiles.json`
  (read, write, the sweep of blank folders); `WebSeat` gains the profile it was
  opened on; the domain API's browser verbs, called by `folio mcp` and by
  `folio browser …` alike.
- **Out of the `Runtime`**: the profile list and the endpoint records are their
  own module, read by the window and by the tool face, as AR §12.3 asks of every
  0.5 subsystem.

## 10. Test plan

**The spike first** (an evidence note, not a ticket's tests):

- **S-1** WebView2 with `--remote-debugging-port=0`: the port chosen, the
  `DevToolsActivePort` file's place and form, on the runtime the product
  requires and the current one.
- **S-2** The bound address (loopback only), and a WebSocket with a web
  `Origin` refused.
- **S-3** Playwright's `connectOverCDP` against one pane: `pages()`, `goto`,
  `click`, `fill`, `screenshot`, `newPage`, `bringToFront`, a download; which
  work, which fail, and whether each CDP navigation still passes the gate.
- **S-4** Two blank environments at once: isolation (a cookie set in one is
  absent in the other), memory per environment, the cold-start time.
- **S-5** Closing an environment, `BrowserProcessExited`, then deleting its
  folder; a crash and the start's sweep.
- **S-6** macOS: data-store identifiers on macOS 14, isolation between two
  stores, removal.

**The ticket's tests:**

- `browser-profiles.json`: round trip, an unreadable file kept and not written
  over (the house's rejected-copy rule), names unique.
- The environment map: one creation call per key; two keys, two environments;
  the same key twice, one environment; options per key never differ; a runtime
  update forgets all keys, a crash one.
- The endpoint: answered on `http://127.0.0.1:<port>/json/version` through the
  house's own HTTP stack; absent on Folio's own environment; gone after the
  pane closes.
- The door: a blank profile opens without a card; a named one raises the card;
  *Always allow* recorded and revoked; *Ask before acting* refuses
  `browser_act` and the endpoint, and `browser_propose` raises the card each
  time.
- Focus: no tool and no page message moves the window's focus.
- An evidence run, on a machine with Playwright installed in its own folder:
  two agents in two tabs, each with a script against its own pane, run at once.

## 11. Questions for the owner

In the plan, §6: **Q33** (macOS's browser in 0.5.0), **Q34** (which panes open
an endpoint), **Q35** (how far *Always allow* reaches, and social sites).
