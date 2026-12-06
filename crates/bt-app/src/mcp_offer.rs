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
//!   holding the carry pass's latch for that agent, and is refused without writing when the repair
//!   holds it; ***Not now*** records the folder so it is not offered again until the person acts in
//!   Settings ▸ Agents (ticket 26).
//! - **An answer that did not take effect keeps the offer** (Codex's review of 2026-12-05): an
//!   *Add* not added says *The entry was not added.* on the strip, its reason in the diagnostics
//!   log, and offers both answers again; a *Not now* whose record could not be written leaves the
//!   offer as it was.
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
    Asked, EntryOutcome, McpAgent, McpEntryStep, Offered, REPAIR_HOLDS_THE_AGENT, account_folder,
    apply_at, note_not_now,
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

/// One offer standing: the agent, the folder, the file, every session that reported it, and
/// whether the last *Add* pressed on it was not added (its strip says so, and offers both answers
/// again).
#[derive(Clone, Debug)]
struct Standing {
    agent: McpAgent,
    folder: PathBuf,
    file: PathBuf,
    sessions: Vec<SessionId>,
    not_added: bool,
}

/// **The sessions that reported a folder before its offer was found** — every one of them wears
/// the offer once the carry pass finds it (Codex's review of 2026-12-05, finding 4): the folder's
/// file is read once, and nobody's report is lost while it is.
#[derive(Clone, Debug)]
struct Waiting {
    agent: McpAgent,
    folder: PathBuf,
    sessions: Vec<SessionId>,
}

/// **The offers of the process** — one object per agent and folder across every window.
#[derive(Default)]
pub(crate) struct McpOffers {
    standing: Vec<Standing>,
    /// What this process has asked the carry pass about already: each agent and folder (`None`,
    /// the account's own) with the session's folder the shadow check reads at.
    heard: Vec<(McpAgent, Option<PathBuf>, Option<PathBuf>)>,
    /// Who reported each folder asked about, until its offer is adopted.
    waiting: Vec<Waiting>,
}

impl McpOffers {
    /// **A hook reported a folder** — `agent`'s line from `session`, naming `folder` (`None`: the
    /// account's own) and the session's own folder `cwd`. A folder an offer already stands for
    /// shows it on this session's pane too ([`Heard::Shown`]); one not asked about yet in this
    /// process is written down for `step`, the carry pass's member, which reads its file off the
    /// window thread ([`Heard::Asked`]); either way the session is kept, so every pane that
    /// reported a folder wears its offer once it is found.
    pub(crate) fn hear(
        &mut self,
        step: &McpEntryStep,
        agent: McpAgent,
        folder: Option<PathBuf>,
        cwd: Option<PathBuf>,
        session: SessionId,
    ) -> Heard {
        let Some(named) = folder.clone().or_else(|| account_folder(agent)) else {
            return Heard::Nothing;
        };
        if let Some(standing) = self.standing.iter_mut().find(|standing| {
            standing.agent == agent && crate::explorer_menu::same_path(&standing.folder, &named)
        }) {
            if standing.sessions.contains(&session) {
                return Heard::Nothing;
            }
            standing.sessions.push(session);
            return Heard::Shown;
        }
        match self.waiting.iter_mut().find(|waiting| {
            waiting.agent == agent && crate::explorer_menu::same_path(&waiting.folder, &named)
        }) {
            Some(waiting) if !waiting.sessions.contains(&session) => waiting.sessions.push(session),
            Some(_) => {}
            None => self.waiting.push(Waiting {
                agent,
                folder: named,
                sessions: vec![session],
            }),
        }
        let key = (agent, folder.clone(), cwd.clone());
        if self.heard.contains(&key) {
            return Heard::Nothing;
        }
        self.heard.push(key);
        step.ask(Asked {
            agent,
            folder,
            cwd,
            session,
        });
        Heard::Asked
    }

    /// **The offers the carry pass found due**, adopted: each joins the one standing for its agent
    /// and folder, or stands — shown to the session it names and to every session that reported
    /// that folder meanwhile. Answers whether a strip changed.
    pub(crate) fn adopt(&mut self, offered: Vec<Offered>) -> bool {
        let mut changed = false;
        for offer in offered {
            let mut sessions = vec![offer.session];
            if let Some(at) = self.waiting.iter().position(|waiting| {
                waiting.agent == offer.agent
                    && crate::explorer_menu::same_path(&waiting.folder, &offer.folder)
            }) {
                for session in self.waiting.remove(at).sessions {
                    if !sessions.contains(&session) {
                        sessions.push(session);
                    }
                }
            }
            match self.standing.iter_mut().find(|standing| {
                standing.agent == offer.agent
                    && crate::explorer_menu::same_path(&standing.folder, &offer.folder)
            }) {
                Some(standing) => {
                    for session in sessions {
                        if !standing.sessions.contains(&session) {
                            standing.sessions.push(session);
                            changed = true;
                        }
                    }
                }
                None => {
                    self.standing.push(Standing {
                        agent: offer.agent,
                        folder: offer.folder,
                        file: offer.file,
                        sessions,
                        not_added: false,
                    });
                    changed = true;
                }
            }
        }
        changed
    }

