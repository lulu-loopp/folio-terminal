//! **Folio's one MCP entry in each agent's user scope: written, repaired and removed** (T6; 0.5.0
//! T-05-REGISTRATION; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §7, §9, "the
//! note" below; spikes S-4 and S-5; `docs/plans/agents/mcp-registration-survey-2026-12-03.md`).
//!
//! Every agent starts `folio mcp` from one entry named `folio` in its own configuration. Folio
//! writes that entry itself, by its own edit, and never through the vendor's `mcp add`: neither
//! vendor's command keeps the person's file as it was (the note §7).
//!
//! - **Claude Code**: the top-level `mcpServers.folio` of `.claude.json`, in the folder
//!   `CLAUDE_CONFIG_DIR` names, or in the home folder when it names none — *beside* `~/.claude`,
//!   not in it; never `settings.json`, never a project's `.mcp.json`, never the private project
//!   entries inside `.claude.json`. The entry is `{"type": "stdio", "command": <this copy>,
//!   "args": ["mcp"]}`, with **no `env` map**: Claude Code hands a stdio server its whole
//!   environment (S-4), so the pane's `FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE` arrive by inheritance.
//!   The edit is the hooks' span splice (`attention_hooks::splice`), which changes only Folio's
//!   extent; its check is **by value** ([`claude_kept`]), because Claude Code rewrites this file whole
//!   at every start in its own layout. The file is read again just before it is replaced, and the
//!   replace goes ahead only when it still holds **the whole value that was read, Folio's own key
//!   included** ([`claude_same`], `Config::land_by`): a file only reformatted since passes; a file
//!   in which any value changed — another program's, or `mcpServers.folio` itself after a person's
//!   edit or another copy's press — refuses that landing, so a landing never undoes a change made
//!   since its read. The whole operation is then made again from a fresh read, which sees the
//!   change and decides on it — it may land, keeping the change — at most [`LANDING_ATTEMPTS`]
//!   times in all, then refused, never forced (the coordinator's ruling Q-B and its acceptance of
//!   the stricter compare, 2026-12-05). A carry-pass repair is held to its own reason on every
//!   fresh read: an entry the person removed meanwhile stays removed ([`Purpose::Repair`]).
//! - **Codex**: `[mcp_servers.folio]` in `config.toml` in the folder `CODEX_HOME` names (by default
//!   `~/.codex`), with `command`, `args = ["mcp"]` and `env_vars = ["FOLIO_TOOL_CAP",
//!   "FOLIO_TOOL_PIPE"]`, which Codex needs to forward the two (S-5). **No comment inside it**, no
//!   `approval_mode`, no allow rule (TF Q4). Written by span edits read off `toml_edit`, and checked
//!   **byte for byte outside Folio's table** and by value ([`codex_kept`]). Folio owns the three keys
//!   it writes; every other key in its table and the `[mcp_servers.folio.tools.<tool>]` tables Codex
//!   writes when the person answers *always* are the person's — a repair keeps them byte for byte,
//!   and the uninstall takes them with the table (they name Folio's tools only).
//!
//! **Whose entry it is**: an entry named `folio` whose `command` is a copy of Folio
//! ([`ownership::folio_operand`]) is Folio's, owned by that program; one with another program is
//! the person's, never claimed and never changed ([`EntryOutcome::LeftTheirs`]); another living
//! copy's asks for the take-over the hooks ask for. **A project or local entry that shadows
//! Folio's is reported, never written** ([`claude_local_shadows`], [`project_shadow`]).
//!
//! **Where it is written**: the folder the account's environment names, and a folder a hook
//! reports — each first through the offer strip ([`crate::mcp_offer`], V6a), which the person
//! answers *Add* or *Not now*. Repaired at start by the carry pass's member
//! ([`run_mcp_entry_step`]): a gone copy's entry and this copy's drifted one, never a file with no
//! entry of Folio's. Removed by the uninstall's two marks, in every folder Folio wrote its entry
//! in — recorded in [`RECORD_FILE`] before each write — and the account's own.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use bt_platform::admission::WorkerCtx;
use bt_workbench::session::SessionId;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use toml_edit::{Array, DocumentMut, ImDocument, Item, Table};

use crate::attention_hooks::{Config, Landing, Standing, Unresolved, splice};
use crate::attention_ownership::{self as ownership, Decision, Form, HooksFound};
use crate::carry_pass::MemberAnswer;
use crate::i18n::Text;
use crate::tool_credential::{TOOL_CAP_VARIABLE, TOOL_PIPE_VARIABLE};
use crate::update_trial::Writer;

/// The name of Folio's entry in every agent. **Load-bearing**: Claude Code's permission rules name
/// `mcp__folio__<tool>`, and Codex keeps the person's answers under `mcp_servers.folio`.
pub(crate) const ENTRY_NAME: &str = "folio";

/// Claude Code's top-level key for user-scope servers.
const CLAUDE_SERVERS: &str = "mcpServers";

/// Claude Code's key for a project's own state inside `.claude.json`.
const CLAUDE_PROJECTS: &str = "projects";

/// Codex's table of servers.
const CODEX_SERVERS: &str = "mcp_servers";

/// Codex's table of trusted and untrusted project folders.
const CODEX_PROJECTS: &str = "projects";

/// The variables Codex is told to forward to `folio mcp`, in this order.
pub(crate) const FORWARDED: [&str; 2] = [TOOL_CAP_VARIABLE, TOOL_PIPE_VARIABLE];

/// **How many times one write of `.claude.json` is made from a fresh read** before it is refused
/// (the coordinator's ruling Q-B, 2026-12-05): back to back, with no wait between — the next press,
/// the next answer or the next carry pass tries again.
pub(crate) const LANDING_ATTEMPTS: usize = 3;

/// **The record of the folders Folio wrote its entry in, and the ones the person answered *Not now*
/// for** — in the data folder, its own schema (the coordinator's ruling Q-C, 2026-12-05).
pub(crate) const RECORD_FILE: &str = "mcp-entries.json";

/// **Why an *Add* beside the carry pass's repair wrote nothing**, for the diagnostics line: the
/// latch is the agent's, not one file's (Codex's second pass of 2026-12-05, nit 1). The strip says
/// only that the entry was not added.
pub(crate) const REPAIR_HOLDS_THE_AGENT: &str =
    "the carry pass is repairing this agent's entry; the press wrote nothing";

/// The record's one schema version.
const RECORD_VERSION: u32 = 1;

/// **The two agents Folio registers itself with in 0.5.0**, in the uninstall's and the carry
/// pass's order.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum McpAgent {
    ClaudeCode,
    Codex,
}

impl McpAgent {
    pub(crate) const ALL: [Self; 2] = [Self::ClaudeCode, Self::Codex];

    /// Its place in [`Self::ALL`], the uninstall's mark index.
    #[must_use]
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::ClaudeCode => 0,
            Self::Codex => 1,
        }
    }

    /// The word the diagnostics line and the record name it by.
    #[must_use]
    pub(crate) const fn tag(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    /// The program's own name, as the offer says it. A product name, the same in every language.
    #[must_use]
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The file the entry is in, inside the agent's configuration folder.
    #[must_use]
    pub(crate) const fn file_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => ".claude.json",
            Self::Codex => "config.toml",
        }
    }

    /// The agent an attention line's family names, when it is one Folio registers with.
    #[must_use]
    pub(crate) fn of_family(family: &str) -> Option<Self> {
        if family == crate::attention_map::CLAUDE_CODE {
            Some(Self::ClaudeCode)
        } else if family == crate::attention_map::CODEX {
            Some(Self::Codex)
        } else {
            None
        }
    }
}

/// **The folder the agent's entry is in, as the account's environment names it**
/// ([`crate::attention_hooks::AGENT_HOMES`]).
#[must_use]
pub(crate) fn account_folder(agent: McpAgent) -> Option<PathBuf> {
    match agent {
        McpAgent::ClaudeCode => claude_folder_from(
            crate::attention_hooks::agent_variable("CLAUDE_CONFIG_DIR"),
            crate::attention_hooks::agent_variable(bt_platform::home_variable()),
        ),
        McpAgent::Codex => crate::attention_codex::config_dir(),
    }
}

/// **Claude Code's `.claude.json` folder**: the folder `CLAUDE_CONFIG_DIR` names when it names one,
/// otherwise the home folder itself — not `~/.claude`, where `settings.json` is (S-4; Claude Code's
/// directory page: "The same applies to `.claude.json`, which otherwise sits at `~/.claude.json`").
#[must_use]
pub(crate) fn claude_folder_from(
    named: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    if let Some(named) = named.filter(|named| !named.is_empty()) {
        return Some(PathBuf::from(named));
    }
    home.filter(|home| !home.is_empty()).map(PathBuf::from)
}

/// The file `agent`'s entry is in, in `folder`.
#[must_use]
pub(crate) fn entry_file(agent: McpAgent, folder: &Path) -> PathBuf {
    folder.join(agent.file_name())
}

// ── What a file holds ────────────────────────────────────────────────────────────────────────

/// **The `folio` entry a file holds, read before any edit.**
#[derive(Clone, Debug, Eq, PartialEq)]
enum EntryRead {
    /// No entry named `folio`.
    Absent,
    /// An entry of a copy of Folio's: its program, and whether it is in today's form for `exe`.
    Ours { owner: PathBuf, today: bool },
    /// An entry named `folio` with another program — the person's. What its `command` says.
    Theirs(String),
}

/// **What one agent's file holds, as the carry pass and the offer read it.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EntryFound {
    /// The hooks' classification of Folio's entry ([`HooksFound`]): none, this copy's, drifted, a
    /// gone copy's, a living other copy's, an owner the machine will not say about, a file this
    /// build cannot read or will not edit.
    Found(HooksFound),
    /// An entry named `folio` with another program: the person's (Q-D), never claimed.
    Theirs(String),
}

