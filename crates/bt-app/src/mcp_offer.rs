//! **The offer of Folio's MCP entry: *Add* · *Not now*** (V6a; 0.5.0 T-05-REGISTRATION; Q36; the
//! coordinator's rulings Q-A and Q-A2 of 2026-12-05).
//!
//! A configuration folder a hook reports — the account's own, or one another `CLAUDE_CONFIG_DIR` or
//! `CODEX_HOME` names — whose file holds no entry named `folio`, where Folio has not written its
//! entry and the person has not answered *Not now*, gets one strip in the grant card's look, at the
//! top of the reporting agent's pane: *Add Folio to Claude Code's MCP servers?* and the file it
//! goes in. **Folio's own offer, not an agent's request**: the grant desk
//! ([`crate::grant_card::GrantDesk`]) is an agent asking for a resource, and this is Folio asking
//! whether to write its own entry, so it has a desk of its own, out of `Runtime`, held by the
//! application.
//!
//! - **One offer per agent and folder**, across every window and every pane whose agent reported
//!   that folder: answered anywhere, gone everywhere.
//! - **Pointer only, no default answer, no `×`**: the strip never holds the keyboard; `Enter` and
//!   `Escape` go on to the shell.
//! - ***Add*** writes the entry through the one writer ([`crate::mcp_registration::apply_at`]),
//!   behind the carry pass's latch for that agent; ***Not now*** records the folder so it is not
//!   offered again until the person acts in Settings ▸ Agents (ticket 26).
//!
//! Which folders are asked about is decided off the window thread: the window only writes the
//! report down ([`McpOffers::hear`]); the carry pass's member reads the agent's file on its worker
//! and finds the offers due ([`crate::mcp_registration::McpEntryStep::scan_and_repair`]), which the
//! window adopts ([`McpOffers::adopt`]).

use std::path::{Path, PathBuf};

use bt_workbench::session::SessionId;

use crate::attention_ownership::Decision;
use crate::i18n::Text;
use crate::mcp_registration::{
    Asked, EntryOutcome, MCP_ENTRIES, McpAgent, Offered, account_folder, apply_at, note_not_now,
};
use crate::notice::NoticeVerb;

/// **An answer on the offer strip.**
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum OfferVerb {
    /// Write Folio's entry in the file the strip names.
    Add,
    /// Do not, and do not offer this folder again until the person acts in Settings ▸ Agents.
    NotNow,
}

impl OfferVerb {
    /// The word on the strip.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Add => Text::McpOfferAdd.text(),
            Self::NotNow => Text::McpOfferNotNow.text(),
        }
    }
}

/// **The offer a pane's strip shows**: which agent and folder its answers go to, the sentence, and
/// the two answers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OfferStrip {
    pub(crate) agent: McpAgent,
    pub(crate) folder: PathBuf,
    pub(crate) sentence: String,
    pub(crate) verbs: Vec<NoticeVerb>,
}

/// One offer standing: the agent, the folder, the file, and every session that reported it.
#[derive(Clone, Debug)]
struct Standing {
    agent: McpAgent,
    folder: PathBuf,
    file: PathBuf,
    sessions: Vec<SessionId>,
}

/// **The offers of the process** — one object per agent and folder across every window.
#[derive(Default)]
pub(crate) struct McpOffers {
    standing: Vec<Standing>,
    /// What this process has asked the carry pass about already: each agent and folder (`None`,
    /// the account's own) with the session's folder the shadow check reads at.
    heard: Vec<(McpAgent, Option<PathBuf>, Option<PathBuf>)>,
}

