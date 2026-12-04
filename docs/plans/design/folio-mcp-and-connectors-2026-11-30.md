# Folio's MCP server, and the connectors behind it

Design note, 2026-11-30. Docs only; no product code changes with it. It writes
the plan's rows **MC1** (Folio's MCP server) and **MC2** (Folio's connectors
behind its MCP), the contracts **C5** (the grant door) and **C6** (Folio's tool
namespace and routing), and the MCP half of **T6** (registration)
(`docs/plans/roadmap-0.5-2026-09-27.md`, revision (h)). A Codex review is owed
before the first ticket. The browser tools are in
`docs/plans/design/browser-multi-instance-2026-11-30.md`.

**Revised 2026-11-30 after the owner's rulings on Q32, Q35, Q36 and Q37** (plan
revision (i), after Codex's review): Google's review of the mail scopes and the
question put to Google first (§6.1); the grant's key, frozen payloads, the
every-route social rule, the hosted servers' `readOnlyHint` and revocation in
flight (§5, §6.3); the token store said plainly not to be an OS boundary
(§6.2); the vendors' registration paths and scopes (§7, §8); the untrusted
envelope in 0.5.0 and the identity checks (§3, §11).

**Revised 2026-12-01 with the spikes' facts** (plan revision (j)). The
registration spikes are recorded in `trace/tickets-05/spikes/SPIKES-2026-12-01.md`
(the coordinator's records): **spike S-4**, Claude Code's user-scope MCP
registration (Claude Code 2.1.332), and **spike S-5**, Codex's (codex-cli
0.166.0), both run against throwaway configuration folders. They
change §2 (what the server inherits), §7 (the paths confirmed, the environment
each agent passes, how each file is written and checked, what the agent asks
the person), §9 and §11. S-1 to S-3 are the browser note's.

**Revised 2026-12-01 with the owner's ruling on how the connectors connect**
(plan revision (k)): mail over IMAP and SMTP with an app password, calendar
reads from the private ICS address, calendar writes through Folio's own OAuth
client in Google's unverified *In production* state; no Gmail API, so no
restricted scope, no restricted-scope verification and no security
assessment; Outlook through Microsoft's OAuth later; the plan's Q32 closed as
moot. Google's pages were read again the same day. It changes §1, §6.1 (the
roads, the pieces, what Google's pages say, the accounts), §6.2, §8, §9, §10,
§11 and §12.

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
do not depend on which account the agent is signed into. The owner restated it
on 2026-12-01: one sign-in in Folio, held by Folio alone, used by every agent
of every account — Claude Code under any account, Codex, Kimi Code and the
rest — through Folio's one entry, so a change of account or agent needs no
reconnection. The same day he ruled how Folio connects, so that no Google
review is needed (§6.1).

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
   is the agent's child, started inside the pane, so it gets the pane's tool
   credential (T2) from the pane's environment: Claude Code passes its whole
   environment (spike S-4), and Codex passes the variables Folio's entry names
   in `env_vars` (spike S-5, §7). A local HTTP server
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
use. When one of `FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE` arrives without the
other — Codex forwards only what `env_vars` lists (§7), and a person may have
edited that list — the line names the missing variable and the entry that must
list it; it is a refusal with its reason, never a guess at the pipe. When the agent is in a pane and Folio has quit, each call fails with a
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
  The envelope ships in 0.5.0 with this contract, because the connectors'
  results need it; C2's typed-input admission, whose envelope form it is,
  stays in 0.5.1 with `pane_send` (Q37, ruled 2026-11-30).
- **What identity must survive** (Q37; verified locally at the tickets, since
  no vendor document settles it): a pane moved to another tab or window keeps
  its session and its credential; a replaced session's credential and grants
  are invalid; a card still pending when its session is replaced cannot
  authorise the replacement; an agent's exit ends its run's access (its
  `agent_epoch`) even when its shell lives on.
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
  (Q35, ruled 2026-11-30), in `grants.json` in Folio's data folder. **Its key**
  is the agent program, its canonical configuration root (the configuration
  folder with links resolved and case folded where the system folds it), a
  stable resource id (a profile's id, an account's provider id, a hosted
  server's id, a tier's name — never a display name), and the operation class
  (*read*, *write*, *operate*); with it, when. No secret is in it. It is listed
  in Settings ▸ Agents ▸ *Authorised*, each row with Revoke (V9b).
