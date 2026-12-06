//! **Settings ▸ Agents: Folio's entry, what asks, the grants, the servers** (0.5.0
//! T-05-AGENTS-PAGE, V9b; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, §6.3, §7).
//!
//! The page owns nothing it shows. Every value is read from its owner each time the dialog is
//! drawn:
//!
//! - **the agents' files**, as the carry pass's MCP member last read them
//!   ([`crate::mcp_registration::EntriesSnapshot`] on `App.mcp_entries`): read again on its worker
//!   at every visit of the page and after every entry press here (a switch, a folder's *Add* or
//!   *Remove*), as the hooks rows are — a Revoke and the master switch read their own stores;
//! - **`grants.json`**, as its owner holds it ([`crate::grant_records::GrantStore::listed`]),
//!   followed live from the file;
//! - **the master switch**, as `settings.json` holds it;
//! - **the hosted servers**, as the same carry run read `mcp-servers.json`.
//!
//! The lines and what a press on each does come out of one derivation ([`Runtime::agent_lines`]),
//! so the line drawn and the line pressed cannot be two different lines. A press writes through
//! the owner's own writer — the registration's `apply_at` behind the agent's latch and its record,
//! `GrantStore::revoke_grant`, the settings store — and an entry press asks for the agents' files
//! to be read again; nothing here remembers what it pressed.

use std::path::PathBuf;

use anyhow::Result;
use bt_workbench::grant::{GrantKey, OperationClass, ResourceKind};

use crate::attention_ownership::{self as ownership, HooksFound};
use crate::grant_records::{self, EndsAccess, GrantStore, ListedGrant, ListedState};
use crate::hosted_servers::HostedServersRead;
use crate::i18n::{self, Text};
use crate::mcp_registration::{
    self as registration, AgentEntries, EntriesSnapshot, EntryFound, EntryOutcome, EntryPlace,
    McpAgent,
};
use crate::window_seam::prelude::*;
use crate::{Runtime, carry_pass, settings, toast};

/// **What a press on a line of the Agents page does** — derived beside the line it stands on.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum AgentLineAction {
    /// Write Folio's entry into `agent`'s file in the folder.
    Add(McpAgent, PathBuf),
    /// Take it out.
    Remove(McpAgent, PathBuf),
    /// Revoke the *Always allow* under the key.
    Revoke(GrantKey),
}

impl AgentLineAction {
    /// **The action as an identity** ([`settings::MailAccountLine::ident`]): its verb and what it
    /// acts on, hashed — the grant's key, or the agent and folder — so a press or a focused verb
    /// reaches this action and never another line's that moved into its place (Codex's review of
    /// ticket 26, P2-4). `0` is no action's.
    pub(crate) fn ident(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish().max(1)
    }

    /// The verb the line wears.
    fn verb(&self) -> settings::LineVerb {
        match self {
            Self::Add(..) => settings::LineVerb::Add,
            Self::Remove(..) => settings::LineVerb::Remove,
            Self::Revoke(_) => settings::LineVerb::Revoke,
        }
    }
}

/// **A line of the Agents page**: its words, and its verb and identity from the action it carries.
fn agent_line(
    name: String,
    detail: String,
    action: Option<AgentLineAction>,
) -> (settings::MailAccountLine, Option<AgentLineAction>) {
    (
        settings::MailAccountLine {
            name,
            detail,
            busy: false,
            verb: action.as_ref().map(AgentLineAction::verb),
            ident: action.as_ref().map_or(0, AgentLineAction::ident),
        },
        action,
    )
}

/// **The sentence for an entry named `folio` that is not Folio's** — the program it runs, or, for
/// an entry with no command (a URL server), only that it is not Folio's: the URL is never shown.
fn theirs_line(program: &str) -> &'static str {
    if program.is_empty() {
        Text::McpEntryNotFolios.text()
    } else {
        i18n::mcp_entry_theirs_line(program)
    }
}