impl McpOffers {
    /// **A hook reported a folder** — `agent`'s line from `session`, naming `folder` (`None`: the
    /// account's own) and the session's own folder `cwd`. A folder an offer already stands for
    /// shows it on this session's pane too (answers `true`: the strips changed); one not asked
    /// about yet in this process is written down for the carry pass's member, which reads its file
    /// off the window thread (answers whether it wrote one down, `asked`).
    pub(crate) fn hear(
        &mut self,
        agent: McpAgent,
        folder: Option<PathBuf>,
        cwd: Option<PathBuf>,
        session: SessionId,
    ) -> Heard {
        let named = folder.clone().or_else(|| account_folder(agent));
        if let Some(named) = &named
            && let Some(standing) = self.standing.iter_mut().find(|standing| {
                standing.agent == agent && crate::explorer_menu::same_path(&standing.folder, named)
            })
        {
            if standing.sessions.contains(&session) {
                return Heard::Nothing;
            }
            standing.sessions.push(session);
            return Heard::Shown;
        }
        let key = (agent, folder.clone(), cwd.clone());
        if self.heard.contains(&key) {
            return Heard::Nothing;
        }
        self.heard.push(key);
        MCP_ENTRIES.ask(Asked {
            agent,
            folder,
            cwd,
            session,
        });
        Heard::Asked
    }

    /// **The offers the carry pass found due**, adopted: each joins the one standing for its agent
    /// and folder, or stands. Answers whether a strip changed.
    pub(crate) fn adopt(&mut self, offered: Vec<Offered>) -> bool {
        let mut changed = false;
        for offer in offered {
            match self.standing.iter_mut().find(|standing| {
                standing.agent == offer.agent
                    && crate::explorer_menu::same_path(&standing.folder, &offer.folder)
            }) {
                Some(standing) if standing.sessions.contains(&offer.session) => {}
                Some(standing) => {
                    standing.sessions.push(offer.session);
                    changed = true;
                }
                None => {
                    self.standing.push(Standing {
                        agent: offer.agent,
                        folder: offer.folder,
                        file: offer.file,
                        sessions: vec![offer.session],
                    });
                    changed = true;
                }
            }
        }
        changed
    }

    /// **The strip `session`'s pane wears**: the oldest offer that session's agent reported.
    #[must_use]
    pub(crate) fn strip_of(&self, session: SessionId) -> Option<OfferStrip> {
        let standing = self
            .standing
            .iter()
            .find(|standing| standing.sessions.contains(&session))?;
        Some(offer_strip(
            standing.agent,
            &standing.folder,
            &standing.file,
        ))
    }

    /// **A press on an offer strip**: the offer for `agent` and `folder` is answered — *Add* writes
    /// the entry as this copy (`exe`), into the record in `data`; *Not now* records the folder —
    /// and is gone from every pane. `None` when no such offer stands (answered already).
    pub(crate) fn press(
        &mut self,
        agent: McpAgent,
        folder: &Path,
        verb: OfferVerb,
        exe: Option<&Path>,
        data: &Path,
    ) -> Option<EntryOutcome> {
        let at = self.standing.iter().position(|standing| {
            standing.agent == agent && crate::explorer_menu::same_path(&standing.folder, folder)
        })?;
        let standing = self.standing.remove(at);
        Some(match verb {
            OfferVerb::Add => {
                let Some(exe) = exe else {
                    return Some(EntryOutcome::Refused(Text::AgentHooksExeUnknown.text()));
                };
                // The press wins ties with the carry pass's repair: it holds the agent's latch
                // across its write whatever the repair holds.
                let _latch = MCP_ENTRIES.take_latch(agent);
                apply_at(agent, &standing.file, Decision::Install, exe, data)
            }
            OfferVerb::NotNow => match note_not_now(data, agent, &standing.folder) {
                Ok(()) => EntryOutcome::Unchanged,
                Err(reason) => EntryOutcome::Refused(reason),
            },
        })
    }
}

/// What [`McpOffers::hear`] did with a report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Heard {
    /// Already heard: nothing to do.
    Nothing,
    /// An offer already standing is shown on the reporting pane too.
    Shown,
    /// Written down for the carry pass to read.
    Asked,
}

/// **The offer's strip**: *Add Folio to {agent}'s MCP servers?*, then the file it would go in,
/// and the two answers.
#[must_use]
pub(crate) fn offer_strip(agent: McpAgent, folder: &Path, file: &Path) -> OfferStrip {
    OfferStrip {
        agent,
        folder: folder.to_path_buf(),
        sentence: format!(
            "{} · {}",
            Text::McpOfferHeading
                .text()
                .replace("{agent}", agent.name()),
            file.display()
        ),
        verbs: vec![
            NoticeVerb::Offer(OfferVerb::Add),
            NoticeVerb::Offer(OfferVerb::NotNow),
        ],
    }
}
