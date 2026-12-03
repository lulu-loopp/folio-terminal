# Agent coverage survey: how coding-agent CLIs say "I am waiting for you" (2026-09-22)

**Landed 2026-12-03 (plan row G1, ticket T-05-ENTRANCE-AND-SURVEY).** This survey replaces the 2026-09-20
survey that stood at `docs/plans/agents/agent-survey-2026-09-20.md` (kept in the history). §1–§5 are the
survey as written on 2026-09-22 and are not re-measured: "today" in them means Folio as it stood that day.
§6 is new: the adapter order the plan's G1 row asks for. This survey covers how an agent says it is waiting;
how each agent registers an MCP server, which G1 does not cover, is T6's survey,
`docs/plans/agents/mcp-registration-survey-2026-12-03.md`.


**Purpose.** Base 0.5 "attention routing" priorities on a cited table instead of on anecdote.
**Method.** Official docs and source, read on 2026-09-22 at the release named in the Source column. Four research passes: Claude/Codex; Gemini/Qwen/OpenCode; Cursor/Amp/Cline/Goose; Aider/Kimi/Copilot plus a sweep for other agents. Two closed-source CLIs were read from their shipped bundles: Cursor's JS package, and Copilot's last readable JS (1.0.63). Amp's binary is not readable, so Amp rests on docs only. **Nothing here was re-measured on a real ConPTY.** The only recordings on file are the 2026-08-25 ones (`docs/plans/attention/evidence-cli-survey-2026-08-25.md`, Claude 2.1.241 and Codex 0.144.4).
**What Folio does today.**
- Hook/pipe adapters exist for Claude Code, Codex and Copilot (`crates/bt-app/src/attention_map.rs`, `attention_hooks.rs`, `attention_codex.rs`, `attention_copilot.rs`).
- pi has a turn-end row only.
- The OSC lane (`OSC_ROWS`) takes `1337;RequestAttention`, `OSC 9`, `OSC 777` and BEL. `OSC 99` is named in the vocabulary but has no parser (`attention.rs:293`).
- Folio sets `TERM_PROGRAM=Folio` (`crates/bt-pty/src/lib.rs:135`) and sends `?1004` focus reports (`crates/bt-term/src/adapter.rs:786`).

## 1. Adoption (looked up 2026-09-22)

**Sources:** GitHub stars from `gh api repos/<r>`; weekly downloads from api.npmjs.org or pypistats.org for 2026-09-15..21.
**Caveat:** npm counts include CI installs. Claude Code's native installer and Codex's standalone binary are not counted.

| # | Agent | Weekly downloads | Stars | Note |
|---|---|---|---|---|
| 1 | OpenAI Codex CLI | 14,692,991 (`@openai/codex`) | 125,967 | |
| 2 | Claude Code | 8,669,665 (`@anthropic-ai/claude-code`) | 147,654 | Native installer not counted |
| 3 | pi (earendil-works/pi) | 2,472,858 (`@earendil-works/pi-coding-agent` 1,836,365 + `@mariozechner/…` 636,493) | 108,535 | Missing from the owner's list |
| 4 | OpenCode | 1,665,504 (`opencode-ai`) | 209,417 | |
| 5 | GitHub Copilot CLI | 1,039,501 (`@github/copilot`) | 11,195 | Repo is an issue tracker |
| 6 | Gemini CLI | 289,730 (`@google/gemini-cli`) | 107,130 | |
| 7 | Aider | 68,562 (PyPI `aider-chat`) | 49,118 | Last push 2026-05-22 |
| 8 | Qwen Code | 56,787 (`@qwen-code/qwen-code`) | 28,072 | Gemini CLI fork |
| 9 | Goose | 10,640 CLI asset downloads of v1.51.0 in its first 5 days (GitHub releases); not on npm | 54,570 | Repo moved to aaif-goose/goose |
| 10 | Cline CLI | 37,134 (`cline`) | 69,081 | Stars mostly from the IDE extension |
| 11 | Amp | 26,874 (`@ampcode/cli`); the platform packages double-count | closed source | |
| 12 | Kimi Code | 25,966 (`@moonshot-ai/kimi-code`) + 8,536 (PyPI `kimi-cli`, legacy) | 7,613 + 11,421 | kimi-cli is archived |
| 13 | Kilo Code CLI | 22,341 (`@kilocode/cli`) | 27,392 (shared with the extension) | OpenCode fork |
| 14 | Crush (Charm) | 5,144 npm; 5,186 v0.96.1 assets | 28,247 | Mostly installed via brew/Go |
| 15 | Cursor CLI | not on npm: **unknown** | 33,248 (`cursor/cursor`, an issue tracker) | |

