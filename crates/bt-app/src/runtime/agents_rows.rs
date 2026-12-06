//! **Settings ▸ Agents: Folio's entry, what asks, the grants, the servers** (0.5.0
//! T-05-AGENTS-PAGE, V9b; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, §6.3, §7).
//!
//! The page owns nothing it shows. Every value is read from its owner each time the dialog is
//! drawn:
//!
//! - **the agents' files**, as the carry pass's MCP member last read them
//!   ([`crate::mcp_registration::EntriesSnapshot`] on `App.mcp_entries`): read again on its worker
//!   at every visit of the page and after every press here, as the hooks rows are;
//! - **`grants.json`**, as its owner holds it ([`crate::grant_records::GrantStore::listed`]),
//!   followed live from the file;
//! - **the master switch**, as `settings.json` holds it;
//! - **the hosted servers**, as the same carry run read `mcp-servers.json`.
//!
//! The lines and what a press on each does come out of one derivation ([`Runtime::agent_lines`]),
//! so the line drawn and the line pressed cannot be two different lines. A press writes through
//! the owner's own writer — the registration's `apply_at` behind the agent's latch and its record,
//! `GrantStore::revoke_grant`, the settings store — and asks for the agents' files to be read
//! again; nothing here remembers what it pressed.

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
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AgentLineAction {
    /// Write Folio's entry into `agent`'s file in the folder.
    Add(McpAgent, PathBuf),
    /// Take it out.
    Remove(McpAgent, PathBuf),
    /// Revoke the *Always allow* under the key.
    Revoke(GrantKey),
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
        EntryFound::Theirs(program) => (false, false, Some(i18n::mcp_entry_theirs_line(program))),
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
pub(crate) fn entry_lines(agent: McpAgent, part: &AgentEntries) -> AgentLines {
    let mut lines = AgentLines::new();
    for place in &part.others {
        let ours = matches!(
            &place.found,
            EntryFound::Found(found) if !matches!(
                found,
                HooksFound::Refused(_) | HooksFound::Unreadable | HooksFound::Unclassified
            )
        ) && !matches!(&place.found, EntryFound::Found(HooksFound::OtherCopy(_)));
        let detail = match &place.found {
            EntryFound::Theirs(program) => i18n::mcp_entry_theirs_line(program).to_owned(),
            EntryFound::Found(HooksFound::OtherCopy(owners)) => {
                i18n::mcp_entry_other_copy_line(owners).to_owned()
            }
            EntryFound::Found(HooksFound::Refused(reason)) => (*reason).to_owned(),
            _ => place.file.display().to_string(),
        };
        lines.push(folder_line(
            place,
            detail,
            ours.then(|| AgentLineAction::Remove(agent, place.folder.clone())),
        ));
    }
    for folder in &part.not_now {
        lines.push((
            settings::MailAccountLine {
                name: folder.display().to_string(),
                detail: registration::entry_file(agent, folder)
                    .display()
                    .to_string(),
                busy: false,
                verb: Some(settings::LineVerb::Add),
            },
            Some(AgentLineAction::Add(agent, folder.clone())),
        ));
    }
    for shadow in &part.shadows {
        lines.push((
            settings::MailAccountLine {
                name: i18n::mcp_entry_shadowed_line(shadow),
                detail: String::new(),
                busy: false,
                verb: None,
            },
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
    (
        settings::MailAccountLine {
            name: place.folder.display().to_string(),
            detail,
            busy: false,
            verb: action.as_ref().map(|action| match action {
                AgentLineAction::Add(..) => settings::LineVerb::Add,
                AgentLineAction::Remove(..) => settings::LineVerb::Remove,
                AgentLineAction::Revoke(_) => settings::LineVerb::Revoke,
            }),
        },
        action,
    )
}

/// The one line a list holds when it holds nothing.
fn empty_list_line() -> (settings::MailAccountLine, Option<AgentLineAction>) {
    (
        settings::MailAccountLine {
            name: Text::AgentsListNone.text().to_owned(),
            detail: String::new(),
            busy: false,
            verb: None,
        },
        None,
    )
}

/// **What the records name a grant's resource by**, read as the page is drawn — never an address
/// or any other secret: a calendar by its name, never its ICS address.
pub(crate) struct ResourceNames<'a> {
    pub(crate) settings: &'a bt_persist::SettingsV1,
    pub(crate) servers: Option<&'a HostedServersRead>,
}

impl ResourceNames<'_> {
    /// The resource's name, or *Removed* when its record is gone.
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
                _ => None,
            },
        };
        named.unwrap_or_else(|| Text::GrantResourceRemoved.text().to_owned())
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
/// `{class} · {folder}`, with *Revoke*; *Saving…* while the file does not hold a row yet,
/// *Revoking…* (and no verb) while a revoke has not landed, and a named profile's row says it is
/// still allowed while the master switch is on. *None.* when the table holds nothing.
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
            let mut detail = format!("{} \u{b7} {}", class_word(key.class), key.root.as_str());
            let note = match listed.state {
                ListedState::Saved => None,
                ListedState::Saving => Some(Text::GrantNoteSaving.text()),
                ListedState::Revoking => Some(Text::GrantNoteRevoking.text()),
            };
            let still = (master_switch && key.resource.kind() == ResourceKind::Profile)
                .then(|| Text::GrantStillAllowed.text());
            for said in note.into_iter().chain(still) {
                detail = format!("{detail} \u{b7} {said}");
            }
            let action = (listed.state != ListedState::Revoking)
                .then(|| AgentLineAction::Revoke(key.clone()));
            (
                settings::MailAccountLine {
                    name: format!(
                        "{agent} \u{b7} {}",
                        names.resource_name_of(key.resource.kind(), key.resource.id())
                    ),
                    detail,
                    busy: false,
                    verb: action.as_ref().map(|_| settings::LineVerb::Revoke),
                },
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
                (
                    settings::MailAccountLine {
                        name: server.name.clone(),
                        detail: if server.trusted {
                            Text::HostedTrusted.text()
                        } else {
                            Text::HostedNotTrusted.text()
                        }
                        .to_owned(),
                        busy: false,
                        verb: None,
                    },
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
        .map(|mode| {
            (
                settings::MailAccountLine {
                    name: i18n::codex_approval_mode_line(mode),
                    detail: String::new(),
                    busy: false,
                    verb: None,
                },
                None,
            )
        })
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
                entries
                    .map(|entries| entry_lines(agent, &entries.agents[agent.index()]))
                    .unwrap_or_default()
            }
            settings::ConnectorList::Approval => approval_lines(entries),
            settings::ConnectorList::Authorized => grant_lines(
                &self.app.grant_store,
                &ResourceNames {
                    settings: loaded,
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
                self.press_mcp_entry(agent, folder, install, true)?;
            }
        }
        if let Some(on) = settings::signed_in_profiles_requested(target) {
            let mut stored = self.app.settings_store.loaded().clone();
            stored.signed_in_profiles_always_allowed = on;
            self.app.settings_store.store(stored);
        }
        if let settings::SettingsTarget::AgentLine(list, index) = target {
            let action = self
                .agent_lines(list)
                .into_iter()
                .nth(index)
                .and_then(|(_, action)| action);
            match action {
                Some(AgentLineAction::Add(agent, folder)) => {
                    self.press_mcp_entry(agent, folder, true, false)?;
                }
                Some(AgentLineAction::Remove(agent, folder)) => {
                    self.press_mcp_entry(agent, folder, false, false)?;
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
    /// written, said), with the hooks' take-over consent on the account's switch (`switch`). An
    /// entry put in takes back a *Not now* recorded for the folder; one taken out records it, so
    /// the offer strip does not ask again (the coordinator's ruling Q8). The agents' files are
    /// then read again on the carry pass's worker, and the page draws that answer.
    fn press_mcp_entry(
        &mut self,
        agent: McpAgent,
        folder: PathBuf,
        install: bool,
        switch: bool,
    ) -> Result<()> {
        let data = crate::persist::storage_dir();
        let file = registration::entry_file(agent, &folder);
        let outcome = match (
            ownership::this_copy(),
            registration::MCP_ENTRIES.take_latch(agent),
        ) {
            (None, _) => EntryOutcome::Refused(Text::AgentHooksExeUnknown.text()),
            (Some(_), None) => EntryOutcome::Refused(registration::REPAIR_HOLDS_THE_AGENT),
            (Some(exe), Some(_latch)) => {
                let decision = if switch {
                    ownership::next_decision(
                        &mut self.app.mcp_takeovers[agent.index()],
                        install,
                        Some(&file),
                        std::time::Instant::now(),
                    )
                } else {
                    install.into()
                };
                registration::apply_at(agent, &file, decision, &exe, &data)
            }
        };
        if switch && let EntryOutcome::TakeOverRequired(owners) = &outcome {
            self.app.mcp_takeovers[agent.index()] = ownership::Pending::new(
                Some(file.clone()),
                owners.clone(),
                std::time::Instant::now(),
            );
        }
        let took_effect = match (&outcome, install) {
            (EntryOutcome::Installed | EntryOutcome::Unchanged, true) => {
                registration::clear_not_now(&data, agent, &folder).is_ok()
            }
            (EntryOutcome::Removed | EntryOutcome::Unchanged, false) => {
                registration::note_not_now(&data, agent, &folder).is_ok()
            }
            _ => false,
        };
        crate::diagnostics::stderr_line(format!(
            "BT_MCP_ENTRY {} page {}: {outcome:?} at={}",
            agent.tag(),
            if install { "add" } else { "remove" },
            file.display()
        ));
        carry_pass::begin_carry_pass(carry_pass::CarryAsk::HOOKS);
        if !took_effect {
            let said = if install {
                Text::McpOfferNotAdded
            } else {
                Text::McpEntryNotRemoved
            };
            self.toast(
                toast::ToastKind::Info,
                toast::ToastAnchor::Window,
                None,
                said.text().to_owned(),
            )?;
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