/// **One press on `agent`'s entry in `file`, under the take-over consent `takeover` holds** (the
/// hooks' rule, `attention_ownership::next_decision`): a press that meets a living other copy's
/// entry writes nothing and leaves the consent for exactly the copies it found, for 30 seconds; a
/// second press on the same file within them replaces those copies' entry and no other — a copy
/// found in their place since is asked about again, by name (Codex's review of ticket 26, P1-1).
pub(crate) fn press_entry_at(
    takeover: &mut Option<ownership::Pending>,
    agent: McpAgent,
    file: &std::path::Path,
    install: bool,
    exe: &std::path::Path,
    data: &std::path::Path,
    now: std::time::Instant,
) -> EntryOutcome {
    let decision = ownership::next_decision(takeover, install, Some(file), now);
    let outcome = registration::apply_at(agent, file, decision, exe, data);
    if let EntryOutcome::TakeOverRequired(owners) = &outcome {
        *takeover = ownership::Pending::new(Some(file.to_path_buf()), owners.clone(), now);
    }
    outcome
}

/// **What the notice says after a press on an entry** (Codex's review of ticket 26, P1-1 and P2-3),
/// `None` when the press did what it asked and the record holds it. A living other copy's entry
/// names that copy, from this press's own outcome, and says that a second press within 30 seconds
/// replaces it — the hooks' consent (`first_run.rs`), so the copy the person consents to replace
/// is the one the writer found, never one the last scan showed; a written entry whose record could
/// not follow is said as such, not as a press that did nothing.
///
/// Three kinds of press that took effect are told apart (Codex's second pass, P2-4): the file
/// changed and every record followed (nothing said); the file changed and a record did not — the
/// registration's own record of the written folder ([`EntryOutcome::InstalledUnrecorded`]) or the
/// page's *Not now* — *The entry changed, but Folio could not record it.*; the file already said
/// what the press asked and only the page's record failed — the integration record's sentence, no
/// claim that anything changed.
pub(crate) fn entry_press_notice(
    install: bool,
    outcome: &EntryOutcome,
    recorded: bool,
) -> Option<String> {
    enum Effect {
        Changed,
        Unrecorded,
        AlreadySo,
        None,
    }
    let effect = match outcome {
        EntryOutcome::Installed if install => Effect::Changed,
        EntryOutcome::InstalledUnrecorded if install => Effect::Unrecorded,
        EntryOutcome::Removed if !install => Effect::Changed,
        EntryOutcome::Unchanged => Effect::AlreadySo,
        EntryOutcome::TakeOverRequired(owners) => {
            return Some(i18n::mcp_entry_owner_notice(true, owners));
        }
        EntryOutcome::LeftOther(owners) => {
            return Some(i18n::mcp_entry_owner_notice(false, owners));
        }
        _ => Effect::None,
    };
    match (effect, recorded) {
        (Effect::Changed | Effect::AlreadySo, true) => None,
        (Effect::Changed, false) | (Effect::Unrecorded, _) => {
            Some(Text::McpEntryNotRecorded.text().to_owned())
        }
        (Effect::AlreadySo, false) => Some(Text::AgentHooksRecordFailed.text().to_owned()),
        (Effect::None, _) if install => Some(Text::McpOfferNotAdded.text().to_owned()),
        (Effect::None, _) => Some(Text::McpEntryNotRemoved.text().to_owned()),
    }
}

/// One list's lines, each with what a press on its verb does.
pub(crate) type AgentLines = Vec<(settings::MailAccountLine, Option<AgentLineAction>)>;

/// **What a revoke ends in this build** — until ticket 24 puts the tool face on `App`, no call of
/// an agent's is admitted by this process (there is no tool endpoint), so a revoke has nothing in
/// flight to end: the row leaving the table is the whole of it. When the face is on `App`, the
/// page's press hands `RevokeAtFace` over it instead (the coordinator's ruling Q1 of 2026-12-05),
/// and [`revoke_from_the_page`] is what both call.
struct NothingAdmitted;