impl EntryFound {
    /// The word the diagnostics line names it by.
    #[must_use]
    pub(crate) fn diagnostic_word(&self) -> &'static str {
        match self {
            Self::Found(found) => found.diagnostic_word(),
            Self::Theirs(_) => "theirs",
        }
    }

    /// The two states the carry pass writes without a question: a gone copy's entry and this
    /// copy's drifted one.
    #[must_use]
    pub(crate) fn wants_repair(&self) -> bool {
        matches!(self, Self::Found(found) if found.wants_repair())
    }
}

/// **How one press, repair or removal of Folio's entry ended.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EntryOutcome {
    Installed,
    /// **The entry was written and Folio's record of the folder could not follow** (0.5.0
    /// T-05-AGENTS-PAGE, Codex's second pass P2-4): the entry is on disk; the folder may be
    /// offered again, and a page says the record failed rather than that all went well.
    InstalledUnrecorded,
    Removed,
    Unchanged,
    /// Another living copy's entry stands; an install needs the person's take-over.
    TakeOverRequired(Vec<PathBuf>),
    /// A removal left another living copy's entry.
    LeftOther(Vec<PathBuf>),
    /// **An entry named `folio` with another program** (the coordinator's ruling Q-D,
    /// 2026-12-05): reported, never claimed, never changed. What its `command` says.
    LeftTheirs(String),
    Refused(&'static str),
}

/// What a file reads as, or the refusal of one this build cannot read.
fn entry_read(agent: McpAgent, text: &str, exe: &Path) -> Result<EntryRead, &'static str> {
    match agent {
        McpAgent::ClaudeCode => claude_entry_read(text, exe),
        McpAgent::Codex => codex_entry_read(text, exe),
    }
}

/// The owner a `command` names, or the person's entry.
fn read_command(command: Option<&str>, today: impl FnOnce() -> bool) -> EntryRead {
    match command.and_then(ownership::folio_operand) {
        Some(owner) => EntryRead::Ours {
            owner,
            today: today(),
        },
        None => EntryRead::Theirs(command.unwrap_or_default().to_owned()),
    }
}

// ── Claude Code: `.claude.json` ──────────────────────────────────────────────────────────────

/// Claude Code's entry for this copy, in its keys' order.
fn claude_entry(exe: &Path) -> [(&'static str, Json); 3] {
    [
        ("type", Json::from("stdio")),
        ("command", Json::from(exe.display().to_string())),
        ("args", Json::Array(vec![Json::from(crate::cli::MCP_VERB)])),
    ]
}

/// Whether an `env` map names one of Folio's two variables — the one `env` a repair takes out
/// (the coordinator's ruling Q-F, 2026-12-05); a person's own `env` with other names stays.
fn env_names_folio(env: &Json) -> bool {
    env.as_object()
        .is_some_and(|env| env.keys().any(|name| FORWARDED.contains(&name.as_str())))
}

/// Whether a `folio` value is this copy's entry in today's form: every key Folio writes as it
/// writes it, and no `env` naming Folio's variables. Keys the person added are theirs.
fn claude_entry_is_today(entry: &Json, exe: &Path) -> bool {
    let Some(object) = entry.as_object() else {
        return false;
    };
    claude_entry(exe)
        .iter()
        .all(|(key, value)| object.get(*key) == Some(value))
        && !object.get("env").is_some_and(env_names_folio)
}

/// The document's root object, its `mcpServers` and its `folio`, as spans — or the refusal of a
/// file whose shape this edit does not read (a root that is not an object, a key named twice, an
/// `mcpServers` that is not an object).
#[allow(clippy::type_complexity)]
fn claude_places<'d>(
    document: &'d splice::Document<'_>,
) -> Result<
    (
        Option<&'d splice::Node>,
        Option<&'d splice::Property>,
        Option<&'d splice::Property>,
    ),
    &'static str,
> {
    let unreadable = Text::AgentHooksUnreadable.text();
    let Some(root) = document.root.as_ref() else {
        return Ok((None, None, None));
    };
    if root.members().is_none() {
        return Err(unreadable);
    }
    let servers = root.member(CLAUDE_SERVERS).map_err(|_| unreadable)?;
    let Some(servers) = servers else {
        return Ok((Some(root), None, None));
    };
    if servers.value.members().is_none() {
        return Err(unreadable);
    }
    let folio = servers.value.member(ENTRY_NAME).map_err(|_| unreadable)?;
    Ok((Some(root), Some(servers), folio))
}

/// The `folio` entry `.claude.json`'s text holds.
fn claude_entry_read(text: &str, exe: &Path) -> Result<EntryRead, &'static str> {
    let document = splice::parse(text).map_err(|_| Text::AgentHooksUnreadable.text())?;
    let (_, _, folio) = claude_places(&document)?;
    let Some(folio) = folio else {
        return Ok(EntryRead::Absent);
    };
    let entry: Json = serde_json::from_str(&text[folio.value.start..folio.value.end])
        .map_err(|_| Text::AgentHooksUnreadable.text())?;
    let command = entry.get("command").and_then(Json::as_str);
    Ok(read_command(command, || claude_entry_is_today(&entry, exe)))
}

/// **Folio's entry as text, laid out where it is put**: its braces open where it stands and close
/// at `indent`, its keys one level in — over several lines when `pretty`, on one line otherwise —
/// in the order Folio writes them, each key spelled with the file's own colon.
fn claude_entry_text(exe: &Path, indent: &str, style: &splice::Style, pretty: bool) -> String {
    let inner = format!("{indent}{}", style.unit);
    let members: Vec<String> = claude_entry(exe)
        .iter()
        .map(|(name, value)| {
            format!(
                "{}{}{}",
                Json::from(*name),
                style.colon,
                splice::render(value, &inner, style, pretty)
            )
        })
        .collect();
    claude_braced(&members, indent, style, pretty)
}

/// `members` inside braces, one per line at `indent` plus one level when `pretty`, closing at
/// `indent`; on one line otherwise.
fn claude_braced(members: &[String], indent: &str, style: &splice::Style, pretty: bool) -> String {
    if !pretty {
        return format!("{{{}}}", members.join(","));
    }
    let nl = style.newline;
    let inner = format!("{indent}{}", style.unit);
    let lines: Vec<String> = members
        .iter()
        .map(|member| format!("{inner}{member}"))
        .collect();
    format!("{{{nl}{}{nl}{indent}}}", lines.join(&format!(",{nl}")))
}

/// `"folio": <entry>` at `indent`.
fn claude_folio_member(exe: &Path, indent: &str, style: &splice::Style, pretty: bool) -> String {
    format!(
        "{}{}{}",
        Json::from(ENTRY_NAME),
        style.colon,
        claude_entry_text(exe, indent, style, pretty)
    )
}

/// `"mcpServers": {"folio": <entry>}`, its member laid out at `indent`.
fn claude_servers_member(exe: &Path, indent: &str, style: &splice::Style, pretty: bool) -> String {
    let inner = format!("{indent}{}", style.unit);
    let folio = claude_folio_member(exe, &inner, style, pretty);
    format!(
        "{}{}{}",
        Json::from(CLAUDE_SERVERS),
        style.colon,
        claude_braced(&[folio], indent, style, pretty)
    )
}

/// Whether the document is laid out over several lines.
fn claude_pretty(document: &splice::Document<'_>) -> bool {
    document
        .root
        .as_ref()
        .is_none_or(|root| document.text[root.start..root.end].contains('\n'))
}

/// **`.claude.json` with Folio's entry put in (`install`) or taken out**, every value outside
/// `mcpServers.folio` as it was. `Ok(None)` when there is nothing to change. The caller has decided
/// whose the entry is; this edits Folio's extent only:
///
/// - **install, a file of whitespace**: the whole object, after its byte-order mark;
/// - **install, no `mcpServers`**: one member appended at the end of the root object;
/// - **install, no `folio`**: Folio's appended at the end of `mcpServers`;
/// - **install over Folio's own entry**: each of its three keys put right where it stands, a
///   missing one appended, an `env` naming Folio's variables taken out; every other key the person
///   added stays (Q-F);
/// - **removal**: the `folio` member and its separator; an `mcpServers` left empty stays `{}`,
///   Claude Code's own form after its `mcp remove`.
fn claude_edited(text: &str, exe: &Path, install: bool) -> Result<Option<String>, &'static str> {
    let document = splice::parse(text).map_err(|_| Text::AgentHooksUnreadable.text())?;
    let (root, servers, folio) = claude_places(&document)?;
    let style = splice::Style::of(&document);
    let pretty = claude_pretty(&document);
    let refused = Text::AgentHooksSpliceRefused.text();
    let edits = match (install, root, servers, folio) {
        (false, _, Some(servers), Some(folio)) => {
            let container = splice::Container::of(text, &servers.value).ok_or(refused)?;
            let deleted: Vec<bool> = servers
                .value
                .members()
                .unwrap_or_default()
                .iter()
                .map(|member| member.key_start == folio.key_start)
                .collect();
            let layout = container.layout(&style, pretty);
            container.edits(&deleted, &[], &style, &layout)
        }
        (false, ..) => return Ok(None),
        (true, None, _, _) => {
            let servers = claude_servers_member(exe, &style.unit, &style, true);
            let nl = style.newline;
            let written = format!(
                "{}{{{nl}{}{servers}{nl}}}{nl}",
                &text[..document.body],
                style.unit
            );
            return claude_checked(text, written, exe, install).map(Some);
        }
        (true, Some(root), None, _) => {
            let container = splice::Container::of(text, root).ok_or(refused)?;
            let layout = container.layout(&style, pretty);
            let member = claude_servers_member(exe, &layout.indent, &style, layout.pretty);
            let deleted = vec![false; root.members().unwrap_or_default().len()];
            container.edits(&deleted, &[member], &style, &layout)
        }
        (true, Some(_), Some(servers), None) => {
            let container = splice::Container::of(text, &servers.value).ok_or(refused)?;
            let layout = container.layout(&style, pretty);
            let member = claude_folio_member(exe, &layout.indent, &style, layout.pretty);
            let deleted = vec![false; servers.value.members().unwrap_or_default().len()];
            container.edits(&deleted, &[member], &style, &layout)
        }
        (true, Some(_), Some(_), Some(folio)) => claude_repair_edits(text, folio, exe, &style)?,
    };
    if edits.is_empty() {
        return Ok(None);
    }
    let written = splice::spliced(text, edits).ok_or(refused)?;
    claude_checked(text, written, exe, install).map(Some)
}

