//! **The tool face's host in the product** (`bt_workbench::tool_face::ToolHost` and the grant
//! door's `DoorFacts`; 0.5.0 T-05-MCP-PANE-TOOLS; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §3–§5).
//!
//! What a pane is, where it stands and what its screen says are read here, **now**, every time the
//! face asks — from every window, since a pane may stand in any of them and moves between them
//! keeping its session. A terminal's screen is read only through the session's façade
//! (`ShellSession::terminal_model`, A15): this module writes nothing of a session's.
//!
//! The cards are the application's desks: the person's grant card ([`crate::grant_card::GrantDesk`],
//! Folio's own question) and the agent's own question ([`crate::question_card::QuestionDesk`]).
//! Their answers come back on a later turn (`crate::tool_desk`), never inside the call that raised
//! them.
//!
//! The grant door's facts are read off the person's files as they stand: `grants.json`'s table
//! ([`crate::grant_records::GrantStore::grant_matches`]), a named profile's two marks
//! ([`crate::browser_profiles::profile_flags`]), an account's generation from its record. The
//! master switch *Signed-in profiles are always allowed* answers its default, off, until its row on
//! Settings ▸ Agents exists (ticket 26).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use bt_workbench::grant::{AskId, ConfigRoot, Generation, GrantRequest, ResourceId, ResourceKind};
use bt_workbench::session::{BrowserPaneId, SessionId};
use bt_workbench::tool_face::grant_door::{
    DoorFacts, DoorRevoked, GrantAnswer, ProfileMarks, TIER_GENERATION,
};
use bt_workbench::tool_face::{
    BrowserPaneFacts, BrowserRefused, CallRefusal, CardQuestion, GrantCardWithdrawal, HostedCall,
    OperationId, PaneFacts, PaneKind, RecentFile, ScreenRead, ToolCaller, ToolHost,
};
use winit::window::WindowId;

use crate::window_seam::Backend;
use crate::{TabState, TerminalPane, WindowRuntime, Windows};

/// **A named profile's generation**: a profile's id (`p<number>`) is never handed out twice, so
/// what stands behind it changes only by its deletion — a profile that is there stands at this one
/// generation, and a deleted one is gone.
pub(crate) const PROFILE_GENERATION: Generation = Generation::new(0);

/// **What the host keeps between a call and its answer**, on the application beside the face: the
/// grant cards it raised (by the call they are for), the answers the grant desk handed back, and
/// the hosted calls it could not dispatch.
#[derive(Debug, Default)]
pub(crate) struct HostRoads {
    pub(crate) grant_asks: HashMap<OperationId, AskId>,
    pub(crate) grant_answers: Rc<RefCell<Vec<(OperationId, GrantAnswer)>>>,
    pub(crate) undispatched: Vec<OperationId>,
    /// What the browser verbs admitted, carried out by the application once the face has
    /// answered, on the same turn: the host reads the windows, these change them.
    pub(crate) browser_orders: Vec<BrowserOrder>,
}

/// **A browser verb's effect, admitted by the host and carried out after the face's call**
/// (`FolioApp::carry_browser_orders`).
#[derive(Debug)]
pub(crate) enum BrowserOrder {
    /// Open what `browser_open`'s checks admitted.
    Open(OperationId, crate::agent_browsers::PreparedOpen),
    /// The open `operation` was cancelled before it was answered.
    Withdraw(OperationId),
    /// Close the caller's own browser pane.
    Close(BrowserPaneId),
}

/// **The product's host, for one turn**: every window, read; the application's desks and tables.
pub(crate) struct ProductHost<'a, B: Backend> {
    pub(crate) windows: &'a Windows<WindowId, WindowRuntime<B>>,
    pub(crate) registry: &'a crate::SessionRegistry,
    pub(crate) grant_desk: &'a mut crate::grant_card::GrantDesk,
    pub(crate) grant_store: &'a crate::grant_records::GrantStore,
    pub(crate) settings: &'a bt_persist::SettingsV1,
    pub(crate) questions: &'a mut crate::question_card::QuestionDesk,
    pub(crate) roads: &'a mut HostRoads,
    /// The platform the browser verbs' capability is asked of.
    pub(crate) platform: bt_platform::HostPlatform,
    /// The browser profiles' folders, for an agent's Blank's request.
    pub(crate) folders: &'a crate::browser_profiles::ProfileFolders,
    /// The configuration root resolved for the call being decided, by a worker before it reached
    /// the face; `None` when none was resolved.
    pub(crate) root_now: Option<ConfigRoot>,
}