impl EndsAccess for NothingAdmitted {
    fn revoked_access(&mut self, _key: &GrantKey) {}
}

/// **Revoke from the page**: the row of `key` leaves `store`'s table at once and `ends` is told,
/// so what the grant admitted ends — the calls in flight under it included. Answers whether a row
/// was there.
pub(crate) fn revoke_from_the_page(
    store: &mut GrantStore,
    key: &GrantKey,
    ends: &mut dyn EndsAccess,
) -> bool {
    store.revoke_grant(key, ends)
}

/// **One agent's switch, from what the last read of the account's file found.**
pub(crate) fn entry_switch(agent: McpAgent, part: Option<&AgentEntries>) -> settings::EntrySwitch {
    let Some(place) = part.and_then(|part| part.account.as_ref()) else {
        return settings::EntrySwitch::default();
    };
    let (on, enabled, line) = match &place.found {
        EntryFound::Theirs(program) => (false, false, Some(theirs_line(program))),
        EntryFound::Found(found) => {
            let on = matches!(
                found,
                HooksFound::Current | HooksFound::Placed(_) | HooksFound::Drifted
            );
            let refused = match found {
                HooksFound::Refused(reason) => Some(*reason),
                HooksFound::Unreadable => Some(match agent {
                    McpAgent::ClaudeCode => Text::AgentHooksUnreadable.text(),
                    McpAgent::Codex => Text::CodexConfigUnreadable.text(),
                }),
                HooksFound::Unclassified => Some(Text::AgentHooksUnclassified.text()),
                // The writer refuses an entry whose program the machine will not say about.
                HooksFound::OwnerUnknown => Some(Text::McpEntryOwnerUnknown.text()),
                _ => None,
            };
            let line = refused.or_else(|| match found {
                HooksFound::OtherCopy(owners) => Some(i18n::mcp_entry_other_copy_line(owners)),
                _ if place.held => Some(Text::McpEntryRepairHeld.text()),
                _ => None,
            });
            (on, refused.is_none(), line)
        }
    };
    settings::EntrySwitch {
        on: Some(on),
        enabled,
        line,
    }
}

/// **The lines under one agent's switch**: every other folder whose file holds an entry named
/// `folio` (*Remove* on Folio's), every folder declined (*Add*), and every project entry used
/// instead of Folio's.
///
/// A living other copy's entry carries no verb, unless a press on that very file found it within
/// the last 30 seconds (`consent`): its line then keeps *Add*, the press that confirms the take-over
/// the notice named — on that file, never another (Codex's second pass, P2-3).
pub(crate) fn entry_lines(
    agent: McpAgent,
    part: &AgentEntries,
    consent: &dyn Fn(&std::path::Path) -> bool,
) -> AgentLines {
    let mut lines = AgentLines::new();
    for place in &part.others {
        // *Remove* only on an entry the writer takes out: this copy's or a gone copy's — never a
        // living other copy's, one whose owner the machine will not say about, or a file it will
        // not read or edit.
        let ours = matches!(
            &place.found,
            EntryFound::Found(
                HooksFound::Current
                    | HooksFound::Placed(_)
                    | HooksFound::Drifted
                    | HooksFound::Dead(_)
            )
        );
        let detail = match &place.found {
            EntryFound::Theirs(program) => theirs_line(program).to_owned(),
            EntryFound::Found(HooksFound::OtherCopy(owners)) => {
                i18n::mcp_entry_other_copy_line(owners).to_owned()
            }
            EntryFound::Found(HooksFound::OwnerUnknown) => {
                Text::McpEntryOwnerUnknown.text().to_owned()
            }
            EntryFound::Found(HooksFound::Refused(reason)) => (*reason).to_owned(),
            _ => place.file.display().to_string(),
        };
        let confirms = matches!(&place.found, EntryFound::Found(HooksFound::OtherCopy(_)))
            && consent(&place.file);
        let action = if ours {
            Some(AgentLineAction::Remove(agent, place.folder.clone()))
        } else if confirms {
            Some(AgentLineAction::Add(agent, place.folder.clone()))
        } else {
            None
        };
        lines.push(folder_line(place, detail, action));
    }
    for folder in &part.not_now {
        lines.push(agent_line(
            folder.display().to_string(),
            registration::entry_file(agent, folder)
                .display()
                .to_string(),
            Some(AgentLineAction::Add(agent, folder.clone())),
        ));
    }
    for shadow in &part.shadows {
        lines.push(agent_line(
            i18n::mcp_entry_shadowed_line(shadow),
            String::new(),
            None,
        ));
    }
    lines
}