/// The edits that bring Folio's own entry to today's form where it stands.
fn claude_repair_edits(
    text: &str,
    folio: &splice::Property,
    exe: &Path,
    style: &splice::Style,
) -> Result<Vec<splice::Edit>, &'static str> {
    let refused = Text::AgentHooksSpliceRefused.text();
    let unreadable = Text::AgentHooksUnreadable.text();
    let Some(members) = folio.value.members() else {
        return Err(refused);
    };
    let container = splice::Container::of(text, &folio.value).ok_or(refused)?;
    let layout = container.layout(
        style,
        text[folio.value.start..folio.value.end].contains('\n'),
    );
    let inner = layout.indent.clone();
    let mut edits = Vec::new();
    let mut appended = Vec::new();
    for (key, wanted) in claude_entry(exe) {
        let found = folio.value.member(key).map_err(|_| unreadable)?;
        match found {
            Some(member) => {
                let value: Json = serde_json::from_str(&text[member.value.start..member.value.end])
                    .map_err(|_| unreadable)?;
                if value != wanted {
                    edits.push(splice::Edit {
                        start: member.value.start,
                        end: member.value.end,
                        text: splice::render(&wanted, &inner, style, layout.pretty),
                    });
                }
            }
            None => appended.push(format!(
                "{}{}{}",
                Json::from(key),
                style.colon,
                splice::render(&wanted, &inner, style, layout.pretty)
            )),
        }
    }
    let mut deleted = Vec::with_capacity(members.len());
    for member in members {
        let gone = member.key == "env"
            && serde_json::from_str::<Json>(&text[member.value.start..member.value.end])
                .is_ok_and(|env| env_names_folio(&env));
        deleted.push(gone);
    }
    if appended.is_empty() && !deleted.contains(&true) {
        return Ok(edits);
    }
    edits.extend(container.edits(&deleted, &appended, style, &layout));
    Ok(edits)
}

/// [`claude_kept`], as the edit's answer.
fn claude_checked(
    before: &str,
    written: String,
    exe: &Path,
    install: bool,
) -> Result<String, &'static str> {
    if claude_kept(before, &written, exe, install) {
        Ok(written)
    } else {
        Err(Text::AgentHooksSpliceRefused.text())
    }
}

/// A document's value, read as the agent reads it — or nothing when it does not read.
fn claude_value(text: &str) -> Option<Json> {
    let document = splice::parse(text).ok()?;
    document.whole_value().ok()
}

/// **The value outside Folio's key**: `mcpServers.folio` taken out, and an `mcpServers` that holds
/// nothing then taken out too — an empty `mcpServers` and none say the same: no servers.
fn claude_outside(mut value: Json) -> Json {
    if let Some(root) = value.as_object_mut() {
        let empty = match root.get_mut(CLAUDE_SERVERS).and_then(Json::as_object_mut) {
            Some(servers) => {
                servers.remove(ENTRY_NAME);
                servers.is_empty()
            }
            None => false,
        };
        if empty {
            root.remove(CLAUDE_SERVERS);
        }
    }
    value
}

/// **The edit's self-check for `.claude.json`** (MCN §7; ruling Q-B): the edited text reads, its
/// value outside `mcpServers.folio` is the value read — by value, key order and layout aside — and
/// `mcpServers.folio` is what the edit meant: this copy's entry in today's form after an install
/// (with the keys the person added to it kept), none after a removal.
fn claude_kept(before: &str, after: &str, exe: &Path, install: bool) -> bool {
    let (Some(old), Some(new)) = (claude_value(before), claude_value(after)) else {
        return false;
    };
    if !new.is_object() {
        return false;
    }
    let folio = |value: &Json| {
        value
            .get(CLAUDE_SERVERS)
            .and_then(|servers| servers.get(ENTRY_NAME))
            .cloned()
    };
    let entry_right = match (install, folio(&old), folio(&new)) {
        (false, _, None) => true,
        (false, _, Some(_)) => false,
        (true, _, None) => false,
        (true, before, Some(after)) => {
            claude_entry_is_today(&after, exe)
                && before
                    .as_ref()
                    .and_then(Json::as_object)
                    .is_none_or(|before| {
                        // Every key the person added stays as it was.
                        before.iter().all(|(key, value)| {
                            matches!(key.as_str(), "type" | "command" | "args")
                                || (key == "env" && env_names_folio(value))
                                || after.get(key) == Some(value)
                        })
                    })
        }
    };
    entry_right && claude_outside(old) == claude_outside(new)
}

/// **Whether `.claude.json` still says what was read** — `Config::land_by`'s compare for this file
/// (ruling Q-B): the same whole value, key order and layout aside. A reformat passes; any changed
/// value, Folio's own key included, refuses **that landing** — a write over it would undo somebody's
/// change. The operation is then made again from a fresh read ([`apply_resolved`]), which decides on
/// the file as it now stands and may land.
#[must_use]
pub(crate) fn claude_same(read: &str, now: &str) -> bool {
    match (claude_value(read), claude_value(now)) {
        (Some(read), Some(now)) => read == now,
        _ => false,
    }
}

/// **The projects whose own (local-scope) entry named `folio` shadows Folio's user-scope one**
/// there — Claude Code takes the whole entry from the narrowest scope (its MCP page; MCPSURVEY §1).
/// Read off the same `.claude.json`, never written.
#[must_use]
pub(crate) fn claude_local_shadows(text: &str) -> Vec<String> {
    let Some(value) = claude_value(text) else {
        return Vec::new();
    };
    value
        .get(CLAUDE_PROJECTS)
        .and_then(Json::as_object)
        .map(|projects| {
            projects
                .iter()
                .filter(|(_, project)| {
                    project
                        .get(CLAUDE_SERVERS)
                        .and_then(|servers| servers.get(ENTRY_NAME))
                        .is_some()
                })
                .map(|(path, _)| path.clone())
                .collect()
        })
        .unwrap_or_default()
}

// ── Codex: `config.toml` ─────────────────────────────────────────────────────────────────────

/// The keys of `[mcp_servers.folio]` Folio owns, in the order it writes them.
const CODEX_KEYS: [&str; 3] = ["command", "args", "env_vars"];

/// Each owned key's value for this copy, given what stands there now: `env_vars` keeps the names
/// the person added and gains the missing of Folio's two.
fn codex_wanted(key: &str, exe: &Path, standing: Option<&Item>) -> toml_edit::Value {
    match key {
        "command" => toml_edit::Value::from(exe.display().to_string()),
        "args" => {
            let mut args = Array::new();
            args.push(crate::cli::MCP_VERB);
            toml_edit::Value::Array(args)
        }
        _ => {
            let mut names: Vec<String> = standing
                .and_then(Item::as_array)
                .map(|array| {
                    array
                        .iter()
                        .filter_map(|name| name.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            for name in FORWARDED {
                if !names.iter().any(|held| held == name) {
                    names.push(name.to_owned());
                }
            }
            let mut array = Array::new();
            for name in names {
                array.push(name);
            }
            toml_edit::Value::Array(array)
        }
    }
}

/// Whether an owned key holds what it should for this copy.
fn codex_key_is_today(key: &str, exe: &Path, standing: Option<&Item>) -> bool {
    let Some(value) = standing.and_then(Item::as_value) else {
        return false;
    };
    match key {
        "command" => value.as_str() == Some(exe.display().to_string().as_str()),
        "args" => value.as_array().is_some_and(|args| {
            args.len() == 1 && args.get(0).and_then(toml_edit::Value::as_str) == Some("mcp")
        }),
        _ => value.as_array().is_some_and(|names| {
            FORWARDED
                .iter()
                .all(|name| names.iter().any(|held| held.as_str() == Some(*name)))
        }),
    }
}

/// **The shapes of `[mcp_servers.folio]` this edit reads** (the house rule for analysers: the
/// shapes listed, every other one a named refusal): no `folio` under `mcp_servers`, or a standard
/// `[mcp_servers.folio]` header. An `mcp_servers` or a `folio` written as an inline table, as
/// dotted keys, or as an array is refused with [`Text::McpEntryFormRefused`]; Folio's own edit
/// never makes one, and Codex's `mcp add` writes the standard header (S-5).
fn codex_table(document: &Table) -> Result<Option<&Table>, &'static str> {
    let refused = Text::McpEntryFormRefused.text();
    let Some(servers) = document.get(CODEX_SERVERS) else {
        return Ok(None);
    };
    let Item::Table(servers) = servers else {
        return Err(refused);
    };
    if servers.is_dotted() {
        return Err(refused);
    }
    let Some(folio) = servers.get(ENTRY_NAME) else {
        return Ok(None);
    };
    let Item::Table(folio) = folio else {
        return Err(refused);
    };
    if folio.is_dotted() {
        return Err(refused);
    }
    // Only the person's `[mcp_servers.folio.tools.<tool>]` tables, and no header of its own: no
    // entry of Folio's.
    if folio.is_implicit() || folio.span().is_none() {
        return Ok(None);
    }
    Ok(Some(folio))
}

/// The `folio` entry `config.toml`'s text holds. An entry in a shape the edit does not read is
/// still read for its program: the person's is the person's whatever its shape.
fn codex_entry_read(text: &str, exe: &Path) -> Result<EntryRead, &'static str> {
    let document = ImDocument::parse(text).map_err(|_| Text::CodexConfigUnreadable.text())?;
    let root = document.as_table();
    let command = |item: &Item| {
        item.as_table_like()
            .and_then(|folio| folio.get("command"))
            .and_then(Item::as_str)
            .map(str::to_owned)
    };
    match codex_table(root) {
        Ok(Some(folio)) => {
            let command = folio.get("command").and_then(Item::as_str);
            Ok(read_command(command, || {
                CODEX_KEYS
                    .iter()
                    .all(|key| codex_key_is_today(key, exe, folio.get(key)))
            }))
        }
        Ok(None) => Ok(EntryRead::Absent),
        Err(reason) => {
            let named = root
                .get(CODEX_SERVERS)
                .and_then(|servers| servers.as_table_like())
                .and_then(|servers| servers.get(ENTRY_NAME))
                .and_then(command);
            let folio = root
                .get(CODEX_SERVERS)
                .and_then(|servers| servers.as_table_like())
                .and_then(|servers| servers.get(ENTRY_NAME));
            match (folio, named) {
                // No entry named `folio` in any shape: nothing of Folio's, and an install is the
                // edit's to refuse.
                (None, _) => Ok(EntryRead::Absent),
                (Some(_), Some(command)) if ownership::folio_operand(&command).is_none() => {
                    Ok(EntryRead::Theirs(command))
                }
                (Some(_), _) => Err(reason),
            }
        }
    }
}

/// The start of the line `at` stands on, never before the byte-order mark.
fn line_start(text: &str, at: usize, body: usize) -> usize {
    text[..at]
        .rfind('\n')
        .map_or(body, |newline| newline + 1)
        .max(body)
}

/// The end of the line `at` stands on, its line ending included when it has one.
fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |newline| at + newline + 1)
}