impl<B: Backend> ProductHost<'_, B> {
    /// **The tab that shows `session` now**, in whichever window.
    fn tab_of(&self, session: SessionId) -> Option<&TabState> {
        self.windows.values().find_map(|window| {
            window
                .tabs
                .iter()
                .find(|tab| tab.sessions.values().any(|pane| pane.identity == session))
        })
    }

    /// **Terminal pane `session`**, wherever it stands, with its tab.
    fn pane_of(&self, session: SessionId) -> Option<(&TabState, &TerminalPane)> {
        self.windows.values().find_map(|window| {
            window.tabs.iter().find_map(|tab| {
                tab.sessions
                    .values()
                    .find(|pane| pane.identity == session)
                    .map(|pane| (tab, pane))
            })
        })
    }

    /// **What `pane` of `tab` is, as `pane_list` says it.**
    fn facts_of(&self, tab: &TabState, seat: crate::SeatId, pane: &TerminalPane) -> PaneFacts {
        let agent = pane
            .child
            .incarnation()
            .is_some_and(|child| self.registry.run(pane.identity, child).is_some());
        PaneFacts {
            pane: pane.identity,
            kind: PaneKind::Terminal,
            title: tab.pane_title(seat),
            folder: pane
                .session
                .place_where_the_pane_stands(&crate::pane_folder::SystemProcessFolders)
                .map(|folder| folder.to_string_lossy().into_owned()),
            agent,
        }
    }
}

/// **A terminal's screen as text**: its live rows, a soft-wrapped row joined to the next, each line
/// without its trailing blanks — read through the session's façade.
fn screen_text(pane: &TerminalPane) -> String {
    let rows = pane.session.terminal_model().live_rows();
    let mut text = String::new();
    for row in rows {
        let mut line = String::new();
        for cell in row.cells.iter().filter(|cell| !cell.wide_spacer) {
            let said = cell.text.as_str();
            if said.is_empty() {
                line.push(' ');
            } else {
                line.push_str(said);
            }
        }
        if row.continues {
            text.push_str(&line);
        } else {
            text.push_str(line.trim_end());
            text.push('\n');
        }
    }
    while text.ends_with('\n') {
        text.pop();
    }
    text
}

impl<B: Backend> DoorFacts for ProductHost<'_, B> {
    fn generation_now(&self, resource: &ResourceId) -> Option<Generation> {
        match resource.kind() {
            ResourceKind::Tier => Some(TIER_GENERATION),
            ResourceKind::Profile => self
                .settings
                .browser
                .profiles
                .iter()
                .any(|record| record.id == resource.id())
                .then_some(PROFILE_GENERATION),
            ResourceKind::Mail => self
                .settings
                .connectors
                .mail
                .iter()
                .find(|record| record.id == resource.id())
                .map(|record| Generation::new(record.generation)),
            ResourceKind::Calendar => self
                .settings
                .connectors
                .calendar
                .iter()
                .find(|record| record.id == resource.id())
                .map(|record| Generation::new(record.generation)),
            // No hosted server is configured before ticket 28: a server named is gone.
            ResourceKind::Server => None,
        }
    }

    fn marks_of_profile(&self, profile: &ResourceId) -> ProfileMarks {
        crate::browser_profiles::profile_flags(&self.settings.browser, profile.id()).map_or(
            ProfileMarks::default(),
            |flags| ProfileMarks {
                ask_before_acting: flags.ask_before_acting,
                social: flags.social,
            },
        )
    }

    fn always_allowed(&self, request: &GrantRequest) -> bool {
        self.grant_store.grant_matches(request)
    }

    fn signed_in_profiles_always_allowed(&self) -> bool {
        // The switch's default; its row is Settings ▸ Agents' (ticket 26).
        false
    }
}