**Below the line:** Auggie (24,286 npm, 281 stars), OpenHands CLI (PyPI `openhands` 8,082), Factory Droid (~12k npm), Continue `cn` (2,953) and iFlow (251). Warp is a terminal, not an agent CLI.

## 2. Waiting signals and prompts

**Legend:**
- **Hook** = the user config runs a command on an event, with a JSON payload.
- **Notify** = a terminal notification escape sequence.
- **Focus** = the agent enables `?1004` and stays silent while the window has focus.
- **"Folio today"** = what an agent emits in a Folio pane with `TERM_PROGRAM=Folio` and default config.

| Agent | Machine-readable waiting signal | Folio today (defaults) | Permission prompt on screen |
|---|---|---|---|
| **Claude Code** 2.1.280 | **Hooks:** `PermissionRequest` fires immediately. `Notification` types: `permission_prompt` and `elicitation_dialog` (sent only after ~6 s without typing), `idle_prompt` (~60 s), `agent_needs_input`. Turn end: `Stop`. A hook can return `terminalSequence`; allowed are OSC 0/1/2/9/99/777 and BEL, and **OSC 1337 is rejected**. `preferredNotifChannel=auto` notifies only in iTerm2, Ghostty and Kitty. `OSC 9;4` progress is sent only to ConEmu, Ghostty and iTerm2. Title changes over OSC but carries no waiting state. Focus reporting (`?1004`): recorded 2026-08-25, not documented. | Hooks via Folio's installer: **covered**. Without hooks: no signal. | "Do you want to proceed?" with 1 Yes / 2 Yes, and don't ask again for … / 3 No, and tell Claude …; Esc cancels. Text is fixed. Modes: default, acceptEdits, plan, auto, dontAsk, bypassPermissions. |
| **Codex CLI** 0.156.0 | **Hooks:** `PermissionRequest`, `Stop`, `UserPromptSubmit` and 9 others; there is **no Notification hook**. **`notify`** (legacy) fires on `agent-turn-complete` only. `tui.notifications` types: `approval-requested`, `agent-turn-complete`, `plan-mode-prompt`, `async-question`. `notification_method=auto` sends OSC 9 only to Ghostty, iTerm2, Kitty, Warp and WezTerm; **everyone else gets BEL**. Focus reporting is on (condition `unfocused`). Title `[ ! ] Action Required` via OSC 0. No `OSC 9;4`. | Hooks and `notify`: **covered**. Without them: BEL (now that Folio sends focus reports). | "Would you like to run the following command?" with `1. Yes, proceed (y)`, `2. Yes, and don't ask again … (p)`, `3. No, and tell Codex … (esc)`. Other headings: "…make the following edits?", "…grant these permissions?". Keys can be rebound through the approval keymap; text is fixed. |
| **pi** 0.87.1 | No built-in waiting signal and **no permission prompts by design** (security doc: it does not ask before tool calls). The extension API has `agent_settled`, `tool_call` (can block) and `ctx.ui.notify`. A shipped *example* extension sends OSC 777/99 or a Windows toast. `OSC 9;4` is available but defaults to off. Title: `pi - <session> - <cwd>`. | Turn end only, via Folio's existing row, and only if the user installed the example extension. | Only a project-trust prompt. Any gate comes from an extension (`examples/extensions/permission-gate.ts`). |
| **OpenCode** 1.18.32 | **Plugin bus:** `permission.asked`, `question.asked`, `session.status` (idle). Built-in notifications ("Permission needs input", "Question needs input") only when `attention.enabled`, which **defaults to false**. The protocol is chosen by terminal name: OSC 99, 777 or 9. **Unknown terminals get nothing.** `OPENTUI_NOTIFICATION_PROTOCOL` overrides the choice. Focus-gated. Title: `OC \| <session>`, no waiting state. No BEL. | **Nothing.** | "Permission required" box: Allow once / Allow always / Reject. ←/→ to choose, Enter, Esc rejects. Rules are allow, ask or deny per tool. |
| **Copilot CLI** 1.0.88 | **Hooks:** `notification` (fire-and-forget) with types `permission_prompt`, `elicitation_dialog`, `agent_idle` and three completion types. `permissionRequest` is a blocking gate. BEL is written to stdout (`beep`, per the 1.0.63 JS). The docs say it defaults to true, but changelog 1.0.55 says there is no bell at turn end unless enabled, so **the effective default is unclear**. `OSC 9;4` and OSC 777 go only to allow-listed terminals (XTVERSION + env). Focus reporting (`?1004`) is used. Title carries no waiting state. | Hooks: **covered** (Folio uses `notification`, not `permissionRequest`). | `1. Yes` / `2. Yes, and approve TOOL for the rest of the session` / `3. No, and tell Copilot … (Esc)`. Flags: `--allow-tool`, `--deny-tool`, `--allow-all`/`--yolo`. |
| **Gemini CLI** 0.60.0 | **Hooks exist now (the 2025-08 survey said there were none).** The `Notification` hook has one type, `ToolPermission`, fired on confirmation and observe-only. Turn end: `AfterAgent`. There is no idle event. Terminal notifications need `general.enableNotifications`, which **defaults to false**. With `method=auto`: iTerm2 gets OSC 9; Windows Terminal, VS Code, Alacritty and Apple Terminal get BEL; **anything else gets `OSC 777`**. Focus-gated. Title `✋ Action Required` / `◇ Ready` via OSC 0; `ui.dynamicWindowTitle` defaults to true. | Nothing by default. With notifications enabled: OSC 777 ("Gemini CLI needs your attention"), which Folio parses. | "Allow execution of …?", "Apply this change?". Options: Allow once / Allow for this session / Allow … all future sessions / Modify with external editor / No, suggest changes (esc). Keys can be rebound. Modes: default, auto_edit, yolo, plan. |
| **Aider** 0.86.0 | No hooks and no OSC sequences. With `--notifications` (**default False**), it runs before every prompt after an LLM turn: an OS notifier command, or BEL when none is available. On Windows the default is a PowerShell MessageBox. `--notifications-command` runs any command. The message is "Aider is waiting for your input", a turn-end signal rather than a permission signal. | Nothing. | `<question> (Y)es/(N)o[/(A)ll][/(S)kip all][/(D)on't ask again] [Yes]:`, then Enter. `--yes-always` skips it. Text is fixed. |
| **Qwen Code** 0.24.4 | **Hooks (Claude-style):** `PermissionRequest`, `Notification` (`permission_prompt`, `idle_prompt`, `elicitation_dialog`), `Stop`; `terminalSequence` output is supported. Notify: iTerm2 gets OSC 9, Kitty OSC 99, Ghostty OSC 777, **everyone else BEL** (`general.terminalBell` defaults to true). Focus-gated. `OSC 9;4` goes to iTerm2, Ghostty, ConEmu and `WT_SESSION`. Title `✳︎` while awaiting confirmation. | BEL. | "Allow execution of: '…'?", "Apply this change?". Options: Yes, allow once / Always allow in this project / … / No, suggest changes (esc). Strings are translated (i18n). |
| **Goose** 1.51.0 | **Hooks:** `PreToolUse`, `PostToolUse`, `Stop`, `UserPromptSubmit`, …; **no permission event**. BEL on approval prompts and at turn end, but only with `GOOSE_CLI_BELL=true` (**default false**). Title `🪿 <dir>` is static. No OSC notifications. | Nothing. | "Goose would like to call the above tool, do you allow?" (cliclack select): Allow / Always Allow / Deny / Cancel. `GOOSE_MODE` defaults to `auto`, so approvals appear only in `approve` or `smart_approve`. |
| **Cline CLI** 3.0.64 | **Hooks** (executables in `.cline/hooks/`): `TaskComplete`, `PreToolUse`, …; **no approval event**. No BEL and no OSC notifications. Title shows the last prompt only. | Nothing. | "Approve tool call?" `[y] approve [n] deny`. **`--auto-approve` defaults to true**, except under ACP. |
| **Amp** (closed) | **Plugins:** `agent.end`, `tool.call` (can allow or reject), `ctx.ui.notify`. `amp.notifications.enabled` (default true) "plays notification sounds"; the mechanism is **unknown**. Title, `?1004`, OSC: **unknown**. | Unknown. | The docs say Amp does not ask before running tools. Prompts come from plugins (`ctx.ui.confirm`); the built-in layout is unknown. |
| **Kimi Code** 2.0.2 | **Hooks:** `PermissionRequest` ("just before waiting for user approval"), `Stop`, `Notification` (background tasks). Notify: iTerm2, WezTerm, Ghostty, Warp and Kitty get OSC 9; **everyone else BEL**. Default on, focus-gated. `OSC 9;4` when `WT_SESSION` or ConEmu. **Emits OSC 133 A/B/C**, the only agent found that does. | BEL. | `Approve <tool>?`: 1 Approve once / 2 Approve for this session / 3 Reject / 4 Reject with feedback; digits or Enter. Modes: `--yolo`, `--auto`. |
| **Kilo Code CLI** 7.7.7 | Inherits OpenCode's plugin bus. It also has a **private activity OSC**, `OSC 777;kilo;activity;1;<idle\|busy\|waiting\|…>`, re-sent every 5 s, but **only with `KILO_TERMINAL_ACTIVITY=1`** (source only, undocumented). | Nothing. | Allow once / Allow always / Reject (OpenCode's prompt). |
| **Crush** 0.96.1 | Notifies on permission, question and turn end. `options.notifications` is `auto`, `native`, `osc`, `bell` or `disabled`. With `auto`: SSH or macOS **probes for OSC 99** and falls back to 777; other local systems use native notifications only if the terminal reports focus. Hooks: `PreToolUse` only. `OSC 9;4` when `WT_SESSION`, Ghostty, iTerm2 or Rio. | Native OS toast on Windows if focus is reported (not verified). | Allow / Allow for Session / Deny; keys a/s/d. `--yolo`. |
| **Cursor CLI** 2026.09.18 (closed; JS bundle) | **Hooks:** `stop`, `beforeShellExecution`, `afterShellExecution`, `afterFileEdit`, `postToolUse`, `sessionStart` fire in the CLI (Cursor staff, forum t/148316); **no permission event**. Notify: Ghostty and Warp get OSC 777, iTerm2 OSC 9, Kitty and VS Code OSC 99, Apple Terminal BEL, **every other terminal nothing**. Focus-gated. The message is fixed ("Cursor needs your input"). Title is the chat name. Status line shows "Waiting for approval...". | Nothing. | Shell commands: "Run (once) (y)" / "Add Shell(x) to allowlist? (tab)" / "Run Everything (shift+tab)" / "Skip & tell the agent … (esc or n)". Allow and deny lists in `cli-config.json`; `--force`/`--yolo`. |