/// **One table's extent, as the self-check and the removal cut it**: from the start of its header's
/// line to the end of its last own line, its line ending included — with the one empty line before
/// it, when there is one, and, for a table that ends the file without a line ending, the line
/// ending before it too. So the table Folio appends, a blank line before it, cuts back to exactly
/// the file it was appended to.
fn table_extent(text: &str, span: std::ops::Range<usize>, body: usize) -> (usize, usize) {
    let mut start = line_start(text, span.start, body);
    let end = line_end(text, span.end.saturating_sub(1).max(span.start));
    let ending_before = |at: usize| -> usize {
        if text[body..at].ends_with("\r\n") {
            2
        } else {
            usize::from(text[body..at].ends_with('\n'))
        }
    };
    // The empty line before the header: a line ending standing right after another one.
    let before = ending_before(start);
    if before > 0 && ending_before(start - before) > 0 {
        start -= before;
    }
    if end == text.len() && !text.ends_with('\n') {
        start -= ending_before(start);
    }
    (start, end)
}

/// The extents of `[mcp_servers.folio]` — and, with `subtables`, of every table under it — in
/// `text`; none when it has no such table.
fn codex_extents(text: &str, subtables: bool) -> Result<Vec<(usize, usize)>, &'static str> {
    let document = ImDocument::parse(text).map_err(|_| Text::CodexConfigUnreadable.text())?;
    let body = usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let Some(folio) = codex_table(document.as_table())? else {
        return Ok(Vec::new());
    };
    let mut spans = Vec::new();
    if let Some(span) = folio.span() {
        spans.push(span);
    }
    if subtables {
        fn under(table: &Table, spans: &mut Vec<std::ops::Range<usize>>) {
            for (_, item) in table.iter() {
                match item {
                    Item::Table(child) => {
                        if let Some(span) = child.span().filter(|_| !child.is_dotted()) {
                            spans.push(span);
                        }
                        under(child, spans);
                    }
                    Item::ArrayOfTables(children) => {
                        for child in children.iter() {
                            if let Some(span) = child.span() {
                                spans.push(span);
                            }
                            under(child, spans);
                        }
                    }
                    Item::None | Item::Value(_) => {}
                }
            }
        }
        under(folio, &mut spans);
    }
    let mut extents: Vec<(usize, usize)> = spans
        .into_iter()
        .map(|span| table_extent(text, span, body))
        .collect();
    extents.sort_unstable();
    Ok(extents)
}

/// `text` with `extents` cut out; `None` when two overlap.
fn cut_out(text: &str, extents: &[(usize, usize)]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for &(start, end) in extents {
        if start < at {
            return None;
        }
        out.push_str(&text[at..start]);
        at = end;
    }
    out.push_str(&text[at..]);
    Some(out)
}

/// The line ending the file already uses, read off its first line.
fn newline_of(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

/// `key = value`, as Folio writes it.
fn codex_line(key: &str, value: &toml_edit::Value) -> String {
    format!("{key} = {}", value.clone().decorated("", ""))
}

/// **`config.toml` with Folio's table put in (`install`) or taken out**, every byte outside it as
/// it was. `Ok(None)` when there is nothing to change. The caller has decided whose the table is.
///
/// - **install, no table**: appended at the end of the file after one empty line, in the file's
///   own line ending; a file that ended without a line ending still does;
/// - **install over Folio's own table**: each owned key's value replaced where it stands, a missing
///   one written on a line after the last of them; every other line of the table, and its
///   sub-tables, as they were;
/// - **removal**: the table and every table under it ([`codex_extents`]).
fn codex_edited(text: &str, exe: &Path, install: bool) -> Result<Option<String>, &'static str> {
    let document = ImDocument::parse(text).map_err(|_| Text::CodexConfigUnreadable.text())?;
    let folio = codex_table(document.as_table())?;
    let nl = newline_of(text);
    let body = usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let written = match (install, folio) {
        (false, None) => return Ok(None),
        (false, Some(_)) => {
            let extents = codex_extents(text, true)?;
            cut_out(text, &extents).ok_or(Text::AgentHooksSpliceRefused.text())?
        }
        (true, None) => {
            let mut lines = vec![format!("[{CODEX_SERVERS}.{ENTRY_NAME}]")];
            lines.extend(
                CODEX_KEYS
                    .iter()
                    .map(|key| codex_line(key, &codex_wanted(key, exe, None))),
            );
            let table = lines.join(nl);
            if text[body..].is_empty() {
                format!("{text}{table}{nl}")
            } else if text.ends_with('\n') {
                format!("{text}{nl}{table}{nl}")
            } else {
                format!("{text}{nl}{nl}{table}")
            }
        }
        (true, Some(folio)) => {
            let mut edits: Vec<(usize, usize, String)> = Vec::new();
            let mut anchor = folio.span().map_or(body, |span| span.start);
            let mut missing = Vec::new();
            for key in CODEX_KEYS {
                let standing = folio.get(key);
                match standing.and_then(Item::span) {
                    Some(span) => {
                        anchor = anchor.max(span.end);
                        if !codex_key_is_today(key, exe, standing) {
                            let value = codex_wanted(key, exe, standing);
                            edits.push((span.start, span.end, value.decorated("", "").to_string()));
                        }
                    }
                    None => missing.push(codex_line(key, &codex_wanted(key, exe, standing))),
                }
            }
            if !missing.is_empty() {
                let at = line_end(text, anchor);
                let lines = if at == text.len() && !text.ends_with('\n') {
                    format!("{nl}{}", missing.join(nl))
                } else {
                    format!("{}{nl}", missing.join(nl))
                };
                edits.push((at, at, lines));
            }
            if edits.is_empty() {
                return Ok(None);
            }
            edits.sort_by_key(|(start, end, _)| (*start, *end));
            let mut out = String::with_capacity(text.len());
            let mut at = 0;
            for (start, end, replacement) in edits {
                if start < at {
                    return Err(Text::AgentHooksSpliceRefused.text());
                }
                out.push_str(&text[at..start]);
                out.push_str(&replacement);
                at = end;
            }
            out.push_str(&text[at..]);
            out
        }
    };
    if codex_kept(text, &written, exe, install) {
        Ok(Some(written))
    } else {
        Err(Text::AgentHooksSpliceRefused.text())
    }
}

/// Every value of a document by key path, in order, with Folio's extent taken out: on an install,
/// the three keys Folio owns (and a `[mcp_servers.folio]` that then holds nothing); on a removal,
/// the whole table and everything under it — and an `mcp_servers` that then holds nothing.
fn codex_values_outside(text: &str, install: bool) -> Option<Vec<(String, String)>> {
    let mut document = text.parse::<DocumentMut>().ok()?;
    let mut servers_left_empty = false;
    if let Some(servers) = document
        .get_mut(CODEX_SERVERS)
        .and_then(Item::as_table_like_mut)
    {
        if install {
            if let Some(folio) = servers
                .get_mut(ENTRY_NAME)
                .and_then(Item::as_table_like_mut)
            {
                for key in CODEX_KEYS {
                    folio.remove(key);
                }
                if folio.is_empty() {
                    servers.remove(ENTRY_NAME);
                }
            }
        } else {
            servers.remove(ENTRY_NAME);
        }
        servers_left_empty = servers.is_empty();
    }
    if servers_left_empty {
        document.remove(CODEX_SERVERS);
    }
    let mut found = Vec::new();
    flattened(document.as_table(), "", &mut found);
    Some(found)
}

/// Every value and table of `table`, by key path, in order.
fn flattened(table: &Table, path: &str, found: &mut Vec<(String, String)>) {
    for (key, item) in table.iter() {
        let at = format!("{path}{key:?}.");
        match item {
            Item::Value(value) => {
                found.push((at, value.clone().decorated("", "").to_string()));
            }
            Item::Table(table) => {
                found.push((at.clone(), "table".to_owned()));
                flattened(table, &at, found);
            }
            Item::ArrayOfTables(tables) => {
                for (index, table) in tables.iter().enumerate() {
                    let at = format!("{at}{index}.");
                    found.push((at.clone(), "table".to_owned()));
                    flattened(table, &at, found);
                }
            }
            Item::None => {}
        }
    }
}

/// **The edit's self-check for `config.toml`** (MCN §7): the edited text reads; **the text with
/// Folio's table cut out is the text before with it cut out, byte for byte** (its sub-tables
/// compared as the person's on an install, cut with it on a removal); every value outside
/// Folio's extent reads as it did; and the table is what the edit meant — this copy's three keys
/// after an install, no table after a removal. The cuts are worked out here, from each text's own
/// parse, apart from the edit's plan.
fn codex_kept(before: &str, after: &str, exe: &Path, install: bool) -> bool {
    let (Ok(old), Ok(new)) = (
        codex_extents(before, !install),
        codex_extents(after, !install),
    ) else {
        return false;
    };
    let bytes_kept = matches!(
        (cut_out(before, &old), cut_out(after, &new)),
        (Some(old), Some(new)) if old == new
    );
    let Ok(document) = ImDocument::parse(after) else {
        return false;
    };
    let entry_right = match (install, codex_table(document.as_table())) {
        (true, Ok(Some(folio))) => CODEX_KEYS
            .iter()
            .all(|key| codex_key_is_today(key, exe, folio.get(key))),
        (false, Ok(None)) => true,
        _ => false,
    };
    let values_kept = matches!(
        (codex_values_outside(before, install), codex_values_outside(after, install)),
        (Some(old), Some(new)) if old == new
    );
    bytes_kept && entry_right && values_kept
}