impl<B: Backend> ToolHost for ProductHost<'_, B> {
    fn now_seconds(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }

    fn caller_tab(&self, caller: SessionId) -> Option<Vec<PaneFacts>> {
        let tab = self.tab_of(caller)?;
        Some(
            tab.sessions
                .iter()
                .map(|(seat, pane)| self.facts_of(tab, *seat, pane))
                .collect(),
        )
    }

    fn read_screen(&self, pane: SessionId) -> Option<ScreenRead> {
        let (_, pane) = self.pane_of(pane)?;
        Some(ScreenRead {
            text: screen_text(pane),
            revision: pane.session.revision_of_output(),
        })
    }

    fn tab_recent_files(&self, caller: SessionId) -> Vec<RecentFile> {
        let Some(tab) = self.tab_of(caller) else {
            return Vec::new();
        };
        crate::tab_activity::recent_files_of(&tab.activity)
    }

    fn raise_card(&mut self, caller: &ToolCaller, operation: OperationId, question: CardQuestion) {
        self.questions.raise(caller, operation, question);
    }

    fn withdraw_card(&mut self, operation: OperationId) {
        self.questions.withdraw(operation);
    }

    fn config_root(&self, _caller: &ToolCaller) -> Option<ConfigRoot> {
        self.root_now.clone()
    }

    fn pane_anywhere(&self, pane: SessionId) -> Option<PaneFacts> {
        let (tab, terminal) = self.pane_of(pane)?;
        let seat = tab
            .sessions
            .iter()
            .find(|(_, candidate)| candidate.identity == pane)
            .map(|(seat, _)| *seat)?;
        Some(self.facts_of(tab, seat, terminal))
    }

    fn raise_grant_card(
        &mut self,
        _caller: &ToolCaller,
        operation: OperationId,
        request: GrantRequest,
    ) -> AskId {
        let answers = Rc::clone(&self.roads.grant_answers);
        let asked = self.grant_desk.ask_grant(request, move |answer| {
            answers.borrow_mut().push((operation, answer));
        });
        self.roads.grant_asks.insert(operation, asked);
        asked
    }

    fn withdraw_grant_card(&mut self, operation: OperationId) -> GrantCardWithdrawal {
        match self.roads.grant_asks.remove(&operation) {
            Some(asked) if self.grant_desk.withdraw_grant_ask(asked) => {
                GrantCardWithdrawal::Withdrawn
            }
            _ => GrantCardWithdrawal::AlreadyAnswered,
        }
    }

    fn end_granted_access(&mut self, _revoked: &DoorRevoked) {
        // Nothing outside the face is admitted under a grant before tickets 25 and 28: no
        // named-profile pane is opened by the tools, and no hosted server is configured, so a
        // revoke has no pane to close and no instance to stop.
    }

    fn dispatch_hosted(&mut self, _caller: &ToolCaller, operation: OperationId, _call: HostedCall) {
        // No hosted server is published before ticket 28, so no call routes here; one that did is
        // answered that its server is not there.
        self.roads.undispatched.push(operation);
    }

    fn cancel_hosted(&mut self, operation: OperationId) {
        self.roads
            .undispatched
            .retain(|waiting| *waiting != operation);
    }

    fn open_browser(
        &mut self,
        caller: &ToolCaller,
        operation: OperationId,
    ) -> Result<(), BrowserRefused> {
        let prepared = crate::agent_browsers::prepare_agent_browser(
            self.windows,
            self.platform,
            self.folders,
            caller,
        )?;
        self.roads
            .browser_orders
            .push(BrowserOrder::Open(operation, prepared));
        Ok(())
    }

    fn withdraw_browser_open(&mut self, operation: OperationId) {
        self.roads
            .browser_orders
            .push(BrowserOrder::Withdraw(operation));
    }

    fn browser_panes(&self, caller: &ToolCaller) -> Option<Vec<BrowserPaneFacts>> {
        crate::agent_browsers::agent_browser_panes_in(self.windows, caller)
    }

    fn close_browser(&mut self, caller: &ToolCaller, pane: BrowserPaneId) -> Result<(), CallRefusal> {
        crate::agent_browsers::may_close_agent_browser(self.windows, caller, pane)?;
        self.roads.browser_orders.push(BrowserOrder::Close(pane));
        Ok(())
    }
}