## 3. Screen, headless route, and whether Folio can announce itself

**Headless column:** "structured permission?" asks whether a host program receives approval requests as data.

| Agent | Screen | Headless; structured permission? | Can Folio announce itself? | Source (read 2026-09-22) |
|---|---|---|---|---|
| Claude Code | **Alt screen** (`tui:"fullscreen"`) is the default for anyone who started on or after 2026-05-06. Otherwise the main screen. `CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN=1` forces main. | `-p --output-format stream-json`, Agent SDK `canUseTool`, `--permission-prompt-tool`. **Yes.** | No terminal allowlist hook. Its own env-var reads include `TERM_PROGRAM` and `WT_SESSION`. Routes: `preferredNotifChannel=kitty\|ghostty\|iterm2` forces a sequence family, or a hook returns `terminalSequence`. | code.claude.com/docs/en/{hooks,settings-reference,fullscreen,cli-reference}.md; v2.1.280 binary strings |
| Codex | `tui.alternate_screen=auto` **uses alt screen** at 0.156 (test `alternate_screen_auto_uses_alt_screen`). The 0.144.4 recording on ConPTY was inline: **re-measure**. | `codex exec --json` has no approvals (forced `Never`). `codex app-server` JSON-RPC sends `item/*/requestApproval` and `requestUserInput`. **Yes** (experimental). `mcp-server` has been removed. | `TERM_PROGRAM=Folio` becomes Unknown, which gets BEL. Only `tui.notification_method="osc9"` (user config) or spoofing gives OSC 9. | openai/codex rust-v0.156.0: `codex-rs/terminal-detection/src/lib.rs`, `tui/src/notifications/mod.rs`, `tui/src/chatwidget/notifications.rs`, `hooks/src/legacy_notify.rs`, `bottom_pane/approval_overlay.rs`, `app-server-protocol/schema/json/ServerRequest.json` |
| pi | Main screen (`tuiMode:"regular"`); `fullscreen` is optional. | `--mode json`, `--mode rpc` (JSONL; extension UI dialogs forwarded), SDK. No ACP. | Extension only. It reads `TERM_PROGRAM`, `WT_SESSION` and `KITTY_WINDOW_ID`. | earendil-works/pi @898ab804: `packages/coding-agent/docs/{extensions,settings,rpc-extension-ui}.md`, `examples/extensions/notify.ts` |
| OpenCode | **Alt screen** (opentui default `alternate-screen`). `OTUI_USE_ALTERNATE_SCREEN` switches it. | `opencode serve`: SSE `GET /event` carries `permission.asked`; `POST /permission/:id/reply`; `opencode acp`; SDK. **Yes, the richest.** | **Yes, without spoofing:** set `OPENTUI_NOTIFICATION_PROTOCOL=osc777` in the pane env (source-only knob). `attention.enabled` must still be on. | anomalyco/opencode v1.18.32 `packages/tui/src/{attention.ts,feature-plugins/system/notifications.ts,config/index.tsx}`; anomalyco/opentui v0.4.5 `packages/core/src/zig/terminal.zig:502-545`, `renderer.ts:340` |
| Copilot CLI | **Alt screen, always** (`--alt-screen` removed in 1.0.12). | `-p --output-format json` denies instead of asking. `--acp` and the SDK send `permission.requested`. **Yes.** | Not on the allowlist, so no OSC 777 or `9;4`. Hooks are the clean route. | docs.github.com/en/copilot/reference/{hooks-configuration,copilot-cli-reference/cli-config-dir-reference}; github/copilot-cli `changelog.md` @57dd2440; npm 1.0.63 JS |
| Gemini CLI | Main screen (`ui.useAlternateBuffer` defaults to false). | `-o stream-json`: permission events **unknown**. `--acp` sends `requestPermission`: **yes**. | Unknown terminals already get **OSC 777** once notifications are enabled. Detection uses XTVERSION + `TERM_PROGRAM` + `WT_SESSION`; `notificationMethod` forces the method. | google-gemini/gemini-cli v0.60.0 (733edcb5): `packages/core/src/hooks/types.ts:43-54`, `packages/cli/src/utils/{terminalNotifications,windowTitle}.ts`, `settingsSchema.ts:274-290,798` |
| Aider | Main screen (prompt_toolkit + rich Live). | `--message`, Python scripting. No structured permission. | `--notifications-command` / `AIDER_NOTIFICATIONS_COMMAND`. | Aider-AI/aider main 5dc9490: `aider/io.py:43,807-870,1054-1103`, `aider/args.py:760,825` |
| Qwen Code | **Alt screen** by default (`ui.useTerminalBuffer=true`). | stream-json control protocol `can_use_tool`, `--acp`, SDKs. **Yes.** | Unknown terminals get BEL, and there is no setting to force a method. Hook `terminalSequence` works. | QwenLM/qwen-code v0.24.4: `packages/core/src/hooks/types.ts:20-45,934`, `packages/cli/src/{services/notificationService.ts,utils/osc.ts,ui/hooks/useTerminalProgress.ts}` |
| Goose | Main screen (rustyline + cliclack). | `goose run --output-format stream-json` (errors on approval in approve mode). `goose acp` / `goose serve`: `RequestPermissionRequest`. **Yes (ACP).** | `GOOSE_CLI_BELL=true` only. | aaif-goose/goose v1.51.0: `crates/goose-cli/src/session/{output.rs:126,mod.rs:1636,2167-2201}`, `crates/goose/src/hooks/`, `documentation/docs/guides/environment-variables.md:148` |
| Cline CLI | Alt screen (opentui default, inferred: no `screenMode` set). | `--json` NDJSON with `type:"ask"` lines; `--acp` sends `requestPermission`. **Yes.** | No terminal detection found. | cline/cline @a094678c: `apps/cli/src/tui/components/dialogs/tool-approval.tsx`, `src/acp/permissions.ts:115`, `sdk/packages/core/src/hooks/hook-file-config.ts` |
| Amp | Unknown. | `-x --stream-json` has no approval events. No official ACP (third-party `amp-acp`). | Unknown. | ampcode.com/docs/{cli/settings,customize/plugins,cli/streaming-json,tools}; npm `@sourcegraph/amp@0.0.1790121694` |
| Kimi Code | Main screen; `KIMI_CODE_TUI_FULL_SCREEN=1` switches to alt. | `kimi acp` sends `session/request_permission`; `kimi web` WebSocket exposes `pending_interaction`. **Yes.** | No setting to force a method, so hooks or ACP. | MoonshotAI/kimi-code 2.0.2 (6451f1e0): `apps/kimi-code/src/tui/utils/{terminal-notification,osc133}.ts`, `docs/en/customization/hooks.md` |
| Kilo Code CLI | Alt screen (opentui default). | `run --format json` (`permission.asked`), ACP. **Yes.** | **Yes:** `KILO_TERMINAL_ACTIVITY=1` in the pane env, then parse the kilo OSC 777. | Kilo-Org/kilocode @15d183fa: `packages/opencode/src/kilocode/cli/cmd/tui/terminal-activity.ts` |
| Crush | Alt screen (`v.AltScreen = true`). | `crush server` HTTP `/permissions/grant\|skip`. No ACP found. | **Yes, by capability:** it probes OSC 99, so answering the probe gets OSC 99. Or the user sets `notifications:"osc"`. | charmbracelet/crush v0.96.1: `internal/ui/model/ui.go:663-714,3634`, `internal/ui/notification/osc.go`, `internal/ui/dialog/permissions.go` |
| Cursor CLI | Main chat not on alt screen (Ink); pickers are. | `-p --output-format stream-json` has no approval events. `agent acp` sends `session/request_permission`. **Yes.** | No: only a fixed terminal table; `TERM_PROGRAM=folio` gets nothing. | downloads.cursor.com/lab/2026.09.18-9a7762b bundle (`src/notifications/factory.ts` = `7021.index.js`); cursor.com/docs/{cli/acp,hooks,cli/reference/permissions}; forum.cursor.com/t/148316 |

