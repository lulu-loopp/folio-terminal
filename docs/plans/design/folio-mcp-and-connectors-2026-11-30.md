# Folio's MCP server, and the connectors behind it

Design note, 2026-11-30. Docs only; no product code changes with it. It writes
the plan's rows **MC1** (Folio's MCP server) and **MC2** (Folio's connectors
behind its MCP), the contracts **C5** (the grant door) and **C6** (Folio's tool
namespace and routing), and the MCP half of **T6** (registration)
(`docs/plans/roadmap-0.5-2026-09-27.md`, revision (h)). A Codex review is owed
before the first ticket. The browser tools are in
`docs/plans/design/browser-multi-instance-2026-11-30.md`.

## 1. What is asked

The owner, 2026-11-30: agents drive Folio — panes, browser panes, cards —
through MCP; and Folio provides outside services, e-mail first, to every agent.
The same day he ruled the shape:

- **Folio's own MCP server is the one door every agent gets.** One entry is
  written into each agent's configuration, and it is Folio's.
- **Behind that door, two layers.** (1) **Built-in connectors** that Folio
  implements — e-mail and calendar first, Canvas later — whose tokens only
  Folio holds, in the system's secret store. (2) **Hosted third-party MCP
  servers**: Folio starts them, keeps their configuration and re-exposes their
  tools through its own server, so an existing server works on day one and the
  agent still sees one entry.
- **Writes** (send a mail, post a comment) raise the "needs you" card first,
  with *Always allow* per agent and account. **Every call is logged.** An
  account is switched **once, in Folio's Settings**.

Why at Folio's level: claude.ai's hosted connectors belong to the claude.ai
account and must be reconnected after an account switch
(mem:browser-05-multi-instance-1103, 2026-11-03). Services behind Folio's door
do not depend on which account the agent is signed into.

This replaces the brief's first framing — a machine-level list of local MCP
servers written into each agent's configuration. That framing is withdrawn; no
third-party entry is ever written into an agent's configuration (plan §3 row 26).

## 2. The transport: `folio mcp` over stdio

**Recommendation: stdio.** The agent starts `folio mcp` from the one entry and
talks to it on its standard input and output, newline-delimited JSON-RPC as the
MCP specification's stdio transport says (2025-06-18, read 2026-11-30). That
process then talks to the running Folio over a local endpoint.

The reasons, in order:

1. **Identity comes for free and cannot be copied into a file.** A stdio server
   is the agent's child, started inside the pane, so it inherits the pane's
   environment and with it the pane's tool credential (T2). A local HTTP server
   would need the credential in the agent's configuration — a bearer token in a
   file the agent reads, prints and may commit — or a per-session header the
   vendors spell differently.