/// A folder's line, with its verb when it has an action.
fn folder_line(
    place: &EntryPlace,
    detail: String,
    action: Option<AgentLineAction>,
) -> (settings::MailAccountLine, Option<AgentLineAction>) {
    agent_line(place.folder.display().to_string(), detail, action)
}

/// The one line a list holds when it holds nothing.
fn empty_list_line() -> (settings::MailAccountLine, Option<AgentLineAction>) {
    agent_line(Text::AgentsListNone.text().to_owned(), String::new(), None)
}

/// **What the records name a grant's resource by**, read as the page is drawn — never an address
/// or any other secret: a calendar by its name, never its ICS address.
pub(crate) struct ResourceNames<'a> {
    pub(crate) settings: &'a bt_persist::SettingsV1,
    /// Whether `settings.json` would not read (`SettingsStore::records_unread`): a profile, mail
    /// account or calendar missing from `settings` is then not known to be gone.
    pub(crate) settings_unread: bool,
    pub(crate) servers: Option<&'a HostedServersRead>,
}

impl ResourceNames<'_> {
    /// **The resource's name**; *Removed* only once a read established that its record is gone —
    /// a hosted server's list not read yet, or unreadable, says so instead (Codex's review of
    /// ticket 26, P2-6).
    pub(crate) fn resource_name_of(&self, kind: ResourceKind, id: &str) -> String {
        let named = match kind {
            ResourceKind::Tier => Some(Text::GrantResourceOtherTabs.text().to_owned()),
            ResourceKind::Profile => self
                .settings
                .browser
                .profiles
                .iter()
                .find(|profile| profile.id == id)
                .map(|profile| profile.name.clone()),
            ResourceKind::Mail => self
                .settings
                .connectors
                .mail
                .iter()
                .find(|account| account.id == id)
                .map(|account| account.name.clone()),
            ResourceKind::Calendar => self
                .settings
                .connectors
                .calendar
                .iter()
                .find(|calendar| calendar.id == id)
                .map(|calendar| calendar.name.clone()),
            ResourceKind::Server => match self.servers {
                Some(HostedServersRead::Listed(servers)) => servers
                    .iter()
                    .find(|server| server.id == id)
                    .map(|server| server.name.clone()),
                Some(HostedServersRead::Unreadable) => {
                    Some(Text::GrantResourceUnreadable.text().to_owned())
                }
                None => Some(Text::GrantResourceNotRead.text().to_owned()),
            },
        };
        let records_unread = matches!(
            kind,
            ResourceKind::Profile | ResourceKind::Mail | ResourceKind::Calendar
        ) && self.settings_unread;
        named.unwrap_or_else(|| {
            if records_unread {
                Text::GrantResourceUnreadable.text()
            } else {
                Text::GrantResourceRemoved.text()
            }
            .to_owned()
        })
    }

    /// **Whether the master switch admits `class` on named profile `id` without a card** — the
    /// grant door's own rule (`GrantDoor::door_decides`): the profile is there, not marked as a
    /// social site's, and, when it is marked *Ask before acting*, only its reads (Codex's review of
    /// ticket 26, P2-6).
    fn switch_admits(&self, id: &str, class: OperationClass) -> bool {
        self.settings
            .browser
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .is_some_and(|profile| {
                !profile.social && (!profile.ask_before_acting || class == OperationClass::Read)
            })
    }
}