## 4. Who is cheap, who is screen-only, who has nothing

**Hook or event channel that fires on a permission wait (cheapest; one config template each):**
- Claude Code: `PermissionRequest`, `Notification`.
- Codex: `PermissionRequest`.
- Copilot CLI: `notification.permission_prompt`.
- Gemini CLI: `Notification/ToolPermission` (new since the last survey).
- Qwen Code: `PermissionRequest`, `Notification`.
- Kimi Code: `PermissionRequest`.
- OpenCode and Kilo: plugin `permission.asked`.
- Amp: plugin `tool.call`, but Amp rarely asks.

**Hooks exist but not for waiting (turn end only):**
- Cursor CLI: `stop`.
- Goose: `Stop`.
- Cline: `TaskComplete`.
- pi: extension `agent_settled`.
- Crush: `PreToolUse` only.
- Aider: `--notifications-command`, which fires before every prompt.

**Only on-screen text or terminal sequences to go on:** Aider without config (the prompt text above); Crush (its own notifier). Title states that carry a waiting sign: Codex `[ ! ] Action Required`, Gemini `✋ Action Required`, Qwen `✳︎`. Folio ruled title-sniffing out as a primary lane (`attention_map.rs` header).

**Neither (no machine signal of a wait at all):**
- pi: never asks, by design.
- Cline CLI: auto-approve defaults to true, and no approval hook.
- Amp: mechanism unknown.