// ── Project scopes: reported, never written ──────────────────────────────────────────────────

/// **Whether the project at `cwd` — the folder a hook reported — holds an entry named `folio` that
/// the agent prefers there** (the coordinator's ruling Q-H, 2026-12-05: read only, exactly one file
/// at that folder, no walk, no other folder). Claude Code: `<cwd>/.mcp.json`. Codex:
/// `<cwd>/.codex/config.toml`, and only when the user's `config.toml` (`user_config`) lists that
/// folder as trusted — Codex reads no project layer of an untrusted one.
#[must_use]
pub(crate) fn project_shadow(agent: McpAgent, cwd: &Path, user_config: &str) -> bool {
    let read = |path: &Path| {
        bt_platform::file_reads::read_to_string(bt_platform::file_reads::Lane::Attention, path).ok()
    };
    match agent {
        McpAgent::ClaudeCode => read(&cwd.join(".mcp.json"))
            .and_then(|text| claude_value(&text))
            .is_some_and(|value| {
                value
                    .get(CLAUDE_SERVERS)
                    .and_then(|servers| servers.get(ENTRY_NAME))
                    .is_some()
            }),
        McpAgent::Codex => {
            codex_trusts(user_config, cwd)
                && read(&cwd.join(".codex").join("config.toml"))
                    .and_then(|text| text.parse::<DocumentMut>().ok())
                    .is_some_and(|project| {
                        project
                            .get(CODEX_SERVERS)
                            .and_then(Item::as_table_like)
                            .and_then(|servers| servers.get(ENTRY_NAME))
                            .is_some()
                    })
        }
    }
}

/// Whether the user's `config.toml` lists `folder` itself as a trusted project.
fn codex_trusts(user_config: &str, folder: &Path) -> bool {
    let Ok(document) = user_config.parse::<DocumentMut>() else {
        return false;
    };
    document
        .get(CODEX_PROJECTS)
        .and_then(Item::as_table_like)
        .is_some_and(|projects| {
            projects.iter().any(|(path, project)| {
                crate::explorer_menu::same_path(Path::new(path), folder)
                    && project
                        .as_table_like()
                        .and_then(|project| project.get("trust_level"))
                        .and_then(Item::as_str)
                        == Some("trusted")
            })
        })
}

// ── The record ───────────────────────────────────────────────────────────────────────────────

/// One list of folders per agent.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentFolders {
    pub(crate) claude: Vec<PathBuf>,
    pub(crate) codex: Vec<PathBuf>,
}

impl AgentFolders {
    fn of(&self, agent: McpAgent) -> &Vec<PathBuf> {
        match agent {
            McpAgent::ClaudeCode => &self.claude,
            McpAgent::Codex => &self.codex,
        }
    }

    fn of_mut(&mut self, agent: McpAgent) -> &mut Vec<PathBuf> {
        match agent {
            McpAgent::ClaudeCode => &mut self.claude,
            McpAgent::Codex => &mut self.codex,
        }
    }

    /// Whether `folder` is listed for `agent`, under any spelling of it.
    #[must_use]
    pub(crate) fn holds(&self, agent: McpAgent, folder: &Path) -> bool {
        self.of(agent)
            .iter()
            .any(|held| crate::explorer_menu::same_path(held, folder))
    }
}

/// **`mcp-entries.json`** ([`RECORD_FILE`]): three lists of folders per agent.
///
/// - `attempting` — **recorded before every write** of an entry, so the uninstall finds every
///   folder Folio may have written in, a write that died between the record and the landing
///   included. It suppresses nothing.
/// - `written` — recorded **only after a landing succeeded**, under the same lock: a folder Folio
///   wrote its entry in, which is not offered again. An install refused after its retries leaves
///   `attempting` and no `written`, so the folder is offered again (Codex's review of 2026-12-05,
///   finding 2).
/// - `not_now` — the folders the person answered *Not now* for, offered again only from Settings ▸
///   Agents (ticket 26).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntryRecord {
    pub(crate) version: u32,
    pub(crate) attempting: AgentFolders,
    pub(crate) written: AgentFolders,
    pub(crate) not_now: AgentFolders,
}

impl Default for EntryRecord {
    fn default() -> Self {
        Self {
            version: RECORD_VERSION,
            attempting: AgentFolders::default(),
            written: AgentFolders::default(),
            not_now: AgentFolders::default(),
        }
    }
}

impl EntryRecord {
    /// **The record in `data`**: none is an empty record; one of another version, one that does not
    /// read, or one naming a folder that is not absolute is refused whole.
    pub(crate) fn read(data: &Path) -> io::Result<Self> {
        let path = data.join(RECORD_FILE);
        match bt_platform::file_reads::read(bt_platform::file_reads::Lane::Settings, &path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
            Ok(bytes) => {
                let record: Self = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                if record.version != RECORD_VERSION {
                    return Err(io::Error::other("an entry record of another version"));
                }
                let folders = [&record.attempting, &record.written, &record.not_now];
                if folders
                    .iter()
                    .flat_map(|folders| folders.claude.iter().chain(&folders.codex))
                    .any(|folder| !folder.is_absolute())
                {
                    return Err(io::Error::other("an entry record naming a relative folder"));
                }
                Ok(record)
            }
        }
    }

    /// Written into `data`, which the integration marks' lock has made ([`note_folder`] holds it).
    fn write(&self, data: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        bt_persist::atomic_write(&data.join(RECORD_FILE), &bytes).map_err(io::Error::other)
    }
}

/// **Add `folder` to one of the record's lists**, under the integration marks' lock — the lock
/// every writer of Folio's own records of the agents' files takes, so an entry's record and a
/// hook's are never written past each other. The lock is handed back, held through the write the
/// record announces.
fn note_folder(
    data: &Path,
    agent: McpAgent,
    folder: &Path,
    list: fn(&mut EntryRecord) -> &mut AgentFolders,
) -> Result<crate::shell_integration::profile_marks::MarksLock, &'static str> {
    if !folder.is_absolute() {
        return Err(Text::AgentHooksRootUnstable.text());
    }
    let lock = crate::shell_integration::profile_marks::lock(
        data,
        crate::shell_integration::profile_marks::Asker::InApp,
    )
    .map_err(|_| Text::AgentHooksRecordFailed.text())?;
    note_folder_held(data, agent, folder, list)?;
    Ok(lock)
}

/// [`note_folder`]'s write, for a caller already holding the integration marks' lock.
fn note_folder_held(
    data: &Path,
    agent: McpAgent,
    folder: &Path,
    list: fn(&mut EntryRecord) -> &mut AgentFolders,
) -> Result<(), &'static str> {
    let failed = || Text::AgentHooksRecordFailed.text();
    let mut record = EntryRecord::read(data).map_err(|_| failed())?;
    let folders = list(&mut record);
    if !folders.holds(agent, folder) {
        folders.of_mut(agent).push(folder.to_path_buf());
        record.write(data).map_err(|_| failed())?;
    }
    Ok(())
}

/// **The person answered *Not now* for `folder`**: recorded, and the folder is not offered again
/// until the person acts in Settings ▸ Agents (the coordinator's ruling Q-A2, 2026-12-05).
pub(crate) fn note_not_now(
    data: &Path,
    agent: McpAgent,
    folder: &Path,
) -> Result<(), &'static str> {
    note_folder(data, agent, folder, |record| &mut record.not_now).map(drop)
}

/// **The person added Folio's entry to `folder` from Settings ▸ Agents** (0.5.0 T-05-AGENTS-PAGE):
/// a *Not now* recorded for it is taken back, under the integration marks' lock, so the folder is
/// listed and offered as any other again.
pub(crate) fn clear_not_now(
    data: &Path,
    agent: McpAgent,
    folder: &Path,
) -> Result<(), &'static str> {
    if !folder.is_absolute() {
        return Err(Text::AgentHooksRootUnstable.text());
    }
    let failed = || Text::AgentHooksRecordFailed.text();
    let _lock = crate::shell_integration::profile_marks::lock(
        data,
        crate::shell_integration::profile_marks::Asker::InApp,
    )
    .map_err(|_| failed())?;
    let mut record = EntryRecord::read(data).map_err(|_| failed())?;
    let listed = record.not_now.of_mut(agent);
    let before = listed.len();
    listed.retain(|held| !crate::explorer_menu::same_path(held, folder));
    if listed.len() != before {
        record.write(data).map_err(|_| failed())?;
    }
    Ok(())
}

// ── The one operation ────────────────────────────────────────────────────────────────────────

/// **Why an operation writes**, held on every attempt of it.
#[derive(Clone, Copy)]
pub(crate) enum Purpose<'a> {
    /// A person's press, or the uninstall: the decision is the whole reason.
    Press,
    /// **The carry pass's repair** (R1: a gone copy's entry, this copy's drifted one), with the
    /// machine `look` answers about. Every attempt — the fresh reads of a retry included — asks
    /// again whether the entry it reads is one a repair writes, and writes nothing when it is not:
    /// **a repair never adds** an entry, not even one the person removed between the scan and the
    /// landing (Codex's review of 2026-12-05, finding 1).
    Repair(&'a dyn ownership::Look),
}

/// **Put Folio's entry in, or take it out, of `agent`'s file at `path`**, `data` the data folder
/// the record is in — the seam the press, the uninstall and the tests press.
pub(crate) fn apply_at(
    agent: McpAgent,
    path: &Path,
    decision: Decision,
    exe: &Path,
    data: &Path,
) -> EntryOutcome {
    match Config::resolve(path) {
        Ok(config) => apply_resolved(
            agent,
            &config,
            &decision,
            Purpose::Press,
            exe,
            data,
            &mut |_| {},
        ),
        Err(Unresolved::Refused(reason)) => EntryOutcome::Refused(reason),
        Err(Unresolved::Unreadable) => EntryOutcome::Refused(Text::AgentHooksUnreadable.text()),
    }
}