/// The word an operation class wears on a grant's line: the card's own three verbs.
fn class_word(class: OperationClass) -> &'static str {
    match class {
        OperationClass::Read => Text::GrantClassRead.text(),
        OperationClass::Operate => Text::GrantClassUse.text(),
        OperationClass::Write => Text::GrantClassWrite.text(),
    }
}

/// **The *Authorized* lines**: one per row of the table, `{agent} · {resource}` over
/// `{note} · {class} · {folder}`, with *Revoke*. The notes come first, so a long folder is what
/// the line cuts (Codex's review of ticket 26, P2-7): *Saving…* while the file does not hold a row
/// yet, *Revoking…* (and no verb) while a revoke has not landed, and *Still allowed…* on a named
/// profile's row while the master switch admits it. *None.* when the table holds nothing.
pub(crate) fn grant_lines(
    store: &GrantStore,
    names: &ResourceNames<'_>,
    master_switch: bool,
) -> AgentLines {
    let mut lines: AgentLines = store
        .listed()
        .into_iter()
        .map(|listed: ListedGrant| {
            let key = listed.key;
            let program = key.program.as_str();
            let agent = McpAgent::of_family(program)
                .map_or_else(|| program.to_owned(), |agent| agent.name().to_owned());
            let note = match listed.state {
                ListedState::Saved => None,
                ListedState::Saving => Some(Text::GrantNoteSaving.text()),
                ListedState::Revoking => Some(Text::GrantNoteRevoking.text()),
            };
            let still = (master_switch
                && key.resource.kind() == ResourceKind::Profile
                && names.switch_admits(key.resource.id(), key.class))
            .then(|| Text::GrantStillAllowed.text());
            let detail = note
                .into_iter()
                .chain(still)
                .chain([class_word(key.class), key.root.as_str()])
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            let action = (listed.state != ListedState::Revoking)
                .then(|| AgentLineAction::Revoke(key.clone()));
            agent_line(
                format!(
                    "{agent} \u{b7} {}",
                    names.resource_name_of(key.resource.kind(), key.resource.id())
                ),
                detail,
                action,
            )
        })
        .collect();
    if lines.is_empty() && store.keeps_grants() {
        lines.push(empty_list_line());
    }
    lines
}

/// **The hosted servers' lines**: name over *Trusted* / *Not trusted*; *None.* when the list
/// holds nothing; nothing while it will not read (the row says so) or before a read answered.
pub(crate) fn server_lines(servers: Option<&HostedServersRead>) -> AgentLines {
    match servers {
        None | Some(HostedServersRead::Unreadable) => AgentLines::new(),
        Some(HostedServersRead::Listed(servers)) if servers.is_empty() => vec![empty_list_line()],
        Some(HostedServersRead::Listed(servers)) => servers
            .iter()
            .map(|server| {
                agent_line(
                    server.name.clone(),
                    if server.trusted {
                        Text::HostedTrusted.text()
                    } else {
                        Text::HostedNotTrusted.text()
                    }
                    .to_owned(),
                    None,
                )
            })
            .collect(),
    }
}

/// **The approval row's line**: Codex's approval mode for Folio's tools, when its file has Folio's
/// entry.
pub(crate) fn approval_lines(entries: Option<&EntriesSnapshot>) -> AgentLines {
    entries
        .and_then(|entries| {
            entries.agents[McpAgent::Codex.index()]
                .approval_mode
                .as_deref()
        })
        .map(|mode| agent_line(i18n::codex_approval_mode_line(mode), String::new(), None))
        .into_iter()
        .collect()
}