**Structured headless or ACP route with permission events:**
- Claude (SDK), Codex (app-server), OpenCode (serve), Copilot, Gemini, Qwen, Kimi, Goose, Cline, Cursor, Kilo.
- **ACP alone covers eight of them**: Copilot, Gemini, Qwen, Kimi, Goose, Cline, Cursor, OpenCode/Kilo.

## 5. Recommendations for 0.5

1. **Add hook adapters for Gemini CLI, Qwen Code and Kimi Code as rows-plus-template, not code, and fix the pi entry. Next, an OpenCode plugin.**
   - *Evidence:* Gemini's `Notification`/`ToolPermission` hook (`gemini-cli v0.60.0 packages/core/src/hooks/types.ts:43-54`, fired from `scheduler/confirmation.ts:209`). Qwen's Claude-shaped `PermissionRequest` and `Notification.permission_prompt` (`qwen-code v0.24.4 types.ts:20-45,934`). Kimi's `PermissionRequest` (`kimi-code docs/en/customization/hooks.md`).
   - `attention_map.rs` already states that a family costs "a block of rows … and a configuration template", tested by `a_family_is_rows_and_nothing_else`.
   - By adoption, OpenCode (#4) matters more than all three together. It has no command hook, but its plugin bus carries `permission.asked`, and a small plugin file is still a template.
   - pi (#3 by downloads) needs no wait row: it has no prompts.
   - The 2025-08 survey's "Gemini has no hooks" is **obsolete** and should be marked so in `evidence-cli-survey-2026-08-25.md`.

2. **Make the generic OSC lane earn more before writing more adapters: add an `OSC 99` parser, and have Folio answer the capability probes that agents use.**
   - *Evidence:* with `TERM_PROGRAM=Folio`, Codex, Qwen and Kimi fall back to a bare BEL. Cursor and OpenCode send nothing (see "Folio today" in §2).
   - Agents that *probe* instead of whitelisting would pick Folio up for free: Crush queries OSC 99 support (`crush internal/ui/notification/osc.go`), opentui queries OSC 99 (`opentui ansi.zig:325`), and Gemini and Copilot send XTVERSION (`terminalCapabilityManager.ts`; Copilot 1.0.63 JS).
   - Folio has no OSC 99 parser (`attention.rs:293`, `bt-term/src/session.rs:1149` "Unwired"). Folio already answers XTVERSION with `Folio(<version>)` (`bt-term/src/adapter.rs:47`), but no agent's name table matches it.
   - Two things can be done without spoofing:
     - Set `OPENTUI_NOTIFICATION_PROTOCOL=osc777` in pane environments (OpenCode, Kilo).
     - File one upstream request each with Codex (`supports_osc9` whitelist, `terminal-detection/src/lib.rs`), Cursor and Kimi to add Folio, or better, to probe.
   - **Do not** set `TERM_PROGRAM` to another terminal's name: it changes unrelated behaviour in every agent.

3. **Treat ACP as the 0.5 "answer from the tab" channel, and keep hooks and OSC for "who is waiting".**
   - *Evidence:* eight surveyed agents send permission requests as structured ACP `session/request_permission`: Copilot `--acp`, Gemini `--acp` (`acpSession.ts:771`), Qwen `--acp`, `kimi acp`, `goose acp`, Cline `--acp`, Cursor `agent acp`, and `opencode acp`. Codex has an equivalent in app-server `requestApproval`, and Claude in the SDK's `canUseTool`.
   - Answering from a tab by injecting keystrokes into a TUI would need per-agent key maps. Those differ (`y`/`p`/Esc, digits, `a`/`s`/`d`) and some are rebindable (Codex keymap, Gemini `keybindings.json`).
   - So a keystroke answer is fragile for interactive panes. It becomes a first-class action only for panes Folio itself launched over ACP.
   - Hooks stay the detection lane for the interactive TUIs people already run. Most of those TUIs are on the alt screen now: Claude (fullscreen default), Copilot, OpenCode, Qwen, Crush, and Codex per 0.156 source. That makes screen-text matching even less attractive.
   - **Re-measure Codex's alt-screen behaviour on ConPTY:** source and the 2026-08-25 recording disagree.

**Unknowns carried forward:**
- Amp's notification mechanism, screen mode and terminal detection.
- Cursor CLI's adoption.
- Whether Gemini's `stream-json` carries permission events.
- Copilot `beep`'s effective default.
- Whether Claude Code's title uses OSC 0 or 2.

## 6. The adapter order (G1, 2026-12-03)

The order below follows §5's evidence: the cheapest signal first (a hook that fires on a permission wait, one
configuration template each), then the generic lane every remaining agent shares, then agents that only say
their turn ended. Adoption (§1) breaks ties. Each step is a plan row's work, named in brackets; this section
orders them and decides nothing else.

| step | agents | what is added | why here |
|---|---|---|---|
| 0 (built) | Claude Code, Codex, Copilot CLI | hook adapters (`attention_map.rs`, `attention_hooks.rs`, `attention_codex.rs`, `attention_copilot.rs`) | the three adapters Folio already has |
| 1 | Gemini CLI, then Qwen Code, then Kimi Code | rows and a configuration template each, through one Claude-shaped hook reader (G2) | each has a hook that fires on a permission wait (§4); Gemini has the most adoption of the three (§1); Qwen's events follow Claude Code's shape and Kimi's use its event names (`PermissionRequest`, `Stop`, `Notification`) |
| 2 | OpenCode, then Kilo Code | a small plugin file as the template, listening for `permission.asked` | OpenCode is fourth by adoption and has no command hook, only its plugin bus (§2, §4); Kilo inherits it |
| 3 | every agent at once | an `OSC 99` parser; `OPENTUI_NOTIFICATION_PROTOCOL=osc777` in the pane environment; answers to the capability probes agents send (§5 item 2) | no adapter per agent; it lifts the agents that today fall back to a bare BEL or send nothing |
| 4 | Cursor CLI, Goose, Cline CLI, Crush, Aider | turn-end rows only (`stop`, `Stop`, `TaskComplete`, Crush's notifier, `--notifications-command`) | none of them has an event for a permission wait (§4) |
| — | pi, Amp | nothing | pi never asks; Amp's mechanism is unknown (§4) |

**Answering from the tab** is not an adapter step: §5 item 3 keeps keystroke answers out of interactive panes
and makes ACP the route for panes Folio itself starts, which is later than 0.5.0. **Upstream requests** to add
Folio to an agent's terminal table wait for the owner's word (2026-09-23: "once we have a few hundred stars").
**What is re-measured before a step is built**: the row's release, its hook names, and the screen mode, on a
real ConPTY, since nothing in §2–§3 was measured there (Method, above).