/// **The operation on a file this operation has resolved once**: read, whose the entry is, the
/// edit and its check, the record, the landing. For `.claude.json` a landing refused because the
/// file changed is made again from a fresh read, [`LANDING_ATTEMPTS`] times in all (ruling Q-B);
/// for `config.toml` once (its byte rule, no retry).
///
/// `before_landing` is called with the target just before each landing — nothing in the product;
/// the tests' busy file.
pub(crate) fn apply_resolved(
    agent: McpAgent,
    config: &Config,
    decision: &Decision,
    purpose: Purpose<'_>,
    exe: &Path,
    data: &Path,
    before_landing: &mut dyn FnMut(&Path),
) -> EntryOutcome {
    if let Err(reason) = ownership::stable_executable(Some(exe)) {
        return EntryOutcome::Refused(reason);
    }
    if !config.named().is_absolute() {
        return EntryOutcome::Refused(Text::AgentHooksRootUnstable.text());
    }
    let attempts = match agent {
        McpAgent::ClaudeCode => LANDING_ATTEMPTS,
        McpAgent::Codex => 1,
    };
    // The first attempt on the read the caller holds (the carry pass classified those bytes); every
    // later one from a fresh read of the same resolution.
    match apply_once(agent, config, decision, purpose, exe, data, before_landing) {
        Attempt::Done(outcome) => return outcome,
        Attempt::Changed => {}
    }
    for _ in 1..attempts {
        match apply_once(
            agent,
            &config.afresh(),
            decision,
            purpose,
            exe,
            data,
            before_landing,
        ) {
            Attempt::Done(outcome) => return outcome,
            Attempt::Changed => {}
        }
    }
    EntryOutcome::Refused(Text::AgentConfigChanged.text())
}

/// One attempt's end: an outcome, or a file that changed under the landing.
enum Attempt {
    Done(EntryOutcome),
    Changed,
}

fn apply_once(
    agent: McpAgent,
    config: &Config,
    decision: &Decision,
    purpose: Purpose<'_>,
    exe: &Path,
    data: &Path,
    before_landing: &mut dyn FnMut(&Path),
) -> Attempt {
    use Attempt::Done;
    let install = decision.installs();
    let existing = match config.standing() {
        Standing::Text(text) => text,
        Standing::Nothing => String::new(),
        Standing::Unreadable => return Done(EntryOutcome::Refused(unreadable_of(agent))),
    };
    let read = match entry_read(agent, &existing, exe) {
        Ok(read) => read,
        Err(reason) => return Done(EntryOutcome::Refused(reason)),
    };
    // Nothing of Folio's to take out: a removal has nothing to do, whatever else the file holds.
    if !install && read == EntryRead::Absent {
        return Done(EntryOutcome::Unchanged);
    }
    // A repair writes only an entry a repair is for, read again on this attempt's snapshot.
    if let Purpose::Repair(look) = purpose
        && !repair_is_due(&read, exe, look)
    {
        return Done(EntryOutcome::Unchanged);
    }
    let owners = match &read {
        EntryRead::Absent => Vec::new(),
        EntryRead::Ours { owner, .. } => vec![owner.clone()],
        EntryRead::Theirs(command) => {
            return Done(EntryOutcome::LeftTheirs(command.clone()));
        }
    };
    let others = match ownership::check(&owners, exe, decision) {
        Ok(others) => others,
        Err(ownership::Outcome::TakeOverRequired(others)) => {
            return Done(EntryOutcome::TakeOverRequired(others));
        }
        Err(ownership::Outcome::Refused(reason)) => return Done(EntryOutcome::Refused(reason)),
        Err(other) => return Done(EntryOutcome::Refused(refusal_of(&other))),
    };
    // A removal takes this copy's entry and a gone copy's, never a living other copy's.
    if !install && !others.is_empty() {
        return Done(EntryOutcome::LeftOther(others));
    }
    let edited = match agent {
        McpAgent::ClaudeCode => claude_edited(&existing, exe, install),
        McpAgent::Codex => codex_edited(&existing, exe, install),
    };
    let written = match edited {
        Ok(Some(written)) => written,
        Ok(None) => return Done(EntryOutcome::Unchanged),
        Err(reason) => return Done(EntryOutcome::Refused(reason)),
    };
    let folder = config
        .named()
        .parent()
        .expect("an absolute file has a folder");
    // Intent before the write; `written` only once it landed, under the same lock.
    let record = if install {
        match note_folder(data, agent, folder, |record| &mut record.attempting) {
            Ok(lock) => Some(lock),
            Err(reason) => return Done(EntryOutcome::Refused(reason)),
        }
    } else {
        None
    };
    before_landing(config.named());
    let landing = match agent {
        McpAgent::ClaudeCode => config.land_by(&existing, "json", written.as_bytes(), &claude_same),
        McpAgent::Codex => config.land(&existing, "toml", written.as_bytes()),
    };
    match landing {
        Landing::Landed if install => {
            // The entry is on disk whatever this answers: a `written` that could not be recorded
            // only lets the folder's offer be found again, where an entry of this copy's in today's
            // form already stands and no offer is due — said in the diagnostics log, and to the
            // caller, which tells the person (Codex's second pass of ticket 26, P2-4).
            let recorded = note_folder_held(data, agent, folder, |record| &mut record.written);
            if let Err(reason) = &recorded {
                crate::diagnostics::stderr_line(format!(
                    "BT_MCP_ENTRY {} written but not recorded ({reason}) at={}",
                    agent.tag(),
                    config.named().display()
                ));
            }
            drop(record);
            Done(if recorded.is_ok() {
                EntryOutcome::Installed
            } else {
                EntryOutcome::InstalledUnrecorded
            })
        }
        Landing::Landed => Done(EntryOutcome::Removed),
        Landing::Changed => Attempt::Changed,
        Landing::NoDirectory => Done(EntryOutcome::Refused(
            "the agent's configuration directory could not be created",
        )),
        Landing::NoBackup => Done(EntryOutcome::Refused(Text::AgentConfigNoBackup.text())),
        Landing::NotWritten => Done(EntryOutcome::Refused(
            "the agent's configuration file could not be written",
        )),
    }
}

/// **Whether the entry an attempt read is one a repair writes**: an entry of Folio's whose owner is
/// gone, or this copy's in an older form — the scan's [`EntryFound::wants_repair`] on that read.
/// No entry, a person's entry, a living copy's and an owner the machine will not say about are not.
fn repair_is_due(read: &EntryRead, exe: &Path, look: &dyn ownership::Look) -> bool {
    match read {
        EntryRead::Ours { owner, today } => {
            let today = *today;
            ownership::classify_owners(std::slice::from_ref(owner), exe, look, || {
                if today { Form::Today } else { Form::Old }
            })
            .wants_repair()
        }
        EntryRead::Absent | EntryRead::Theirs(_) => false,
    }
}

/// The sentence for a file of `agent`'s this build cannot read.
fn unreadable_of(agent: McpAgent) -> &'static str {
    match agent {
        McpAgent::ClaudeCode => Text::AgentHooksUnreadable.text(),
        McpAgent::Codex => Text::CodexConfigUnreadable.text(),
    }
}

/// An ownership answer that is none of the two `check` gives, as a refusal.
fn refusal_of(outcome: &ownership::Outcome) -> &'static str {
    match outcome {
        ownership::Outcome::Refused(reason) => reason,
        _ => Text::AgentHooksOwnerUnknown.text(),
    }
}

/// **What `agent`'s file at `config` holds for this copy (`exe`)**, read without writing, with
/// `look` answering what stands at a program's path.
pub(crate) fn scan_resolved(
    agent: McpAgent,
    config: &Config,
    exe: &Path,
    look: &dyn ownership::Look,
) -> EntryFound {
    let text = match config.standing() {
        Standing::Text(text) => text,
        Standing::Nothing => return EntryFound::Found(HooksFound::Nothing),
        Standing::Unreadable => return EntryFound::Found(HooksFound::Unreadable),
    };
    match entry_read(agent, &text, exe) {
        Err(reason) if reason == Text::McpEntryFormRefused.text() => {
            EntryFound::Found(HooksFound::Refused(reason))
        }
        Err(_) => EntryFound::Found(HooksFound::Unreadable),
        Ok(EntryRead::Absent) => EntryFound::Found(HooksFound::Nothing),
        Ok(EntryRead::Theirs(command)) => EntryFound::Theirs(command),
        Ok(EntryRead::Ours { owner, today }) => {
            EntryFound::Found(ownership::classify_owners(&[owner], exe, look, || {
                if today { Form::Today } else { Form::Old }
            }))
        }
    }
}

// ── The carry pass's member, and the folders hooks report ────────────────────────────────────

/// **A folder a hook reported**, waiting for the carry pass to read its file: the agent, the
/// folder (`None`: the account's own), the session's folder the shadow check reads at, and the
/// session that reported it.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    pub(crate) agent: McpAgent,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) session: SessionId,
}

/// **The most places a hook reported that the step reads again** for their project shadows
/// (0.5.0 T-05-AGENTS-PAGE): the newest kept. Places to read, never answers.
const PLACES_KEPT: usize = 32;

/// **One folder's file, as Settings ▸ Agents shows it** (0.5.0 T-05-AGENTS-PAGE): the folder, the
/// file, what the run read there, and whether a repair it wants is held for an update's trial.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EntryPlace {
    pub(crate) folder: PathBuf,
    pub(crate) file: PathBuf,
    pub(crate) found: EntryFound,
    pub(crate) held: bool,
}