impl<B: Backend> Runtime<'_, B> {
    /// **The lines of one of the Agents page's lists, with what a press on each does** — the one
    /// derivation the draw and the press both read.
    pub(crate) fn agent_lines(&self, list: settings::ConnectorList) -> AgentLines {
        let entries = self.app.mcp_entries.as_ref();
        let loaded = self.app.settings_store.loaded();
        match list {
            settings::ConnectorList::ClaudeEntries | settings::ConnectorList::CodexEntries => {
                let agent = if list == settings::ConnectorList::ClaudeEntries {
                    McpAgent::ClaudeCode
                } else {
                    McpAgent::Codex
                };
                let pending = &self.app.mcp_takeovers[agent.index()];
                let now = std::time::Instant::now();
                let consent = |file: &std::path::Path| {
                    pending
                        .as_ref()
                        .is_some_and(|pending| pending.covers(file, now))
                };
                entries
                    .map(|entries| entry_lines(agent, &entries.agents[agent.index()], &consent))
                    .unwrap_or_default()
            }
            settings::ConnectorList::Approval => approval_lines(entries),
            settings::ConnectorList::Authorized => grant_lines(
                &self.app.grant_store,
                &ResourceNames {
                    settings: loaded,
                    settings_unread: self.app.settings_store.records_unread(),
                    servers: entries.map(|entries| &entries.servers),
                },
                loaded.signed_in_profiles_always_allowed,
            ),
            settings::ConnectorList::HostedServers => {
                server_lines(entries.map(|entries| &entries.servers))
            }
            settings::ConnectorList::Mail | settings::ConnectorList::Calendars => AgentLines::new(),
        }
    }

    /// **The Agents page's values**, read from their owners for this frame.
    pub(crate) fn agents_rows_values(&self) -> settings::AgentsPage {
        let entries = self.app.mcp_entries.as_ref();
        let list_lines = |list| {
            self.agent_lines(list)
                .into_iter()
                .map(|(line, _)| line)
                .collect()
        };
        settings::AgentsPage {
            entries: McpAgent::ALL.map(|agent| {
                entry_switch(agent, entries.map(|entries| &entries.agents[agent.index()]))
            }),
            claude: list_lines(settings::ConnectorList::ClaudeEntries),
            codex: list_lines(settings::ConnectorList::CodexEntries),
            approval: list_lines(settings::ConnectorList::Approval),
            authorized: list_lines(settings::ConnectorList::Authorized),
            grants_fault: (!self.app.grant_store.keeps_grants()).then(|| {
                i18n::intern(i18n::grants_file_unreadable(
                    grant_records::GRANTS_FILE_NAME,
                ))
            }),
            signed_in_profiles: self
                .app
                .settings_store
                .loaded()
                .signed_in_profiles_always_allowed,
            servers: list_lines(settings::ConnectorList::HostedServers),
            servers_fault: entries
                .is_some_and(|entries| entries.servers == HostedServersRead::Unreadable)
                .then(|| Text::HostedServersUnreadable.text()),
        }
    }

    /// **A press on the Agents page's rows about Folio's entry and grants** (0.5.0
    /// T-05-AGENTS-PAGE): an entry switch, a line's verb, the master switch, the accounts' door.
    pub(crate) fn apply_agents_choice(&mut self, target: settings::SettingsTarget) -> Result<()> {
        if let Some((index, install)) = settings::mcp_entry_requested(target) {
            let agent = McpAgent::ALL[index];
            if let Some(folder) = registration::account_folder(agent) {
                self.press_mcp_entry(agent, folder, install)?;
            }
        }
        if let Some(on) = settings::signed_in_profiles_requested(target) {
            let mut stored = self.app.settings_store.loaded().clone();
            stored.signed_in_profiles_always_allowed = on;
            self.app.settings_store.store(stored);
        }
        if let settings::SettingsTarget::AgentLine(list, ident) = target {
            // The action whose identity the press carries, wherever it stands now; none when it
            // went (a live refresh took it away) — never the line that moved into its place.
            let action = self
                .agent_lines(list)
                .into_iter()
                .filter_map(|(_, action)| action)
                .find(|action| action.ident() == ident);
            match action {
                Some(AgentLineAction::Add(agent, folder)) => {
                    self.press_mcp_entry(agent, folder, true)?;
                }
                Some(AgentLineAction::Remove(agent, folder)) => {
                    self.press_mcp_entry(agent, folder, false)?;
                }
                Some(AgentLineAction::Revoke(key)) => {
                    revoke_from_the_page(&mut self.app.grant_store, &key, &mut NothingAdmitted);
                }
                None => {}
            }
        }
        if target == settings::SettingsTarget::Link(settings::SettingsRow::AgentAccounts) {
            self.window
                .settings
                .select_category(settings::SettingsCategory::Connectors);
            self.window.settings_scroll = 0.0;
        }
        Ok(())
    }

    /// **Put Folio's entry in, or take it out, of `agent`'s file in `folder`**, from the page:
    /// through the registration's writer, holding the agent's latch (a repair holding it: nothing
    /// written, said), with the hooks' take-over consent: a living other copy's entry is named from
    /// this press's own outcome, and the same press again on the same file within 30 seconds
    /// replaces it ([`entry_press_notice`]). An
    /// entry put in takes back a *Not now* recorded for the folder; one taken out records it, so
    /// the offer strip does not ask again (the coordinator's ruling Q8). The agents' files are
    /// then read again on the carry pass's worker, and the page draws that answer.
    fn press_mcp_entry(&mut self, agent: McpAgent, folder: PathBuf, install: bool) -> Result<()> {
        let data = crate::persist::storage_dir();
        let file = registration::entry_file(agent, &folder);
        let outcome = match (
            ownership::this_copy(),
            registration::MCP_ENTRIES.take_latch(agent),
        ) {
            (None, _) => EntryOutcome::Refused(Text::AgentHooksExeUnknown.text()),
            (Some(_), None) => EntryOutcome::Refused(registration::REPAIR_HOLDS_THE_AGENT),
            (Some(exe), Some(_latch)) => press_entry_at(
                &mut self.app.mcp_takeovers[agent.index()],
                agent,
                &file,
                install,
                &exe,
                &data,
                std::time::Instant::now(),
            ),
        };
        let took_effect = matches!(
            (&outcome, install),
            (
                EntryOutcome::Installed
                    | EntryOutcome::InstalledUnrecorded
                    | EntryOutcome::Unchanged,
                true
            ) | (EntryOutcome::Removed | EntryOutcome::Unchanged, false)
        );
        let recorded = !took_effect
            || if install {
                registration::clear_not_now(&data, agent, &folder).is_ok()
            } else {
                registration::note_not_now(&data, agent, &folder).is_ok()
            };
        // The page answered for this folder: an offer standing for it, or found and not yet
        // adopted, goes from every pane (Codex's review of ticket 26, P2-3).
        if took_effect {
            self.app
                .mcp_offers
                .answered_in_settings(&registration::MCP_ENTRIES, agent, &folder);
        }
        crate::diagnostics::stderr_line(format!(
            "BT_MCP_ENTRY {} page {}: {outcome:?} at={}",
            agent.tag(),
            if install { "add" } else { "remove" },
            file.display()
        ));
        carry_pass::begin_carry_pass(carry_pass::CarryAsk::HOOKS);
        if let Some(said) = entry_press_notice(install, &outcome, recorded) {
            let kind = if matches!(
                outcome,
                EntryOutcome::TakeOverRequired(_) | EntryOutcome::LeftOther(_)
            ) {
                toast::ToastKind::Error
            } else {
                toast::ToastKind::Info
            };
            self.toast(kind, toast::ToastAnchor::Window, None, said)?;
        }
        Ok(())
    }

    /// **What `grants.json`'s owner found wrong with the file, said once** (0.5.0 T-05-CARD's
    /// `take_fault`), on a window's first turn as the other documents' faults are; while the file
    /// stays refused, the Authorized row says so in place of its own sentence.
    pub(crate) fn announce_grants_fault(&mut self) -> Result<()> {
        if let Some(fault) = self.app.grant_store.take_fault() {
            self.toast(
                toast::ToastKind::Info,
                toast::ToastAnchor::Window,
                None,
                fault,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "agents_rows_tests.rs"]
mod agents_rows_tests;