    /// **Settings ▸ Agents answered for `agent`'s `folder`** (0.5.0 T-05-AGENTS-PAGE, Codex's review
    /// of ticket 26 P2-3): an entry written or taken out there from the page, so the offer standing
    /// for that folder goes from every pane, and so does any report still waiting for it — the
    /// page's answer is the folder's answer. `step`'s offers found and not yet adopted for it go
    /// too. Answers whether a strip changed.
    pub(crate) fn answered_in_settings(
        &mut self,
        step: &McpEntryStep,
        agent: McpAgent,
        folder: &Path,
    ) -> bool {
        let same = |held: McpAgent, path: &Path| {
            held == agent && crate::explorer_menu::same_path(path, folder)
        };
        step.withdraw_offers(agent, folder);
        self.waiting
            .retain(|waiting| !same(waiting.agent, &waiting.folder));
        let before = self.standing.len();
        self.standing
            .retain(|standing| !same(standing.agent, &standing.folder));
        before != self.standing.len()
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
            standing.not_added,
        ))
    }

    /// **A press on an offer strip** for `agent` and `folder`, `None` when no such offer stands
    /// (answered already). The offer goes from every pane only when its answer took effect
    /// (Codex's review of 2026-12-05, findings 2 and 3):
    ///
    /// - ***Add*** writes the entry as this copy (`exe`), into the record in `data`, **holding
    ///   `step`'s latch for the agent**: when the carry pass's repair holds it, the press does not
    ///   enter the writer and is refused as one beside a repair. An entry written, or one already
    ///   there in today's form, ends the offer; anything else keeps it, and its strip says *The
    ///   entry was not added.* — the reason is the outcome's, for the diagnostics line;
    /// - ***Not now*** records the folder so it is not offered again; a record that could not be
    ///   written keeps the offer as it was.
    pub(crate) fn press(
        &mut self,
        step: &McpEntryStep,
        agent: McpAgent,
        folder: &Path,
        verb: OfferVerb,
        exe: Option<&Path>,
        data: &Path,
    ) -> Option<EntryOutcome> {
        let at = self.standing.iter().position(|standing| {
            standing.agent == agent && crate::explorer_menu::same_path(&standing.folder, folder)
        })?;
        let (outcome, answered) = match verb {
            OfferVerb::Add => {
                let outcome = match (exe, step.take_latch(agent)) {
                    (None, _) => EntryOutcome::Refused(Text::AgentHooksExeUnknown.text()),
                    (Some(_), None) => EntryOutcome::Refused(REPAIR_HOLDS_THE_AGENT),
                    (Some(exe), Some(_latch)) => {
                        apply_at(agent, &self.standing[at].file, Decision::Install, exe, data)
                    }
                };
                let added = matches!(
                    outcome,
                    EntryOutcome::Installed
                        | EntryOutcome::InstalledUnrecorded
                        | EntryOutcome::Unchanged
                );
                self.standing[at].not_added = !added;
                (outcome, added)
            }
            OfferVerb::NotNow => match note_not_now(data, agent, &self.standing[at].folder) {
                Ok(()) => (EntryOutcome::Unchanged, true),
                Err(reason) => (EntryOutcome::Refused(reason), false),
            },
        };
        if answered {
            self.standing.remove(at);
        }
        Some(outcome)
    }
}

/// What [`McpOffers::hear`] did with a report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Heard {
    /// Already asked about, or waiting for its answer with this session among its reporters.
    Nothing,
    /// An offer already standing is shown on the reporting pane too.
    Shown,
    /// Written down for the carry pass to read.
    Asked,
}

/// **The offer's strip**: *Add Folio to {agent}'s MCP servers?*, then the file it would go in —
/// or, after an *Add* that was not added, *The entry was not added.* — and the two answers.
#[must_use]
pub(crate) fn offer_strip(
    agent: McpAgent,
    folder: &Path,
    file: &Path,
    not_added: bool,
) -> OfferStrip {
    let heading = Text::McpOfferHeading
        .text()
        .replace("{agent}", agent.name());
    let sentence = if not_added {
        format!("{heading} · {}", Text::McpOfferNotAdded.text())
    } else {
        format!("{heading} · {}", file.display())
    };
    OfferStrip {
        agent,
        folder: folder.to_path_buf(),
        sentence,
        verbs: vec![
            NoticeVerb::Offer(OfferVerb::Add),
            NoticeVerb::Offer(OfferVerb::NotNow),
        ],
    }
}