/// **One agent's part of a run, for Settings ▸ Agents** (0.5.0 T-05-AGENTS-PAGE).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct AgentEntries {
    /// The folder the account's environment names, when it names one.
    pub(crate) account: Option<EntryPlace>,
    /// Every other folder read whose file holds an entry named `folio`.
    pub(crate) others: Vec<EntryPlace>,
    /// The folders answered *Not now* (or switched off) that hold no entry named `folio`.
    pub(crate) not_now: Vec<PathBuf>,
    /// **The folders where an entry named `folio` of a project's own is used instead**: a project's
    /// private entry in `.claude.json`, or a project file at a folder a hook reported.
    pub(crate) shadows: Vec<String>,
    /// **Codex's approval mode for Folio's tools**, read only: the account file's Folio table's
    /// `default_tools_approval_mode`, or Codex's default `auto`; `None` with no Folio entry there.
    pub(crate) approval_mode: Option<String>,
}

/// **What a run read, for Settings ▸ Agents** (0.5.0 T-05-AGENTS-PAGE): one part per agent, in
/// [`McpAgent::ALL`]'s order. Published by every run; the window adopts the newest.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct EntriesSnapshot {
    pub(crate) agents: [AgentEntries; 2],
    /// The hosted servers `mcp-servers.json` lists, read on the same run (ticket 28 writes it).
    pub(crate) servers: crate::hosted_servers::HostedServersRead,
}

/// **Codex's approval modes for MCP tools** (MCPSURVEY §2, `AppToolApproval`): the four a server's
/// `default_tools_approval_mode` may name.
const CODEX_APPROVAL_MODES: [&str; 4] = ["auto", "prompt", "writes", "approve"];

/// **Codex's approval mode for Folio's tools in `text`**: read only where registration finds Folio's
/// entry ([`codex_table`]: an explicit `[mcp_servers.folio]` table — the implicit parent of the
/// person's `[mcp_servers.folio.tools.<tool>]` tables is none, Codex's review of ticket 26 P2-8).
/// The table's `default_tools_approval_mode` when it is one of Codex's four, Codex's default `auto`
/// when the key is omitted, and `None` for no entry, a file that does not read, or a value Codex
/// would not take.
#[must_use]
pub(crate) fn codex_approval_mode(text: &str) -> Option<String> {
    let document = ImDocument::parse(text).ok()?;
    let entry = codex_table(document.as_table()).ok()??;
    match entry.get("default_tools_approval_mode") {
        None => Some("auto".to_owned()),
        Some(item) => item
            .as_str()
            .filter(|mode| CODEX_APPROVAL_MODES.contains(mode))
            .map(str::to_owned),
    }
}

/// **An offer the carry pass found due**: a folder a hook reported whose file holds no entry named
/// `folio`, Folio never wrote it there, and the person did not answer *Not now* for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Offered {
    pub(crate) agent: McpAgent,
    pub(crate) folder: PathBuf,
    pub(crate) file: PathBuf,
    pub(crate) session: SessionId,
}

/// **The step's state between its runs**: the folders asked about and not read yet, the offers
/// found and not taken by the window yet, one latch per agent shared with the presses, and the last
/// line said for each file.
pub(crate) struct McpEntryStep {
    asked: Mutex<Vec<Asked>>,
    offered: Mutex<OfferDesk>,
    latches: [AtomicBool; 2],
    said: Mutex<Vec<(PathBuf, String)>>,
    /// The places hooks reported, read again by every run for their project shadows ([`PLACES_KEPT`]).
    places: Mutex<Vec<Asked>>,
    /// The newest run's answer for Settings ▸ Agents, until the window takes it.
    snapshot: Mutex<Option<EntriesSnapshot>>,
}

/// **The offers found and not yet taken, and the folders Settings ▸ Agents answered for** (0.5.0
/// T-05-AGENTS-PAGE, Codex's second pass P2-2), under one lock: a run publishes an offer only when
/// no answer for its folder came after the run began, so a run that read a folder before the page
/// wrote its entry cannot put the folder's offer back after the page took it away.
struct OfferDesk {
    offered: Vec<Offered>,
    /// How many answers the page has given; a run is stamped with it as it begins.
    answers: u64,
    /// The last answer given for each agent and folder, by its stamp.
    answered: Vec<(McpAgent, PathBuf, u64)>,
}

/// A latch held, let go when dropped — on a return or as the thread unwinds.
pub(crate) struct EntryLatchHeld<'a>(&'a AtomicBool);

impl Drop for EntryLatchHeld<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl McpEntryStep {
    pub(crate) const fn new() -> Self {
        Self {
            asked: Mutex::new(Vec::new()),
            offered: Mutex::new(OfferDesk {
                offered: Vec::new(),
                answers: 0,
                answered: Vec::new(),
            }),
            latches: [AtomicBool::new(false), AtomicBool::new(false)],
            said: Mutex::new(Vec::new()),
            places: Mutex::new(Vec::new()),
            snapshot: Mutex::new(None),
        }
    }

    /// **The offers found for `agent`'s `folder` and not yet taken by the window, withdrawn** —
    /// Settings ▸ Agents answered for that folder meanwhile (0.5.0 T-05-AGENTS-PAGE).
    pub(crate) fn withdraw_offers(&self, agent: McpAgent, folder: &Path) {
        let mut desk = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        desk.offered.retain(|offer| {
            !(offer.agent == agent && crate::explorer_menu::same_path(&offer.folder, folder))
        });
        desk.answers += 1;
        let stamp = desk.answers;
        desk.answered.retain(|(held, path, _)| {
            !(*held == agent && crate::explorer_menu::same_path(path, folder))
        });
        desk.answered.push((agent, folder.to_path_buf(), stamp));
    }

    /// **The stamp a run begins under**: how many answers the page had given then.
    pub(crate) fn run_begins(&self) -> u64 {
        self.offered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answers
    }

    /// **Publish an offer a run begun under `stamp` found**, unless the page answered for its
    /// folder since the run began; whether it was published (or already was).
    pub(crate) fn publish_offer(&self, offer: Offered, stamp: u64) -> bool {
        let mut desk = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        let answered_since = desk.answered.iter().any(|(agent, folder, answered)| {
            *agent == offer.agent
                && crate::explorer_menu::same_path(folder, &offer.folder)
                && *answered > stamp
        });
        if answered_since {
            return false;
        }
        if !desk.offered.contains(&offer) {
            desk.offered.push(offer);
        }
        true
    }

    /// The newest run's answer for Settings ▸ Agents, when one came since the window last took it.
    pub(crate) fn take_snapshot(&self) -> Option<EntriesSnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// **The places to read for project shadows this run**: every place kept, with this run's
    /// reports added (one per agent, folder and session folder; the newest [`PLACES_KEPT`] kept).
    fn places_with(&self, asked: &[Asked]) -> Vec<Asked> {
        let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        for report in asked {
            places.retain(|held| {
                !(held.agent == report.agent
                    && held.folder == report.folder
                    && held.cwd == report.cwd)
            });
            places.push(report.clone());
        }
        let excess = places.len().saturating_sub(PLACES_KEPT);
        places.drain(..excess);
        places.clone()
    }

