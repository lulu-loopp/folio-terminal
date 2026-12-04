# MCP registration survey: how each agent takes Folio's entry (T6's pin, 2026-12-03)

**Purpose.** The plan's T6 row asks for "a release-pinned MCP/CLI survey per agent (stdio support, add/remove
grammar and scope, environment forwarding, reload, behaviour outside Folio)" before Folio writes its entry
(`docs/plans/roadmap-0.5-2026-09-27.md`, T6; the MCP note `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
§7, §12). Spikes S-4 and S-5 (2026-12-01, the coordinator's records: `trace/tickets-05/spikes/SPIKES-2026-12-01.md`)
measured the first facts for Claude Code 2.1.332 and codex-cli 0.166.0. This survey re-reads them against the
full pages, answers the three items the spikes left open, and records the same facts for the other agents the
coverage survey names (`docs/plans/agents/agent-coverage-survey-2026-09-22.md`), which 0.5.0 does not register.

**Method.** Each fact carries its kind:
- **measured**: spike S-4 or S-5 ran the agent against a throwaway configuration folder (2026-11-30/12-01);
- **page**: the vendor's documentation page named in §5, read on the date given there;
- **source**: the vendor's own published source at the named tag, read on 2026-12-03;
- **changelog**: the vendor's changelog, read on 2026-12-03;
- **unknown**: nothing read or measured settles it; it is said so, with what would settle it.

This survey ran no agent and wrote no agent file. The person's own configuration was read only to hash it, before
and after (the ticket's report records the hashes).

**Releases pinned.**

| agent | measured | read | newest on 2026-12-03 |
|---|---|---|---|
| Claude Code | 2.1.332 (S-4) | pages and changelog as of 2.1.336 | 2.1.336 |
| Codex CLI | 0.166.0 (S-5) | source at `rust-v0.166.0` and `rust-v0.173.0` | 0.173.0 (0.175.0 in alpha) |

## 1. Claude Code

| fact | what holds | kind |
|---|---|---|
| Scopes and files | Three scopes. *Local* (the default of `claude mcp add`): "stored in `~/.claude.json` under that project's path". *Project*: `.mcp.json` at the project root. *User*: "stored in `~/.claude.json`", "available across all projects on your machine". | page (MCP) |
| `CLAUDE_CONFIG_DIR` | Moves `.claude.json` with every other configuration file: "The same applies to `.claude.json`, which otherwise sits at `~/.claude.json`." `--scope user` wrote `<CLAUDE_CONFIG_DIR>/.claude.json` and a `backups` folder beside it. | page (directory, read 2026-11-30); measured |
| Precedence | "1. Local scope 2. Project scope 3. User scope 4. Plugin-provided servers 5. claude.ai connectors". "The entire server entry from that source is used; fields are not merged across scopes." Scopes are matched by name; plugins and connectors by endpoint, "so one that points at the same URL or command as an enabled server above counts as a duplicate". | page (MCP), **re-read in full** (the spikes had a summary) |
| What the entry looks like | `"mcpServers": {"<name>": {"type": "stdio", "command": …, "args": […], "env": {…}}}` at the top level of the file. `claude mcp add-json` writes the same shape. | measured; page |
| The add command | `claude mcp add [options] <name> -- <command> [args...]`, `-e`/`--env KEY=value` (repeatable), `-s`/`--scope local\|project\|user`; `claude mcp add-json <name> '<json>'`; `claude mcp remove`. Without `--scope` it writes the **local** scope. | page (MCP) |
| The vendor rewrites the file | At every start and on its own `add`/`remove`: 2-space indent, its own key order, its own state keys, no trailing newline. Values outside the edited key survive. | measured |
| Environment a stdio server gets | **The parent's whole environment** (96 names in S-4, Folio's two variables included), plus the entry's `env` map, `CLAUDE_PROJECT_DIR` (since 2.1.139), and `CLAUDECODE` and `CLAUDE_CODE_SESSION_ID` (since 2.1.154). Two documented filters exist, neither of which names Folio's variables: subprocesses do not inherit `OTEL_*` (since 2.1.128), and `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1` strips "Anthropic and cloud provider credentials" (since 2.1.83). The credential-name scrub (names containing `TOKEN`, `SECRET`, `PASSWORD`, `KEY` or `AUTH`) applies to a project's or plugin's `headersHelper`, not to a user-scope stdio server. | measured (2.1.332); changelog; page (MCP) |
| `${VAR}` in an entry | Expanded in `command`, `args`, `env`, `url` and `headers`; an unset variable without a default stays as the literal text with a warning in `claude mcp list`. Folio's entry uses none. | page (MCP) |
| When the server starts | At session start, before the model is reached. | measured |
| A running session and an added entry | **Unknown for a user-scope entry.** The MCP page says nothing on it. The changelog says `/mcp` *Reconnect* "picks up `.mcp.json` edits without a restart" (2.1.139), which is the project file, and that `list_changed` refreshes a connected server's tools (2.1.0), which is not a new server. Until T6's evidence run measures it, Folio's words are "takes effect in the agent's next session". | page; changelog |
| What the person is asked | Project-scope `.mcp.json` servers: "Claude Code prompts for approval in interactive sessions before using project-scoped servers"; "A cloned repository can't approve its own servers." **No question for a user-scope entry** is documented, and none was seen. A tool call then follows the session's permission rules; a rule names a tool as `mcp__<server>__<tool>`, so the entry's name `folio` is part of every rule the person writes for Folio's tools. | page (MCP); measured |
| An organisation's policy | A `managed-mcp.json` at the system path the managed-MCP page names takes "exclusive control": from the next launch "users can't use the servers in `.mcp.json` and `~/.claude.json` files", and `claude mcp add` fails with *Cannot add MCP server: enterprise MCP configuration is active and has exclusive control over MCP servers*. An `allowedMcpServers` list with `serverCommand` entries blocks a stdio server whose command and arguments are not listed exactly; a blocked server "disappears from `/mcp` and `claude mcp list`" with no other signal. | page (managed MCP) |
| Oldest release | The `user` scope in `.claude.json` exists since 0.2.49 (renamed from *global*; *project* became *local*, and `.mcp.json` became *project*). `CLAUDE_CONFIG_DIR` is honoured "everywhere" since 1.0.6. Whether every release since then passes its whole environment to a stdio server is **unknown**: it was measured at 2.1.332 only. | changelog; measured |

## 2. Codex CLI

| fact | what holds | kind |
|---|---|---|
| File and scopes | "By default this is `~/.codex/config.toml`"; `CODEX_HOME` moves it. A project's `.codex/config.toml` is read for "trusted projects only"; "Untrusted projects skip project-scoped `.codex/` layers". | page (MCP, configuration reference); measured |
| The entry | `[mcp_servers.<name>]` with `command` (required), `args`, `env`, `env_vars`, `cwd`, `enabled`, `required`, `startup_timeout_sec` (default 10), `tool_timeout_sec` (default 60), `enabled_tools`, `disabled_tools`, `default_tools_approval_mode`, and `[mcp_servers.<name>.tools.<tool>] approval_mode`. An unknown key in a server table is accepted silently. | page; source; measured |
| `env_vars` | "Additional environment variables to whitelist for an MCP stdio server". An entry is a name, or a table `{ name = …, source = "local" \| "remote" }`; a plain name is `local`. Folio writes plain names. | page; source (`codex-rs/config/src/mcp_types.rs`, both tags) |
| The add command | `codex mcp add <name> --env K=V -- <command>…`, `--url` with `--bearer-token-env-var` and the OAuth flags. **No flag for `env_vars`**, `cwd` or timeouts. It re-serialises the `mcp_servers` tables and drops a comment inside them; `codex mcp remove <name>` deletes the whole table. | page; measured |
| Environment a stdio server gets | **Codex's default set only**, plus the names `env_vars` lists and the `env` map. On Windows the default set is 18 names (`APPDATA`, `COMSPEC`, `HOMEDRIVE`, `HOMEPATH`, `LOCALAPPDATA`, `PATH`, `PATHEXT`, `PROGRAMDATA`, `PROGRAMFILES`, `PROGRAMFILES(X86)`, `PROGRAMW6432`, `SHELL`, `SYSTEMDRIVE`, `SYSTEMROOT`, `TEMP`, `TMP`, `USERPROFILE`, `WINDIR`); on Unix `HOME`, `LOGNAME`, `PATH`, `SHELL`, `USER`, `__CF_USER_TEXT_ENCODING`, `LANG`, `LC_ALL`, `TERM`, `TMPDIR`, `TZ`. `FOLIO_TOOL_PIPE`, set but not listed, did not arrive; neither did `CODEX_HOME`. The list code is the same at both tags. | measured (Windows); source (`codex-rs/rmcp-client/src/utils.rs`) |
| When the server starts | "By default, an optional stdio server can wait until its first tool call if a usable cached tool list exists"; without a cached list "Codex starts the server when the thread starts" (`features.mcp_lazy_stdio_startup`, default `true`). So `folio mcp` may first run at the first call to a Folio tool, not at session start, and the tools Codex shows may be the cached list of an earlier Folio until then. The environment is the same either way: Codex's own, fixed when Codex started. | page (MCP, configuration reference) |
| A running session and an added entry | **Unknown.** The MCP page says the desktop app and the IDE ask for a restart after a server is edited and says nothing for the CLI. The source has an explicit operation, "Request MCP servers to reinitialize and refresh cached tool lists" (`Op::RefreshMcpServers`, `codex-rs/protocol/src/protocol.rs` at `rust-v0.173.0`), and a reload of the user configuration layer; whether the terminal interface re-reads `config.toml` for a server added after it started was not established. Until T6's evidence run measures it, Folio's words are "takes effect in the agent's next session". | page; source |
| Adding a server asks nothing | `codex mcp add` asks nothing, and a session started with no question about the new server. The documentation describes no trust step for a user-scope server; trust exists for projects only. | measured; page |
| What a tool call asks (the open item "does the interactive screen ask at first use") | **No question about the server; a question per tool call, decided by the tool's annotations.** The default approval mode is `auto` (`#[default] Auto` in `AppToolApproval`, both tags). Under `auto`, after the session's own approval policy has had its say (a policy that approves everything asks nothing), a call is asked unless the tool declares `readOnlyHint: true`, or declares both `destructiveHint: false` and `openWorldHint: false`; at 0.166.0 a tool that declares both `readOnlyHint: true` and `destructiveHint: true` is still asked, at 0.173.0 it is not. `prompt` asks every call, `writes` asks unless `readOnlyHint: true`, `approve` asks none. The screen the question uses was not observed (the throwaway folder had no sign-in). | source (`codex-rs/core/src/mcp_tool_call.rs`, `requires_mcp_tool_approval`, both tags); measured (the absence of a server question) |
| What the agent writes into Folio's table | **When the person answers a Folio tool's question with "always"**, Codex writes `approval_mode = "approve"` into `[mcp_servers.folio.tools.<tool>]` of the `config.toml` that holds the entry (the user's, or a trusted project's when that one defines the server), then reloads the user layer. That table is inside Folio's extent but is the person's answer, not Folio's. | source (`persist_custom_mcp_tool_approval_with`, both tags) |
| Oldest release | `env_vars` and `cwd` exist since **0.47.0** (commit `bdda762de`, "[MCP] Allow specifying cwd and additional env vars", #5246). Before it, a server's raw configuration has no `env_vars` field and ignores unknown keys, so Folio's entry loads but **neither variable reaches `folio mcp`**. The Windows default set took its 18 names in 0.127.0; it does not matter to Folio, whose variables are named in `env_vars`. | source (`rust-v0.46.0` `codex-rs/core/src/config_types.rs`; the tag comparisons) |

## 3. What T6 must support

**Two registration shapes in 0.5.0**, both written by Folio's own edit and never by the vendor's command (the MCP
note §7, unchanged by this survey):

1. **Claude Code, JSON, user scope**: `mcpServers.folio = {"type": "stdio", "command": <Folio's program>, "args": ["mcp"]}`
   at the top level of `.claude.json` in the folder `CLAUDE_CONFIG_DIR` names, or in the home folder; **no `env`
   map**; self-check by parsed value outside `mcpServers.folio`; a refused write made again from a fresh read.
2. **Codex, TOML, user scope**: `[mcp_servers.folio]` with `command`, `args = ["mcp"]` and
   `env_vars = ["FOLIO_TOOL_CAP", "FOLIO_TOOL_PIPE"]` in `config.toml` under `CODEX_HOME`, or `~/.codex`; no comment
   inside the table; byte-keeping outside it.

**What this survey adds to T6's brief** (the ticket decides each; none reopens a ruling):

- **Folio's extent in `config.toml` has two parts.** Folio owns the keys it writes in `[mcp_servers.folio]`; the
  `[mcp_servers.folio.tools.<tool>]` tables are the person's answers, written by Codex (§2). A repair keeps them;
  the uninstall removes them with the table, since they name Folio's tools only. The byte self-check keeps
  its rule outside `[mcp_servers.folio]`; inside it, a repair rewrites only the keys Folio owns and leaves the
  `tools` tables byte for byte.
- **The name `folio` is load-bearing.** Claude Code's permission rules name `mcp__folio__<tool>`, and Codex keys
  its saved answers under `mcp_servers.folio`. Renaming the entry loses every answer the person gave.
- **A shadow is most likely a local-scope entry.** `claude mcp add` writes the local scope unless told otherwise,
  and local beats user; a person who adds `folio` by hand in one project shadows Folio's entry there (the case
  V9b reports).
- **Policy can block the entry without a word.** Under a `managed-mcp.json`, or an allowlist of commands that
  does not list Folio's program with `mcp`, Claude Code does not load Folio's entry and shows nothing. V9b can say
  so only if it reads that policy; whether it does is V9b's ticket's.
- **Reload.** Neither agent is known to read an entry added while it runs: the Agents page says the entry takes
  effect in the agent's next session, and T6's evidence run measures whether a running session picks it up.
- **Tool annotations decide Codex's questions.** Under Codex's default, a Folio tool without `readOnlyHint: true`
  (or without `destructiveHint: false` and `openWorldHint: false`) is asked on every call until the person says
  "always". `pane_list`, `pane_read` and `recent_files` are class *read* in the MCP note §4 and can say so; the
  tools that open, focus, send or ask are not. Which annotations MC1 declares is MC1's
  ticket's, and the Agents page's sentence on the agent's own approval stays true either way.
- **Oldest releases.** Folio reads no agent version, and the entry is the same for every release. The documented
  floors are Claude Code 1.0.6 (user scope in `.claude.json`, `CLAUDE_CONFIG_DIR` honoured) and Codex 0.47.0
  (`env_vars`). Under an older Codex, `folio mcp` starts without either variable and answers with the refusal that
  names the missing one (the MCP note §2), which is the honest outcome. T6 states support as these floors,
  verified at the releases its evidence run uses.

**An agent that cannot carry Folio's variables.** In 0.5.0, only **Codex before 0.47.0**: it has no way to forward
a variable from its own environment to a stdio server (its `env` map holds literal values, and a per-pane value
cannot live in a shared file). Claude Code carries both by inheritance, and Codex since 0.47.0 by `env_vars`. Of
the agents in §4, Copilot CLI needs the values named in its `env` map, and Gemini CLI would drop a variable whose
name contained `TOKEN`, `SECRET`, `PASSWORD`, `KEY`, `AUTH` or `CREDENTIAL` (`FOLIO_TOOL_CAP` and
`FOLIO_TOOL_PIPE` contain none of them, and the two names should stay that way).

## 4. The other agents (not registered in 0.5.0)

Recorded so the row after 0.5.0 starts from cited facts. Nothing here was measured; each row is its page or source
as read on 2026-12-03, and each is re-read when its row is planned.

| agent | user-scope file and entry | how a variable reaches the server | scopes and reload | kind |
|---|---|---|---|---|
| Gemini CLI (v0.72.0) | `mcpServers.<name>` in `~/.gemini/settings.json`; `gemini mcp add -s user` (the default scope is *project*, `.gemini/settings.json`) | The base environment minus a redaction: `GEMINI_API_KEY`, `GOOGLE_API_KEY` and names matching `*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*KEY*`, `*AUTH*`, `*CREDENTIAL*`; a variable named in the entry's `env` is "not subjected to the automatic redaction"; `$VAR` and `${VAR}` expand in `env` | `trust: true` "bypasses all tool call confirmations" for that server: Folio would write none (TF Q4). Whether the folder `GEMINI_CLI_HOME` names moves `settings.json` is in the coverage survey (§2), not on the MCP page | page (`docs/tools/mcp-server.md` on the main branch) |
| Qwen Code (v0.29.3) | `mcpServers.<name>` in `~/.qwen/settings.json`; `qwen mcp add --scope user` (user is its default) | `env` map; the page does not say what is inherited (unknown) | "Interactive sessions that load servers from `settings.json` pick up `mcpServers` changes without a restart (hot reload)"; **in an untrusted folder "the session skips MCP connections, including servers configured at user scope"** | page (`docs/users/features/mcp.md`) |
| Kimi Code (main branch, 2026-12-02) | `~/.kimi-code/mcp.json`, or `$KIMI_CODE_HOME/mcp.json` | **The whole process environment**, then the entry's `env` (`mergeStdioEnv`) | A project's `.kimi-code/mcp.json` overrides by name, and may set only `enabled` and the tool lists over a user entry; edits apply "only to sessions created later"; "Sessions in the same project share underlying MCP connections" (whether that sharing ever spans two panes is **unknown**; if it did, one `folio mcp` would serve two panes with the first pane's credential) | page (`docs/en/customization/mcp.md`); source (`packages/agent-core-v2/src/mcpCore/client-stdio.ts`) |
| Copilot CLI (1.0.105 installed) | `mcpServers.<name>` with `"type": "local"` in `~/.copilot/mcp-config.json`; `COPILOT_HOME` "replaces the entire `~/.copilot` path" | "The `PATH` variable and a small set of platform-specific environment variables are automatically inherited … Other required environment variables must be configured here"; configuration values expand `$VAR` and `${VAR}`, so the entry would name `"FOLIO_TOOL_CAP": "${FOLIO_TOOL_CAP}"` (not measured) | Project `.mcp.json` and `.github/mcp.json` "take precedence"; `/mcp add` is "available immediately without restarting"; a file edit's timing is not stated | page (add MCP servers; configuration-folder reference, truncated after its settings) |
| OpenCode | `mcp.servers.<name>` with `"type": "local"` and `command` as an array; `opencode mcp add --global` | "String variables added to OpenCode's inherited process environment" (`environment`) | "A higher-precedence project config replaces the entire server object with the same name"; file paths are not named on that page | page (`opencode.ai/docs/mcp-servers/`) |
| Cursor CLI | **unknown** | **unknown** | Cursor's documentation addresses for MCP redirected to another host on 2026-12-03 and were not read | — |

## 5. Sources

Read on 2026-12-03 unless marked.

- Claude Code: `https://code.claude.com/docs/en/mcp.md` (the whole page, in two reads);
  `https://code.claude.com/docs/en/managed-mcp.md`; `https://code.claude.com/docs/en/claude-directory` (read
  2026-11-30 for S-4); the changelog, `CHANGELOG.md` of `anthropics/claude-code` at 2.1.336 (entries cited by
  release above).
- Codex: `https://learn.chatgpt.com/docs/extend/mcp?surface=cli` (the address
  `https://developers.openai.com/codex/mcp` redirects there; the page was not truncated);
  `https://learn.chatgpt.com/docs/config-file/config-reference` (truncated after `skills.config`; the rows cited come
  before the cut); `openai/codex` source at `rust-v0.166.0` and `rust-v0.173.0`: `codex-rs/config/src/mcp_types.rs`,
  `codex-rs/rmcp-client/src/utils.rs`, `codex-rs/core/src/mcp_tool_call.rs`, `codex-rs/protocol/src/protocol.rs`
  (0.173.0); at `rust-v0.46.0`: `codex-rs/core/src/config_types.rs`; commit `bdda762de` (#5246) and its first tag.
- Gemini CLI: `google-gemini/gemini-cli` `docs/tools/mcp-server.md`, main branch, latest release v0.72.0.
- Qwen Code: `QwenLM/qwen-code` `docs/users/features/mcp.md`, main branch, latest release v0.29.3.
- Kimi Code: `MoonshotAI/kimi-code` `docs/en/customization/mcp.md` and
  `packages/agent-core-v2/src/mcpCore/client-stdio.ts` (last changed 2026-12-02), main branch.
- Copilot CLI: `https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers` and
  `https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-config-dir-reference` (truncated; the
  passages cited come before the cut).
- OpenCode: `https://opencode.ai/docs/mcp-servers/`.
- Cursor CLI: `https://cursor.com/docs/cli/mcp` and `https://cursor.com/docs/context/mcp`, both redirected to
  another host; not read.