- **Revoke ends access in flight.** A call under way under a revoked grant is
  cancelled and refused, a hosted server's instance started under it stops,
  and the named-profile panes it opened for the agent close.
- **Frozen on the card.** The account and the payload a card shows — the
  mail's recipients, subject and body, the event and its guests, the action
  and its element — are fixed when the card is shown; when the call runs they
  are checked against what was shown, and a difference refuses the call. An
  answer cannot be spent on something else.
- **Never always-allowed**: posting, replying or liking on a social site
  (the browser note §6); `pane_focus`; `pane_send` (TF Q3: sends stay per pane
  and non-persistent). The social rule holds **on every route** — Folio's own
  tools, a hosted server's tools and the browser tools: a hosted server the
  person marks as a social site's has its *write* tools asked every time, and
  neither the master switch, a grant on that server nor its `readOnlyHint`
  lifts it (§6.3).
- **The master switch**, *Signed-in profiles are always allowed*, is off by
  default.
- **Every answer and every use** is an L2 line.
- **The card** is V6a, in today's look: what asks, for what, in the agent's
  words where it gave a reason. A write's card shows the thing written — the
  mail's recipients, subject and first lines; the event's time and guests.

## 6. MC2: the connectors behind the door

### 6.1 Built-in connectors

**First: mail and calendar, connected so that no Google review is needed**
(the owner's ruling of 2026-12-01, plan revision (k)). The purpose is the
one §1 states, unchanged: one sign-in in Folio, held by Folio alone, used by
every agent of every account through the one entry. The roads:

| service | how Folio connects | what the person gives once | review |
|---|---|---|---|
| mail, read and send | **IMAP and SMTP with an app password**: Gmail's app passwords (the account needs 2-Step Verification), or any IMAP and SMTP provider's own password | the address, the servers (filled in for known providers) and the app password, pasted | none: no Gmail API, no OAuth client for mail |
| calendar, read | **the calendar's private ICS address** (Google's *Secret address in iCal format*, or any provider's ICS feed), read-only | the address, pasted | none: no OAuth |
| calendar, write (create or change an event, answer an invitation) | **the Google Calendar API through Folio's own OAuth client in Google's unverified *In production* state** | a sign-in to Google in the system browser, past the unverified-app screen | the calendar scopes' sensitive-scope verification, submitted only when the preview approaches the user cap |

Later: CalDAV for other providers' calendar writes, **Microsoft's OAuth for
Outlook**, Canvas. Outlook.com has refused Basic authentication — a password
over IMAP included — since 2024-09-16
(<https://support.microsoft.com/en-us/topic/c5d65390-9676-4763-b41f-d7986499a90d>),
so Outlook has no road in 0.5.0; its road is an app registration of Folio's
with Microsoft, a later point release, whose terms are read when it is
planned.

The first tools:

| tool | class | card |
|---|---|---|
| `mail_search` (a query; returns id, from, subject, date, a snippet), over IMAP `SEARCH` | read | once per agent and account |
| `mail_read` (one message as text, bounded, attachments named not opened), over IMAP `FETCH` | read | as above |
| `mail_send`, `mail_reply` (plain text), over SMTP | write | every time, unless *Always allow* for this agent and account |
| `calendar_list` (a range), from the ICS feed | read | once per agent and calendar |
| `calendar_create`, `calendar_change`, `calendar_respond`, through the Calendar API | write | as for a send; refused with a line naming the sign-in when the calendar has none |

**The pieces, all in Rust and none a new package:**

- **TLS over a socket**, which Folio does not have yet and the mail road
  needs: the system's own TLS, Schannel on Windows (through the `windows`
  crate's security and socket features, which add no line to the lock file)
  and Network.framework on macOS (by an `extern` block if no crate in the lock
  file binds it). The certificate check is the system's, as for HTTP. A
  socket does not follow WinHTTP's proxy settings: a machine that reaches mail
  only through a proxy is a known limit, stated in Settings when the connection
  fails.
- **IMAP** (RFC 9051, and RFC 3501 servers) and **SMTP** with implicit TLS
  (ports 993 and 465) and STARTTLS (587): `LOGIN` or `AUTHENTICATE PLAIN` over
  TLS only, never in the clear; on a provider whose SMTP server files no copy,
  the sent mail is appended to the Sent folder over IMAP.
- **HTTP**: the system's own stacks, WinHTTP and NSURLSession, which today
  carry one GET (`http.rs:1`–`25`). The ICS feed is that GET; the Calendar API
  grows the methods, headers and bodies it needs. The reasons that chose them
  for the update check — no package, the machine's own proxy and certificate
  configuration — hold here too.
- **An ICS reader** (RFC 5545): events, their recurrence rules, exceptions
  and cancellations expanded within the asked range, times converted by their
  `TZID`. How fresh Google's feed is, no Google page states: measured at the
  ticket, and `calendar_list`'s reply says when the feed was fetched.
- **OAuth's desktop flow**, for calendar writes only: the system browser opens
  Google's sign-in (never a Folio web pane: providers refuse sign-in in
  embedded views), with PKCE and a `state`, and Google redirects to a one-shot
  listener on the loopback address that Folio opens for that sign-in and
  closes after it. The code verifier's hash is SHA-256, which the workspace
  already has once (`bt_winres::digest`, `crates/bt-app/Cargo.toml:58`–`62`);
  the random bits are the attention pipe's (`attention_pipe.rs:1500`).
- **JSON** through `serde_json`, **base64** through the crate `bt-app` already
  uses (`crates/bt-app/Cargo.toml:43`), and a small message writer for a plain
  text mail (UTF-8 headers encoded as the mail standards say).
- **The secret store**: DPAPI on Windows, through `Win32_Security_Cryptography`,
  a feature already on (`crates/bt-platform/Cargo.toml:1070`); the Keychain on
  macOS, through Security.framework, by an `extern` block if no crate in the
  lock file binds it. It holds the app password, the ICS address (whoever has
  it reads the calendar) and the calendar's tokens, with §6.2's caveat.

**What Google's pages say** (read 2026-12-01; where they say less than the
ruling's words, this is what they say):

- **The unverified *In production* state**: 100 new users in total, each after
  the unverified-app screen, and the cap "applies over the entire lifetime of
  the project, and it cannot be reset or changed" (*Manage App Audience*,
  <https://support.google.com/cloud/answer/15549945>; the verification FAQ,
  <https://support.google.com/cloud/answer/13463817>). No page gives its
  refresh tokens a fixed expiry; *Using OAuth 2.0*
  (<https://developers.google.com/identity/protocols/oauth2>, "Refresh token
  expiration") lists what still ends one: a revoke, six months unused, more
  than 100 live tokens per account and client (the oldest is dropped), a
  Workspace administrator restricting the service. A calendar that loses its
  token shows *Sign in again* on its row.
- **The *Testing* state**, which this road does not use: up to 100 listed test
  users, and an authorization that expires seven days after consent unless
  only name, e-mail and profile are asked (the same two pages).
- **The calendar scopes' class**: "Examples of sensitive scopes include
  reading events stored in Google Calendar" (sensitive-scope verification,
  <https://developers.google.com/identity/protocols/oauth2/production-readiness/sensitive-scope-verification>).
  Neither the Calendar API's scopes page
  (<https://developers.google.com/workspace/calendar/api/auth>) nor any other
  page read lists each Calendar scope's class, so the class is read in
  Google's console when the scopes are added at the ticket. The scopes asked
  are the narrowest that create, change and answer the person's events:
  `calendar.events.owned`, and `calendar.events` only if answering an
  invitation needs it. A sensitive verification takes about ten business days
  (the FAQ; "up to 10 days", the sensitive-scope page) and asks no security
  assessment. It is submitted only when the preview approaches the cap.
- **What is no longer asked.** The Gmail API's scopes page
  (<https://developers.google.com/workspace/gmail/api/auth/scopes>) marks
  `gmail.readonly`, `gmail.modify` and `https://mail.google.com/` restricted,
  and restricted scopes bring a verification with a security assessment at
  least every twelve months
  (<https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification>).
  Folio asks none of them, so neither applies, and the question of the plan's
  Q32 — whether handing a mail's text to an agent's cloud model is access
  "through a third-party server" — is closed as moot. It would return only if
  Folio ever asked for a restricted scope.
- **App passwords** (<https://support.google.com/accounts/answer/185833>):
  they need 2-Step Verification; the option may be missing on a work, school
  or other organisation's account, with Advanced Protection, or when 2-Step
  Verification uses security keys only; every app password is revoked when the
  account's password changes; Google calls them "not recommended". Gmail keeps
  IMAP always on (<https://support.google.com/mail/answer/7126229>). The
  secret ICS address is under the calendar's *Integrate calendar* settings and
  can be reset there (<https://support.google.com/calendar/answer/37648>).

**What the mail row in Settings says, in the connector's own words**: that an
organisation's account may offer no app password and then cannot be added
here; that changing the account's password ends the app password, after which
Folio asks for a new one; nothing that calls the road safer than it is.

**History.** The first form of this section (2026-11-30, plan revision (i))
used the Gmail and Google Calendar APIs, with the preview's client in Google's
*Testing* state, calendar and `gmail.send` submitted when this connector's
ticket started, `gmail.readonly` and `gmail.modify` when the preview neared the
cap, and IMAP waiting for a TLS socket. The ruling of 2026-12-01 replaced it.

**Accounts.** A connector may hold several accounts. Settings ▸ Agents
(V9b) adds one (mail: the address, the servers and an app password, pasted;
a calendar: its ICS address, pasted, and a sign-in to Google if its events are
to be written), removes one (its secrets deleted from the store; the
calendar's tokens revoked at Google; an app password can be revoked only at the
provider, which the row says, with the provider's page named), and sets which
is current. A tool takes an optional account; without it, the current one is
used. Switching the current account is one change in one place, for every
agent.

### 6.2 Where the tokens are, and what an agent can reach

Here a *token* is every secret a connector holds: an app password, an ICS
address, the calendar's OAuth tokens, a hosted server's secret values.

The tokens are held only by Folio. They are never written into an agent's
configuration, an agent's environment, a tool's result, a log line or a file an
agent is pointed at. No tool returns a token. That is what the earlier worry —
"a token in Folio's hands leaks on injection" — was about: a token written into
an agent's configuration, which the agent reads, may print into its transcript,
and may commit. With this shape the agent is never given the token at all.

What the system store does and does not do, stated exactly (Q35, ruled
2026-11-30, in the review's words): **DPAPI and the Keychain protect a token
per OS user, so a process of the same user — an agent's included — could in
principle read what Folio can read. Folio's broker keeps tokens out of the
agents' configuration and prompts; it is not an OS boundary, and absolute
isolation would need one.** No string Folio shows, in Settings, a card or the
documentation, says or implies more than that.

- **macOS.** A Keychain item carries an access list naming Folio's signed
  program; another program that asks for it gets the system's own prompt. That
  prompt is the person's to answer, and a program running as the person has
  other ways at the person's data; it narrows the path, it is not a wall.
- **Windows.** DPAPI binds the secret to the account, not to the program. Code
  running as the same account — an agent's shell included — can decrypt Folio's
  blob if it finds the file and calls DPAPI. Folio adds nothing that would
  pretend otherwise (WB §6: no string implies containment;
  mem:not-a-nanny-principle). What Folio removes is the accident — the token
  printed, pasted, synced with a transcript or committed — not a deliberate
  program running as the person.

### 6.2a The secret store as built (T-05-SECRET-STORE, 2026-12-03)

`bt_platform::secret_store` (its module documentation is the full account),
after Codex's review of the ticket:

- **Where.** Windows: one DPAPI blob per key in the data folder's `secrets`,
  with the data folder's inherited permissions; it follows the data folder
  wherever that is synchronised, and decrypts on another machine only under a
  roaming profile. macOS: one item per key in the **login keychain** of the
  account's home, named on every add and every query, so the default keychain
  and the search list do not move it. An item's service, account (the typed
  key) and label are readable without its value by any program of the account,
  so they carry nothing but the key; the ids are Folio's own, never a mail
  address.
- **Who.** The item's access list trusts the program that made it at first;
  a replacement keeps the list as it is. A Developer-ID-signed release keeps its
  access across moves and upgrades while its designated requirement matches
  (Apple's documented behaviour, not yet observed); an ad-hoc build is matched
  by its code hash — a moved copy reads and a copy of another code hash is
  refused with prompts forbidden (observed by the ticket's tests), so a
  rebuilt one is another program (expected from its hash, not tried).
- **Which roads remove the secrets.** Every road that runs Folio's cleanup:
  `uninstall.cmd` and `--uninstall` (the program kept when any row refuses),
  Scoop's `pre_uninstall` (a refused blob stays in the data folder Scoop keeps,
  and the hook's output names it), and Homebrew's `zap`, whose cleanup now runs
  with `must_succeed: true`, so a running Folio or a refused row stops the zap
  with Homebrew's error and the cask stays installed to zap again. **Two roads
  run no code of Folio's and remove no secret**: a plain `brew uninstall` (no
  zap; Homebrew runs a cask's `uninstall` steps on upgrades too) and an app
  dragged to the Trash. After them the items stay in the login keychain; the
  recovery is the cleanup before the app goes
  (`Folio.app/Contents/MacOS/folio --uninstall-cleanup`, or
  `brew uninstall --zap folio`), or afterwards
  `security delete-generic-password -s io.github.lulu-loopp.folio.secrets "$HOME/Library/Keychains/login.keychain-db"`
  (the login keychain named: without it `security` searches only the search
  list, which may leave the login keychain out and then reports no item while
  every one remains), run again while it answers 0 until it answers 44 (item
  not found) — any other answer is an error and the items may remain — or
  Keychain Access (the items labelled `Folio: `). §9's "every uninstall" is this narrower contract.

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
- **Classes** (Q35, ruled 2026-11-30). Every hosted tool is *write* and raises
  the card, unless *Always allow* for this agent and this server. A tool's
  `readOnlyHint` is its server's claim, not a fact (the MCP specification says
  a client must treat such annotations as untrusted unless the server is
  trusted): it makes a tool *read* only once the person has marked that server
  trusted in Settings ▸ Agents (V9b). The person may change a tool's class in
  Settings. A server the person marks as a social site's keeps its *write*
  tools asked every time, trusted or not (§5).
- **Runtimes.** A hosted server needs whatever it needs — Node, Python. Folio
  ships none of them; Settings says which one a server's command could not find.
- **A use this layer gives at once.** On Windows, Playwright's MCP server
  hosted per agent with `--cdp-endpoint` set to that agent's own **Blank**
  browser pane (the browser note §3), so a Playwright MCP user's agent drives
  its own Folio pane with no change to its skill; a named profile has no
  endpoint in 0.5.0 (Q34) and is driven through Folio's browser tools. On
  macOS, the same server hosted per agent with a profile folder of the agent's
  own, driving a browser Playwright launched, not Folio's panes (Q33; the
  pinned release's options verified at the ticket).

## 7. Registration: Folio's one entry (T6)

**Where it is written** (Q36, ruled 2026-11-30, with the vendors' facts from
Codex's review). **The user scope only**, in the configuration folder the
pane's effective launch environment names — the environment the agent was
actually started with, a wrapper's overrides included:

| agent | the file Folio writes | the scopes Folio does not write |
|---|---|---|
| Claude Code | the top-level `mcpServers` of `~/.claude.json`, or of `.claude.json` in the folder `CLAUDE_CONFIG_DIR` names when it is set — **not** `settings.json` | the project's shared `.mcp.json`; the private project entries inside `.claude.json` |
| Codex | `config.toml` in the folder `CODEX_HOME` names (by default `~/.codex`) | a trusted project's `.codex/config.toml` |

A project-scope entry that shadows Folio's (an entry named `folio` in a project
scope, which the agent prefers there) is reported in Settings ▸ Agents and on
the pane's next registration check, never overwritten.

**Measured** (spikes S-4 and S-5, 2026-12-01, Claude Code 2.1.332 and codex-cli
0.166.0). The table's paths hold. Claude Code's `mcp add --scope user` writes
the top-level `mcpServers` of `.claude.json` in the folder `CLAUDE_CONFIG_DIR`
names when it is set, with a `backups` folder of its own beside it; Codex's
`codex mcp add` writes `[mcp_servers.<name>]` into the `config.toml` of
`CODEX_HOME`. Claude Code's documentation gives the precedence local scope,
project scope, user scope, then plugins and claude.ai connectors, with the
whole entry taken from one source and no fields merged across scopes; so a
local-scope (project-private) entry named `folio` wins over Folio's
user-scope one, which is the shadowing case V9b reports. That wording came
from a summary of a truncated page and is re-read at T6's ticket. Pinned again
at T6's ticket, per vendor release: these facts, and when an added entry is
read by an agent already running (both spikes saw the server started at
session start; neither tested a reload).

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

**Claude Code's entry carries no `env` map.** Claude Code starts a stdio
server with the parent's **whole environment** — 96 names in S-4,
`FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE` among them — plus the entry's `env` map,
`CLAUDE_PROJECT_DIR` and its own markers, at session start, before the model
is reached. Folio's variables reach `folio mcp` by inheritance, so the entry
names none of them.

**Codex's entry must carry `env_vars`.** Codex starts a stdio server with its
default set only — on Windows 18 names (`APPDATA`, `COMSPEC`, `HOMEDRIVE`,
`HOMEPATH`, `LOCALAPPDATA`, `PATH`, `PATHEXT`, `PROGRAMDATA`, `PROGRAMFILES`,
`PROGRAMFILES(X86)`, `PROGRAMW6432`, `SHELL`, `SYSTEMDRIVE`, `SYSTEMROOT`,
`TEMP`, `TMP`, `USERPROFILE`, `WINDIR`) — plus the names `env_vars` lists and
the `env` map. In S-5, `FOLIO_TOOL_PIPE`, set in the parent but not listed, did
not arrive, and neither did `CODEX_HOME`. Without the `env_vars` line neither of
Folio's variables reaches `folio mcp` (§2 says what it answers then). Codex
accepts an unknown key in a server table silently (S-5), so a key Folio adds
in a later release does not break an older Codex.

**How it is written.** By Folio's own edit, the hooks installers', never by
hand-rolled string work, and **never through the vendor's `mcp add`**: neither
vendor's command keeps the round trip T6 asks for (TF §4). Claude Code's
rewrites the whole `.claude.json`; Codex's has no flag for `env_vars` (nor for
`cwd` or timeouts) and re-serialises the `mcp_servers` tables, dropping a
comment inside them (S-4, S-5).

- **`.claude.json`: JSON through `attention_hooks`' splice**, which changes
  only Folio's extent (`crates/bt-app/src/attention_hooks.rs:1079`–`1104`).
  Its write-time self-check compares **parsed JSON** — the file's value outside
  Folio's key `mcpServers.folio`, before and after the edit — **not bytes**,
  because Claude Code itself does not keep this file's bytes: it rewrites the
  file at every start and on its own `mcp add` and `remove`, with a 2-space
  indent, its own key order, its own state keys added and no trailing newline
  (S-4). That is the contrast with the hooks' `settings.json`, whose self-check
  compares the file with Folio's extent cut out, byte for byte
  (`attention_hooks.rs:1397`–`1418`), and keeps that rule.
- **`config.toml`: TOML through `toml_edit`**, the hooks installer's own
  comment-keeping splice, which keeps comments, key order and blank lines
  (`crates/bt-app/src/attention_codex.rs:1`–`6`, `:102`); its self-check stays
  byte for byte outside Folio's table. Folio puts **no marker comment inside
  `[mcp_servers.folio]`**, because a person's `codex mcp add` or `remove`
  re-serialises those tables and drops it; Folio's entry is known by its name
  and its program (below), and the uninstall mark lives in the uninstall table
  (§9). In S-5 a `codex mcp add` and `remove` of another server kept Folio's
  table and its values, `env_vars` included; `codex mcp remove folio` deletes
  the whole table, hand-added keys included.
- **Landed by `Config::land`** (`attention_hooks.rs:2120`–`2157`): atomic, a
  dated copy first, the link rules, and **the bytes replaced are the bytes that
  were read** — a file changed since it was read is not written. For
  `.claude.json` the file is read again immediately before the edit, and
  running Claude Code sessions are expected to be rewriting it at the same
  time: a write refused because the file changed is made again from a fresh
  read, a number of times bounded at the ticket, and never forced.

Claude Code's next write keeps Folio's entry as a value, in its own layout: in
S-4 the entry survived the vendor's own `add` and `remove` of another server
with its values unchanged.

**What the agent asks the person** (S-4, S-5). Adding a user-scope server asks
for no trust in either agent. Codex's `codex mcp add` asks nothing, and a
session started with no question about the new server; whether its
interactive screen asks at first use was not observed (S-5). Claude Code asks
for approval of a project's shared `.mcp.json` servers, not of a user-scope
entry (its MCP page, read 2026-11-30). A tool call then follows the agent's
own approval rules — in Codex, `default_tools_approval_mode` or a tool's
`approval_mode`, one of `auto`, `prompt`, `writes` and `approve`.
Registration adds no allow rules (TF Q4), so Folio writes no `approval_mode`
and leaves the agent's default in force; V9b may show Codex's effective mode,
read only. **The Agents page says both**: adding Folio's entry asks nothing in
the agent; the agent's own approval setting decides when it asks before calling
a Folio tool; and Folio's own card (C5) is asked on top of that where §5 says.

**Whose entry it is.** An entry named `folio` whose program is a copy of Folio
is Folio's, owned by its program operand as the hooks are
(`attention_hooks.rs:499`; `crates/bt-app/src/attention_ownership.rs:152`). An
entry named `folio` with another program is the person's, and Settings says so
as it does for hooks today (`CHANGELOG.md:27`). A moved copy repairs its entry
in place.

**Which configurations.** The one the pane's effective launch environment
names, as for the hooks; a configuration root first reported by a hook, where
Folio has not written its entry, gets a card offering the entry there; Folio
never searches the disk (Q36, ruled 2026-11-30).

## 8. Account switching

Three kinds of account, and what a switch of each does:

| account | switched where | what happens to Folio's services |
|---|---|---|
| the agent's own sign-in (claude.ai, ChatGPT) | in the agent | nothing: Folio's entry lives in the configuration folder, not in the sign-in. This is the switch after which claude.ai's hosted connectors must be reconnected, and Folio's need not be |
| a different configuration folder per account | the person's environment (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, or a wrapper that sets them) | the entry must be in each folder's user scope; the card of §7 offers it the first time a hook reports the folder (Q36); grants are keyed by the configuration root (§5), so *Always allow* under one folder does not carry to another |
| a connector's account (which mailbox or calendar: an app password or an ICS address pasted, a Google sign-in for calendar writes, §6.1) | Settings ▸ Agents, once | every agent uses the new current account at its next call; grants are per account, so *Always allow* for one mailbox does not carry to another; a card already shown keeps the account it named (§5) |

## 9. Uninstall

- **Two new marks** in the uninstall table, beside the hooks' three
  (`crates/bt-app/src/uninstall.rs:176`–`207`): *Claude Code MCP entry* and
  *Codex MCP entry*, per copy, removed by the same edit as §7's, with the same
  self-check: every value of `.claude.json` outside Folio's key kept (Claude
  Code does not keep that file's bytes itself), every byte of `config.toml`
  outside Folio's table kept. The marks live in the uninstall table, never as a
  comment inside an agent's file (§7).
- **The secrets go on every uninstall**, with or without `--purge`: the DPAPI
  blobs, the Keychain items, and a revocation of each calendar's OAuth tokens
  at Google tried once and reported in the uninstall's log. An app password
  can be revoked only at its provider: the uninstall's log names each mail
  account whose app password the person may want to revoke there. A token left
  behind is worse than a sign-in lost.
- **`grants.json` and `mcp-servers.json`** go with the secrets; a hosted
  server's own files are the server's.

## 10. Where it lives, and its interface

- **A new portable crate, `bt-mcp`**: the MCP messages, the server loop
  `folio mcp` runs, and the client the hosting uses; no Win32, so it joins the
  portable core's list (`docs/ARCHITECTURE.md` §3.3's layering).
- **`bt-platform`**: the tool endpoint (the pipe family), the secret store,
  the loopback listener for a sign-in, the HTTP methods, and the TLS socket
  over Schannel and Network.framework (§6.1).
- **`bt-app`**: the domain API's tool verbs (T1), the grant records (C5), the
  connectors, the hosting, and the Settings rows. Out of `Runtime`, as AR §12.3
  asks: the window reads the grant and account tables, it does not own them.

## 11. Test plan

- **The wire**: `folio mcp` answers `initialize`, `tools/list` and `tools/call`
  over stdio from a test harness; outside a pane it lists nothing; with Folio
  gone each call returns the structured error.
- **Identity**: a call carrying one pane's credential cannot name another pane;
  a credential of a closed session is refused; the agent program comes from the
  hook's line, not from the caller's say-so. Q37's four: a moved pane keeps its
  credential; a replaced session's credential and grants are refused; a card
  pending across a replacement authorises nothing; an agent's exit ends its
  run's access while its shell lives on.
- **The door**: each tool of §4 and §6 with and without a grant; *Always
  allow* recorded under its key, listed, revoked; a revoke cancelling a call in
  flight and stopping a hosted instance; a grant under one configuration root
  not honoured under another; a payload changed after the card refused; the
  never-always list refused on every route, a trusted server's `readOnlyHint`
  included; an untrusted server's `readOnlyHint` ignored; every answer and use
  an L2 line.
- **Registration**: install and remove on the hooks' fixture corpus of
  `.claude.json` files and `config.toml`s, comments and odd layouts included;
  the entry under `CLAUDE_CONFIG_DIR` and `CODEX_HOME` when set; `settings.json`
  and the project scopes never written, a shadowing project entry reported
  (a local-scope `folio` entry included); for `config.toml` the self-check
  refuses an edit that moved another byte, and for `.claude.json` one that
  changed another value, while a file the vendor reformatted between Folio's
  writes (another indent, another key order, no trailing newline) passes; a
  file changed between read and write is not written and is edited again from
  a fresh read; Claude Code's entry has no `env` map and Codex's has `env_vars`
  with both variables; no comment inside Folio's TOML table; Folio's table
  kept through a vendor's `mcp add` and `remove` of another server; ownership
  by operand; a person's own `folio` entry left alone.
- **The environment**: `folio mcp` under Codex with `env_vars` missing or
  short answers with the missing variable named, and no tools.
- **Connectors**: against local fakes (the house's test loopback server,
  `crates/bt-platform/src/loopback_server.rs:1`–`2`, and a fake IMAP and SMTP
  server over TLS with a test certificate): login over TLS only and never in
  the clear, a refused app password reported as one that no longer works,
  search, fetch, send and the Sent copy; an ICS corpus with recurrence rules,
  exceptions, cancellations and several `TZID`s, expanded over a range; the
  Calendar API's sign-in with PKCE and `state`, refresh, a lost token shown as
  *Sign in again*, sign-out with revocation; a send or an event write blocked
  until the card's answer; results in the untrusted envelope; no secret in
  any log, result or file but the store.
- **The acceptance run** (plan MC2, revision (k)): mail searched, read and
  sent over IMAP and SMTP against a real Gmail account with an app password,
  and against one other IMAP provider; a real calendar's events read from its
  ICS address, a recurring event and its exceptions included; an event created
  and changed, and an invitation answered, through the unverified client after
  its warning page.
- **Hosting**: a fake stdio server started on first call, its tools prefixed,
  a write class raising the card, its process tree gone when the session ends.
- **Uninstall**: both marks and all secrets removed; the evidence run on a
  clean VM shows the agents' files byte-identical to before install.
- **An evidence run** with Claude Code and Codex on the build box: register,
  restart each agent, call `pane_list`, `card_ask` and `mail_search`; both
  `FOLIO_TOOL_*` variables arrive in `folio mcp` under each agent; Codex's
  interactive screen watched for a question about the new server.

## 12. Questions

In the plan, §6: **Q32** (Google's review of the mail scopes), **Q35** (how far
*Always allow* reaches), **Q36** (which configurations get the entry), **Q37**
(the foundations inside 0.5.0). All four were ruled on 2026-11-30, after
Codex's review: Q36 and Q37 as recommended, Q32 as recommended with a fact to
verify with Google first (§6.1), Q35 with the review's additions (§5, §6.2,
§6.3). **Q32 was closed on 2026-12-01** (plan revision (k)): Folio does not use
the Gmail API, so Google's answer on "through a third-party server" is no
longer needed; the question would return only if Folio ever asked for a
restricted scope.

**Open items from the ruling of 2026-12-01** (answered at MC2's ticket): the
calendar scopes asked and their class as Google's console shows it; how fresh
Google's ICS feed is; the TLS socket's bindings on both systems; Outlook's
road through Microsoft's OAuth, read when that release is planned.

**Open items from the spikes** (revision (j); answered at T6's ticket): Claude
Code's scope and precedence wording, re-read from the full page; when an
agent already running reads an added entry; whether Codex's interactive screen
asks anything at first use; each fact pinned again for the releases T6 ships
against (§7).