    /// **Take `agent`'s latch**, or `None` when somebody holds it: a press holds it across its
    /// write (it wins ties), and a repair answered `None` writes nothing.
    pub(crate) fn take_latch(&self, agent: McpAgent) -> Option<EntryLatchHeld<'_>> {
        let latch = &self.latches[agent.index()];
        (!latch.swap(true, Ordering::AcqRel)).then_some(EntryLatchHeld(latch))
    }

    /// A folder a hook reported, for the next run to read.
    pub(crate) fn ask(&self, asked: Asked) {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(asked);
    }

    /// The offers found since the window last took them.
    pub(crate) fn take_offers(&self) -> Vec<Offered> {
        std::mem::take(
            &mut self
                .offered
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .offered,
        )
    }

    /// Say `line` for `file` unless it is the last said for it; whether it was said.
    fn say_if_new(&self, file: &Path, line: String, say: &dyn Fn(String)) -> bool {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        match said.iter_mut().find(|(held, _)| held == file) {
            Some((_, last)) if *last == line => false,
            Some((_, last)) => {
                say(line.clone());
                *last = line;
                true
            }
            None => {
                say(line.clone());
                said.push((file.to_path_buf(), line));
                true
            }
        }
    }

    /// **One run**: every folder to look at — the account's own for each agent, every folder the
    /// record says Folio wrote in, and every folder a hook reported since the last run — read once,
    /// classified against `exe`, a gone copy's or a drifted entry repaired by the press's own writer
    /// (held during a trial, beside a press never), a reported folder's offer found due, the shadows
    /// a reported session's folder holds read. Answers how many files it read and how many lines it
    /// said.
    pub(crate) fn scan_and_repair(
        &self,
        accounts: [Option<PathBuf>; 2],
        exe: &Path,
        data: &Path,
        look: &dyn ownership::Look,
        mut defer: impl FnMut(Writer) -> bool,
        say: &dyn Fn(String),
    ) -> (usize, usize) {
        let stamp = self.run_begins();
        let asked = std::mem::take(&mut *self.asked.lock().unwrap_or_else(PoisonError::into_inner));
        let places = self.places_with(&asked);
        let mut snapshot = EntriesSnapshot::default();
        let record = EntryRecord::read(data);
        if record.is_err() {
            say("BT_MCP_ENTRY record unreadable: nothing is offered this run".to_owned());
        }
        // Each folder once, with whether a repair may write there: every folder but one a *Not now*
        // names, which is read for what stands there and never written.
        let mut folders: Vec<(McpAgent, PathBuf, bool)> = Vec::new();
        let mut add_folder = |agent: McpAgent, folder: &Path, repairs: bool| match folders
            .iter_mut()
            .find(|(held, path, _)| *held == agent && crate::explorer_menu::same_path(path, folder))
        {
            // A declined folder is never repaired, however else it came to be read — a hook's
            // report of it included (Codex's second pass of ticket 26, P2-1): `false` wins.
            Some((_, _, held)) => *held &= repairs,
            None => folders.push((agent, folder.to_path_buf(), repairs)),
        };
        let mut add = |agent: McpAgent, folder: &Path| add_folder(agent, folder, true);
        for agent in McpAgent::ALL {
            if let Some(folder) = &accounts[agent.index()] {
                add(agent, folder);
            }
            // Every folder the record names: written ones, and ones a write was attempted in — an
            // *Add* that landed and then never got as far as `written` (a crash, a record that could
            // not be written) is still Folio's to repair (Codex's second pass of 2026-12-05). The
            // repair's own check on each read keeps a folder with no entry of Folio's untouched.
            if let Ok(record) = &record {
                for folder in record
                    .attempting
                    .of(agent)
                    .iter()
                    .chain(record.written.of(agent))
                {
                    add(agent, folder);
                }
            }
        }
        let reported: Vec<(Asked, PathBuf)> = asked
            .into_iter()
            .filter_map(|asked| {
                let folder = asked
                    .folder
                    .clone()
                    .or_else(|| accounts[asked.agent.index()].clone())?;
                Some((asked, folder))
            })
            .collect();
        for (asked, folder) in &reported {
            add(asked.agent, folder);
        }
        let kept: Vec<(Asked, PathBuf)> = places
            .into_iter()
            .filter_map(|place| {
                let folder = place
                    .folder
                    .clone()
                    .or_else(|| accounts[place.agent.index()].clone())?;
                Some((place, folder))
            })
            .collect();
        // The places hooks reported before this run, and the folders answered *Not now*, are read
        // too (Codex's review of ticket 26, P2-2): a project shadow at a folder Folio never wrote
        // stays seen while it stands, and a declined folder the person has since put an entry in
        // is listed as what it holds, never offered *Add* over it. One file per folder, no walk.
        for (place, folder) in &kept {
            add(place.agent, folder);
        }
        if let Ok(record) = &record {
            for agent in McpAgent::ALL {
                for folder in record.not_now.of(agent) {
                    add_folder(agent, folder, false);
                }
            }
        }
        let mut held = None;
        let mut checks = 0;
        let mut changed = 0;
        for (agent, folder, repairs) in folders {
            let file = entry_file(agent, &folder);
            let config = match Config::resolve(&file) {
                // One read for the run: what is classified is what a repair edits, and a press that
                // wrote since makes its landing refuse rather than undo it.
                Ok(config) => config.with_one_read(),
                Err(unresolved) => {
                    let (why, found) = match unresolved {
                        Unresolved::Refused(reason) => {
                            (format!("refused ({reason})"), HooksFound::Refused(reason))
                        }
                        Unresolved::Unreadable => ("unreadable".to_owned(), HooksFound::Unreadable),
                    };
                    shown(
                        &mut snapshot,
                        &accounts,
                        agent,
                        EntryPlace {
                            folder: folder.clone(),
                            file: file.clone(),
                            found: EntryFound::Found(found),
                            held: false,
                        },
                    );
                    let line = format!("BT_MCP_ENTRY {} {why} at={}", agent.tag(), file.display());
                    changed += usize::from(self.say_if_new(&file, line, say));
                    continue;
                }
            };
            checks += 1;
            let text = match config.standing() {
                Standing::Text(text) => text,
                Standing::Nothing | Standing::Unreadable => String::new(),
            };
            let mut found = scan_resolved(agent, &config, exe, look);
            let mut repaired = String::new();
            let mut repair_held = false;
            if repairs && found.wants_repair() {
                let how = if *held.get_or_insert_with(|| defer(Writer::AgentHooksRepair)) {
                    repair_held = true;
                    "held".to_owned()
                } else if let Some(_latch) = self.take_latch(agent) {
                    match apply_resolved(
                        agent,
                        &config,
                        &Decision::Install,
                        Purpose::Repair(look),
                        exe,
                        data,
                        &mut |_| {},
                    ) {
                        EntryOutcome::Installed | EntryOutcome::InstalledUnrecorded => {
                            let was = found.diagnostic_word().to_owned();
                            found = scan_resolved(agent, &config.afresh(), exe, look);
                            if matches!(found, EntryFound::Found(HooksFound::Current)) {
                                was
                            } else {
                                format!("lost ({})", found.diagnostic_word())
                            }
                        }
                        EntryOutcome::Unchanged => {
                            found = scan_resolved(agent, &config.afresh(), exe, look);
                            format!("not due ({})", found.diagnostic_word())
                        }
                        outcome => format!("refused ({outcome:?})"),
                    }
                } else {
                    "pressed".to_owned()
                };
                repaired = format!(" repaired={how}");
            }
            let shadows = match agent {
                McpAgent::ClaudeCode => claude_local_shadows(&text),
                McpAgent::Codex => Vec::new(),
            };
            let mut shadowed_at = Vec::new();
            for (place, at) in &kept {
                if place.agent != agent || !crate::explorer_menu::same_path(at, &folder) {
                    continue;
                }
                if let Some(cwd) = &place.cwd
                    && project_shadow(agent, cwd, &text)
                {
                    let cwd = cwd.display().to_string();
                    if !shadowed_at.contains(&cwd) {
                        shadowed_at.push(cwd);
                    }
                }
            }
            for (asked, reported) in &reported {
                if asked.agent != agent || !crate::explorer_menu::same_path(reported, &folder) {
                    continue;
                }
                let open = record.as_ref().is_ok_and(|record| {
                    !record.not_now.holds(agent, &folder) && !record.written.holds(agent, &folder)
                });
                if open && found == EntryFound::Found(HooksFound::Nothing) {
                    let offer = Offered {
                        agent,
                        folder: folder.clone(),
                        file: file.clone(),
                        session: asked.session,
                    };
                    self.publish_offer(offer, stamp);
                }
            }
            let mut line = format!(
                "BT_MCP_ENTRY {} {}{repaired} at={}",
                agent.tag(),
                found.diagnostic_word(),
                file.display()
            );
            if !shadows.is_empty() {
                line.push_str(&format!(" shadowed-locally={}", shadows.join(",")));
            }
            if !shadowed_at.is_empty() {
                line.push_str(&format!(" shadowed-by-project={}", shadowed_at.join(",")));
            }
            if let EntryFound::Theirs(command) = &found {
                line.push_str(&format!(" program={command}"));
            }
            changed += usize::from(self.say_if_new(&file, line, say));
            let part = &mut snapshot.agents[agent.index()];
            for shadow in shadows.iter().chain(&shadowed_at) {
                if !part.shadows.contains(shadow) {
                    part.shadows.push(shadow.clone());
                }
            }
            let at_account = accounts[agent.index()]
                .as_deref()
                .is_some_and(|account| crate::explorer_menu::same_path(account, &folder));
            if at_account && agent == McpAgent::Codex && !matches!(found, EntryFound::Theirs(_)) {
                part.approval_mode = codex_approval_mode(&text);
            }
            shown(
                &mut snapshot,
                &accounts,
                agent,
                EntryPlace {
                    folder,
                    file,
                    found,
                    held: repair_held,
                },
            );
        }
        if let Ok(record) = &record {
            for agent in McpAgent::ALL {
                let part = &mut snapshot.agents[agent.index()];
                for folder in record.not_now.of(agent) {
                    let listed = part
                        .account
                        .iter()
                        .chain(&part.others)
                        .any(|place| crate::explorer_menu::same_path(&place.folder, folder));
                    let account = accounts[agent.index()]
                        .as_deref()
                        .is_some_and(|account| crate::explorer_menu::same_path(account, folder));
                    if !listed && !account {
                        part.not_now.push(folder.clone());
                    }
                }
            }
        }
        snapshot.servers = crate::hosted_servers::read_hosted_servers(data);
        *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = Some(snapshot);
        (checks, changed)
    }
}

/// **Put one folder's place into the run's answer for Settings ▸ Agents**: the account's folder as
/// the agent's own; any other only when its file holds an entry named `folio` — a folder with none
/// is the offer strip's, or a *Not now* the record lists.
fn shown(
    snapshot: &mut EntriesSnapshot,
    accounts: &[Option<PathBuf>; 2],
    agent: McpAgent,
    place: EntryPlace,
) {
    let part = &mut snapshot.agents[agent.index()];
    let at_account = accounts[agent.index()]
        .as_deref()
        .is_some_and(|account| crate::explorer_menu::same_path(account, &place.folder));
    if at_account {
        part.account = Some(place);
    } else if place.found != EntryFound::Found(HooksFound::Nothing) {
        part.others.push(place);
    }
}

/// This process's step.
pub(crate) static MCP_ENTRIES: McpEntryStep = McpEntryStep::new();

/// **The carry pass's member** ([`crate::carry_pass::run_carry_steps`]): every folder Folio's entry
/// is or may be in, read and repaired on the pass's worker — never before the program walk has
/// settled the agents' folders, as the hooks' member waits ([`crate::agent_hooks_step`]).
pub(crate) fn run_mcp_entry_step(_ctx: &WorkerCtx) -> Option<MemberAnswer<()>> {
    if !crate::attention_hooks::AGENT_HOMES.homes_settled() {
        return None;
    }
    let exe = ownership::this_copy()?;
    let (checks, changed) = MCP_ENTRIES.scan_and_repair(
        McpAgent::ALL.map(account_folder),
        &exe,
        &crate::persist::storage_dir(),
        &ownership::what_stands,
        crate::update_trial::defer,
        &crate::diagnostics::stderr_line,
    );
    Some(MemberAnswer {
        part: (),
        checks,
        changed,
    })
}

/// **The folders recorded in `data` that Folio may have written an entry in** — the uninstall's
/// list beside the account's own: every folder a write was attempted in, and every one written.
pub(crate) fn recorded_folders(data: &Path) -> io::Result<[Vec<PathBuf>; 2]> {
    let record = EntryRecord::read(data)?;
    let mut folders = [record.attempting.claude, record.attempting.codex];
    for (index, written) in [record.written.claude, record.written.codex]
        .into_iter()
        .enumerate()
    {
        for folder in written {
            if !folders[index]
                .iter()
                .any(|held| crate::explorer_menu::same_path(held, &folder))
            {
                folders[index].push(folder);
            }
        }
    }
    Ok(folders)
}

#[cfg(test)]
#[path = "mcp_registration_tests.rs"]
mod tests;

/// The value Claude Code's entry holds for `exe`, as JSON — for the tests and the evidence run.
#[cfg(test)]
pub(crate) fn claude_entry_value(exe: &Path) -> Json {
    Json::Object(
        claude_entry(exe)
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect::<serde_json::Map<String, Json>>(),
    )
}