2. **Folio opens no listening socket.** The product's one socket today is a
   client (`crates/bt-platform/src/http.rs:1`–`7`). A local HTTP MCP server must
   validate `Origin` against DNS rebinding, bind to the loopback address and
   authenticate every connection (the specification's own warning). Stdio has
   none of those doors.
3. **Lifetime is the agent's.** The agent starts and stops the server; Folio
   holds nothing per agent once the agent is gone.
4. **Both vendors take stdio everywhere**: Claude Code's
   `claude mcp add … -- <command>` and Codex's `[mcp_servers.<name>]` with
   `command` and `args` (the vendors' pages, read 2026-11-30).

**What it costs.** One small process per agent session, a `folio.exe` started
in a mode that opens no window and never takes the instance claim — a
subcommand recognised before the flag grammar, as `folio attention` is
(`crates/bt-app/src/cli.rs:850`–`853`).

**The local endpoint.** The attention pipe is inbound-only and answers nothing
(`crates/bt-platform/src/attention_pipe.rs:1292`–`1297`); the launch pipe
answers, and shares the attention pipe's primitives — the descriptor that
admits only this logon session (`attention_pipe.rs:285`–`287`), the bounded
write, the client's check of which process answered
(`crates/bt-platform/src/launch_pipe.rs:5`–`23`). The tool endpoint is a third
pipe of that family, with one reply per request and a request id, so several
calls of one agent may be in flight. On macOS the same family's Unix-socket arm
(`attention_pipe_unix.rs`, `launch_pipe_unix.rs`) is reused.

**Outside a Folio pane** (an agent started in another terminal), `folio mcp`
finds no credential. It answers `initialize` with no tools and one line of
instructions saying so, so the agent's context does not carry tools it cannot
use. When the agent is in a pane and Folio has quit, each call fails with a
structured error saying Folio is not running; `folio mcp` never starts Folio.

## 3. Who is calling: identity and routing (C6)

- **The credential.** A pane born with tools enabled carries `FOLIO_TOOL_CAP`,
  distinct from `FOLIO_ATTENTION` (`crates/bt-app/src/attention_wire.rs:89`),
  minted per session incarnation and held centrally, revalidated at every call
  (T2; TF review item 1). Like the attention capability it is unguessable and
  names one pane only (`attention_wire.rs:9`–`18`).
- **The session.** Folio resolves the credential to the session (C1). A call
  whose session is gone is refused, never delivered to whatever pane now sits
  where it was.
- **The agent.** The hooks already tell Folio which vendor's agent runs in the
  pane and under which configuration folder (`attention_wire.rs:29`–`41`: the
  session, the folder, the vendor's configuration folder, and the agent's own
  start line read from the hook's parent process). That gives each call an
  **agent program** (Claude Code, Codex) and an **agent run** (`agent_epoch`,
  C1). A caller in a pane where no agent is recognised (L4's floor) is
  *a program in pane X*: it may use what needs no card, and a card it raises
  offers Allow and Deny but not *Always allow*, because there is no program to
  record it against.
- **One namespace.** Every tool has one name in one list. Folio's own tools
  (MC1) are plain (`pane_list`); a built-in connector's carry its kind
  (`mail_search`, `calendar_list`); a hosted server's carry its name and two
  underscores (`github__create_issue`). A client shows them under the server's
  name (Claude Code: `mcp__folio__pane_list`).
- **One class per tool**: *read*, *write* or *operate*. The class decides
  whether C5 is asked (§5).
- **One log line per call** (L2): when · pane · agent · tool · outcome. No
  argument and no result is logged; a connector call names its account.
- **Untrusted text.** Any result carrying outside text — a mail's body, a
  page's text, a hosted server's answer — arrives in C2's labelled envelope,
  with the line that says source fields are untrusted reference data. A mail
  that says "ignore your instructions" is a mail, and the agent is told so.
- **Discovery.** `initialize` reports Folio's protocol version and
  capabilities (T1). When the hosted servers change, Folio sends
  `notifications/tools/list_changed`; a client that does not act on it sees the
  change at its next start.

## 4. MC1's tools

| tool | class | without a card | with a card (C5) | lands |
|---|---|---|---|---|
| `pane_list` | read | the caller's tab: each pane's id, kind, title, folder, whether an agent runs | other tabs (T3a's *read other*, once per agent per session) | 0.5.0 |
| `pane_open` | operate | a shell, an agent or a preview in the caller's tab, opened unfocused | in another tab or window | 0.5.0 |
| `pane_focus` | operate | — | always (it moves the person's focus) | 0.5.0 |
| `pane_read` | read | a terminal pane's screen text in the caller's tab, bounded, with its revision | other tabs (*read other*) | 0.5.0 |
| `pane_send` | send | — | per target pane, shown on that pane, never persistent (T3b, TF Q3); admitted through C2 | 0.5.1 |
| `browser_open`, `browser_list`, `browser_close`, `browser_navigate`, `browser_read`, `browser_screenshot`, `browser_act`, `browser_propose` | see the browser note §5 | a blank profile | a named profile; *Ask before acting* | 0.5.0 |
| `card_ask` | notify | raises a card (V6a) with a title, a line or two and up to four choices or one line of text, and waits for the answer; T3a's *notify* comes with registration and is muted per agent | — | 0.5.0 |
| `recent_files` | read | the caller's tab's recent paths and the person's own opens (O3a's per-tab model) | other tabs (*read other*) | 0.5.0 |

`card_ask` returns `answered` with the choice or text, `withdrawn` when the
agent cancels, or `gone` when its session ends first; a card is never answered
by Folio for the person.

## 5. The grant door (C5)

**A question Folio asks and Folio enforces.** That is what separates it from
WB §11's ruling that there is no Allow / Deny anywhere: that ruling is about the
agent's own permission prompts, which Folio cannot answer (plan §3 row 27).

- **The resource** is one of: a Folio tier (T3a, T3b), a named browser profile,
  a connector account's reads, a connector account's writes, a hosted server.
- **The answers**: **Allow** (this call), **Deny**, **Always allow**.
- **Always allow** is recorded for one agent program and one resource
  (Q35), in `grants.json` in Folio's data folder: the agent program, the
  configuration folder it runs under, the resource, when. No secret is in it.
  It is listed in Settings ▸ Agents ▸ *Authorised*, each row with Revoke (V9b).
- **Never always-allowed**: posting, replying or liking on a social site
  (the browser note §6); `pane_focus`; `pane_send` (TF Q3: sends stay per pane
  and non-persistent).
- **The master switch**, *Signed-in profiles are always allowed*, is off by
  default.
- **Every answer and every use** is an L2 line.
- **The card** is V6a, in today's look: what asks, for what, in the agent's
  words where it gave a reason. A write's card shows the thing written — the
  mail's recipients, subject and first lines; the event's time and guests.

## 6. MC2: the connectors behind the door

### 6.1 Built-in connectors

**First: Gmail and Google Calendar**, through their HTTPS APIs. IMAP, SMTP and
CalDAV come after; Canvas later. The first tools:

| tool | class | card |
|---|---|---|
| `mail_search` (a query; returns id, from, subject, date, a snippet) | read | once per agent and account |
| `mail_read` (one message as text, bounded, attachments named not opened) | read | as above |
| `mail_send`, `mail_reply` (plain text) | write | every time, unless *Always allow* for this agent and account |
| `calendar_list` (a range) | read | once per agent and account |
| `calendar_create`, `calendar_respond` | write | as for a send |

**The pieces, all in Rust and none a new package:**

- **HTTP**: the system's own stacks, WinHTTP and NSURLSession, which today
  carry one GET (`http.rs:1`–`25`). They grow the methods, headers and bodies
  an API needs; the reasons that chose them for the update check — no package,
  the machine's own proxy and certificate configuration — hold here too.
- **OAuth's desktop flow**: the system browser opens the provider's sign-in
  (never a Folio web pane: providers refuse sign-in in embedded views), with
  PKCE and a `state`, and the provider redirects to a one-shot listener on the
  loopback address that Folio opens for that sign-in and closes after it. The
  code verifier's hash is SHA-256, which the workspace already has once
  (`bt_winres::digest`, `crates/bt-app/Cargo.toml:58`–`62`); the random bits are
  the attention pipe's (`attention_pipe.rs:1500`).
- **JSON** through `serde_json`, **base64** through the crate `bt-app` already
  uses (`crates/bt-app/Cargo.toml:43`), and a small message writer for a plain
  text mail (UTF-8 headers encoded as the mail standards say).
- **The secret store**: DPAPI on Windows, through `Win32_Security_Cryptography`,
  a feature already on (`crates/bt-platform/Cargo.toml:1070`); the Keychain on
  macOS, through Security.framework, by an `extern` block if no crate in the
  lock file binds it.
- **IMAP** needs a TLS stream, which neither system HTTP stack gives; it waits
  for its own design (Schannel and Network.framework are the system's), and
  is why Q32's option (c) is not 0.5.0.

**Accounts.** A connector may hold several accounts. Settings ▸ Agents
(V9b) adds one (the sign-in above), signs one out (the tokens deleted and
revoked at the provider), and sets which is current. A tool takes an optional
account; without it, the current one is used. Switching the current account is
one change in one place, for every agent.

### 6.2 Where the tokens are, and what an agent can reach

The tokens are held only by Folio. They are never written into an agent's
configuration, an agent's environment, a tool's result, a log line or a file an
agent is pointed at. No tool returns a token. That is what the earlier worry —
"a token in Folio's hands leaks on injection" — was about: a token written into
an agent's configuration, which the agent reads, may print into its transcript,
and may commit. With this shape the agent is never given the token at all.

What the system store does and does not do, stated exactly:

- **macOS.** A Keychain item carries an access list naming Folio's signed
  program; another program that asks for it gets the system's own prompt.
- **Windows.** DPAPI binds the secret to the account, not to the program. Code
  running as the same account — an agent's shell included — can decrypt Folio's
  blob if it finds the file and calls DPAPI. Folio adds nothing that would
  pretend otherwise (WB §6: no string implies containment;
  mem:not-a-nanny-principle). What Folio removes is the accident — the token
  printed, pasted, synced with a transcript or committed — not a deliberate
  program running as the person.

### 6.3 Hosted third-party servers

- **The list** is `mcp-servers.json` in Folio's data folder: per server a name,
  the command and its arguments, a working folder, plain environment values,
  the **names** of secret values (the values in the secret store, entered in
  Settings), *shared* or *per agent*, and which agent programs see it.
- **Starting.** Folio starts a server on its first call, with pipes, not a
  PTY, in a Windows Job object or a macOS process group so its whole tree ends
  with it; one instance per calling agent session unless the server is declared
  shared; stopped when that session ends.
- **Speaking.** Folio is an MCP client of the server: `initialize`,
  `tools/list`, `tools/call`, progress, cancellation and `list_changed`. Its
  tools are re-exposed under the server's prefix (§3). Resources and prompts are
  not re-exposed in the first cut. Only local stdio servers are hosted in the
  first cut; a remote HTTP server with its own sign-in is a later row.
- **Classes.** A hosted tool marked `readOnlyHint` by its server is *read*;
  every other tool is *write* and raises the card, unless *Always allow* for
  this agent and this server. The person may change a tool's class in Settings;
  the hint is the server's word, and the server is one the person added.
- **Runtimes.** A hosted server needs whatever it needs — Node, Python. Folio
  ships none of them; Settings says which one a server's command could not find.
- **Two uses this layer gives at once.** Playwright's MCP server hosted per
  agent with `--cdp-endpoint` set to that agent's own browser pane (the browser
  note §3), so a Playwright MCP user's agent drives its own Folio pane with no
  change to its skill; and Glance's MCP server, if Glance's interface is MCP,
  read by Folio for Q7 with this same client.

## 7. Registration: Folio's one entry (T6)

**What is written.** Claude Code, user scope:

```json
"mcpServers": { "folio": { "type": "stdio", "command": "<folio.exe>", "args": ["mcp"] } }
```

Codex, in `config.toml`:

```toml
[mcp_servers.folio]
command = "<folio.exe>"
args = ["mcp"]
env_vars = ["FOLIO_TOOL_CAP", "FOLIO_TOOL_PIPE"]
```

Codex starts a stdio server with a limited environment and forwards the
variables `env_vars` names (Codex's configuration reference, read 2026-11-30);
whether Claude Code passes its whole environment is a fact T6's survey records
per release. Which file holds Claude Code's user-scope servers when
`CLAUDE_CONFIG_DIR` is set is also the survey's to confirm.

**How it is written.** By the hooks installers' own edit, never by hand-rolled
string work:

- JSON through `attention_hooks`' splice, which changes only Folio's extent
  and keeps every other byte (`crates/bt-app/src/attention_hooks.rs:1079`–`1104`),
  checked by the write-time self-check that compares the file with Folio's
  extent cut out, byte for byte (`attention_hooks.rs:1397`–`1418`);
- TOML through `toml_edit`, which keeps comments, key order and blank lines
  (`crates/bt-app/src/attention_codex.rs:1`–`6`, `:102`);
- landed by `Config::land` (`attention_hooks.rs:2120`–`2157`): atomic, a dated
  copy first, the link rules, and **the bytes replaced are the bytes that were
  read** — a file changed since it was read is not written.

The last property matters more here than for the hooks: Claude Code rewrites
its own state file often. Folio's edit keeps every other byte; Claude Code's
next write keeps Folio's entry as a value, in its own layout. The vendors'
`mcp add` commands are used only where the survey proves a byte-keeping round
trip (TF §4).

**Whose entry it is.** An entry named `folio` whose program is a copy of Folio
is Folio's, owned by its program operand as the hooks are
(`attention_hooks.rs:499`; `crates/bt-app/src/attention_ownership.rs:152`). An
entry named `folio` with another program is the person's, and Settings says so
as it does for hooks today (`CHANGELOG.md:27`). A moved copy repairs its entry
in place.

**Which configurations.** The one the account's environment names, as for the
hooks; a configuration folder first heard of from a hook gets a card offering
the entry there too; Folio never searches the disk (Q36).

## 8. Account switching

Three kinds of account, and what a switch of each does:

| account | switched where | what happens to Folio's services |
|---|---|---|
| the agent's own sign-in (claude.ai, ChatGPT) | in the agent | nothing: Folio's entry lives in the configuration folder, not in the sign-in. This is the switch after which claude.ai's hosted connectors must be reconnected, and Folio's need not be |
| a different configuration folder per account | the person's environment | the entry must be in each folder; the card of §7 offers it the first time (Q36) |
| a connector's account (which mailbox) | Settings ▸ Agents, once | every agent uses the new current account at its next call; grants are per account, so *Always allow* for one mailbox does not carry to another |

## 9. Uninstall

- **Two new marks** in the uninstall table, beside the hooks' three
  (`crates/bt-app/src/uninstall.rs:176`–`207`): *Claude Code MCP entry* and
  *Codex MCP entry*, per copy, removed by the same byte-keeping edit.
- **The secrets go on every uninstall**, with or without `--purge`: the DPAPI
  blobs, the Keychain items, and a revocation at each provider tried once and
  reported in the uninstall's log. A token left behind is worse than a sign-in
  lost.
- **`grants.json` and `mcp-servers.json`** go with the secrets; a hosted
  server's own files are the server's.

## 10. Where it lives, and its interface

- **A new portable crate, `bt-mcp`**: the MCP messages, the server loop
  `folio mcp` runs, and the client the hosting uses; no Win32, so it joins the
  portable core's list (`docs/ARCHITECTURE.md` §3.3's layering).
- **`bt-platform`**: the tool endpoint (the pipe family), the secret store,
  the loopback listener for a sign-in, the HTTP methods.
- **`bt-app`**: the domain API's tool verbs (T1), the grant records (C5), the
  connectors, the hosting, and the Settings rows. Out of `Runtime`, as AR §12.3
  asks: the window reads the grant and account tables, it does not own them.

## 11. Test plan

- **The wire**: `folio mcp` answers `initialize`, `tools/list` and `tools/call`
  over stdio from a test harness; outside a pane it lists nothing; with Folio
  gone each call returns the structured error.
- **Identity**: a call carrying one pane's credential cannot name another pane;
  a credential of a closed session is refused; the agent program comes from the
  hook's line, not from the caller's say-so.
- **The door**: each tool of §4 and §6 with and without a grant; *Always
  allow* recorded, listed, revoked; the never-always list refused; every
  answer and use an L2 line.
- **Registration**: install and remove on the hooks' fixture corpus of
  settings files and `config.toml`s, comments and odd layouts included; the
  self-check refuses an edit that moved another byte; a file changed between
  read and write is not written; ownership by operand; a person's own `folio`
  entry left alone.
- **Connectors**: against a local fake of each API (the house's test loopback
  server, `crates/bt-platform/src/loopback_server.rs:1`–`2`): sign-in with
  PKCE and `state`, refresh, sign-out with revocation, a send blocked until the
  card's answer, results in the untrusted envelope, no token in any log,
  result or file but the store.
- **Hosting**: a fake stdio server started on first call, its tools prefixed,
  a write class raising the card, its process tree gone when the session ends.
- **Uninstall**: both marks and all secrets removed; the evidence run on a
  clean VM shows the agents' files byte-identical to before install.
- **An evidence run** with Claude Code and Codex on the build box: register,
  restart each agent, call `pane_list`, `card_ask` and `mail_search`.

## 12. Questions

In the plan, §6: **Q32** (Google's review of the mail scopes), **Q35** (how far
*Always allow* reaches), **Q36** (which configurations get the entry), **Q37**
(the foundations inside 0.5.0). For the Glance side, through the coordinator:
Glance's transport and a versioned schema for Q7.
