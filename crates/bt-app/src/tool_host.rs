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
use bt_workbench::tool_face::browser_tools::{BrowserPageCall, NamedProfile, PaneProfileFacts};
use bt_workbench::tool_face::grant_door::{
    DoorFacts, DoorRevoked, GrantAnswer, ProfileMarks, TIER_GENERATION,
};
use bt_workbench::tool_face::{
    BrowserPaneFacts, BrowserRefused, CallRefusal, CardQuestion, GrantCardWithdrawal, HostedCall,
    OperationId, PaneFacts, PaneLaunch, PaneName, PaneRef, RecentFile, ResolvedLaunch,
    RootUnresolved, ScreenRead, TabFacts, TabRef, ToolCaller, ToolHost,
};
use winit::window::WindowId;

use crate::window_seam::Backend;
use crate::{TabState, TerminalPane, WindowRuntime, Windows};

/// **The pane on preview seat `seat` of `tab`, as every tool names it** — `pane_list`,
/// `pane_anywhere` and the answer of the `pane_open` that made it (Codex's part-2 review, P2-3):
/// the browser pane standing there by its browser id (an agent's Blank, a page), else the preview
/// by its own id. `None` for a browser seat that is closing, and for a seat with no preview yet.
pub(crate) fn seat_pane<B: Backend>(
    window: &WindowRuntime<B>,
    tab: &TabState,
    seat: crate::SeatId,
) -> Option<PaneRef> {
    let leaf = tab.leaf_here(seat);
    match window.web.get(&leaf) {
        Some(web) if crate::agent_browsers::stands(window, leaf, web) => {
            Some(PaneRef::Browser(web.browser_pane()))
        }
        Some(_) => None,
        None => tab
            .preview_panes
            .get(crate::PreviewSurface::Seat(leaf))
            .map(|preview| PaneRef::Preview(preview.tool_id.get())),
    }
}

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
    /// What `pane_open` and `pane_focus` admitted, carried out the same way
    /// (`FolioApp::carry_pane_orders`).
    pub(crate) pane_orders: Vec<PaneOrder>,
    /// The opens carried out, each answered to the face on the next serve.
    pub(crate) pane_answers: Vec<(OperationId, bt_workbench::tool_face::PaneOpened)>,
    /// The focuses carried out, for the face to answer: whether each pane holds the focus now.
    pub(crate) focus_answers: Vec<(OperationId, bt_workbench::tool_face::PaneFocused)>,
    /// What the browser's page tools asked, carried out the same way
    /// (`FolioApp::carry_page_orders`, 0.5.0 T-05-BROWSER-TOOLS): the checks of the moment of
    /// acting read the pane's seat and its reads, and asking the page changes them.
    pub(crate) page_orders: Vec<PageOrder>,
}

/// **A page tool's call, taken by the host and carried out after the face's call**
/// (`FolioApp::carry_page_orders`, 0.5.0 T-05-BROWSER-TOOLS).
#[derive(Debug)]
pub(crate) enum PageOrder {
    /// Ask `call` of `caller`'s browser pane `pane`; a refusal there is the call's answer.
    Ask {
        caller: ToolCaller,
        operation: OperationId,
        pane: BrowserPaneId,
        call: bt_workbench::tool_face::browser_tools::BrowserPageCall,
    },
    /// The page call `operation` was cancelled before it was answered.
    Withdraw(OperationId),
}

/// **A pane verb's effect, admitted by the host and carried out after the face's call**
/// (`FolioApp::carry_pane_orders`).
#[derive(Debug)]
pub(crate) enum PaneOrder {
    /// Open `launch` in tab `tab`, unfocused, beside `beside` when the caller's pane stands there.
    Open {
        operation: OperationId,
        launch: PaneLaunch,
        tab: TabRef,
        beside: Option<SessionId>,
    },
    /// The open `operation` was cancelled before it was answered.
    WithdrawOpen(OperationId),
    /// Bring the pane forward, on its card's Allow; answered once it was.
    Focus(OperationId, PaneRef),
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
    pub(crate) grant_store: &'a mut crate::grant_records::GrantStore,
    pub(crate) settings: &'a bt_persist::SettingsV1,
    pub(crate) questions: &'a mut crate::question_card::QuestionDesk,
    pub(crate) roads: &'a mut HostRoads,
    /// The platform the browser verbs' capability is asked of.
    pub(crate) platform: bt_platform::HostPlatform,
    /// The browser profiles' folders, for an agent's Blank's request.
    pub(crate) folders: &'a crate::browser_profiles::ProfileFolders,
    /// What the program walk answered, for the birth an open into another tab freezes.
    pub(crate) programs: &'a crate::profiles::ProfilePrograms,
    /// **The configuration roots a worker resolved for the call or answer being decided**, by the
    /// root as the run's hook spelled it (`tool_wire::ToolEndpoint::resolve_roots`): set just
    /// before the face is handed the held call or answer, and read only then. A spelled root not
    /// here was not resolved for this decision, and is not taken as one.
    pub(crate) roots_now: HashMap<String, Option<ConfigRoot>>,
}

impl<B: Backend> ProductHost<'_, B> {
    /// **The configuration root `caller`'s run named**, as its hook spelled it; `None` when it
    /// named none.
    fn spelled_root(&self, caller: &ToolCaller) -> Option<String> {
        self.registry
            .record(caller.session, caller.incarnation)?
            .home
            .filter(|home| !home.is_empty())
    }

    /// **The roots to resolve before `callers` meet the door**, each spelled root once; empty
    /// when none of them named one (nothing to wait for).
    pub(crate) fn roots_to_resolve(
        &self,
        callers: impl IntoIterator<Item = ToolCaller>,
    ) -> Vec<String> {
        let mut spelled: Vec<String> = callers
            .into_iter()
            .filter_map(|caller| self.spelled_root(&caller))
            .collect();
        spelled.sort_unstable();
        spelled.dedup();
        spelled
    }

    /// **The tab that shows `session` now**, in whichever window, with its window.
    fn tab_of(&self, session: SessionId) -> Option<(&WindowRuntime<B>, &TabState)> {
        self.windows.in_order().find_map(|(_, window)| {
            window
                .tabs
                .iter()
                .find(|tab| tab.sessions.values().any(|pane| pane.identity == session))
                .map(|tab| (window, tab))
        })
    }

    /// **Tab `tab` of `window`, as the tools see it**, no more than `limit` panes read — the rest
    /// are never looked at: its terminals, then its browser panes and its previews in the order
    /// its tree holds them. The Files and Git panes are not listed in 0.5.0 (no verb acts on them;
    /// MCN §4 "as built").
    fn tab_facts_at_most(
        &self,
        window: &WindowRuntime<B>,
        tab: &TabState,
        limit: usize,
    ) -> TabFacts {
        let mut panes: Vec<PaneFacts> = tab
            .sessions
            .iter()
            .take(limit)
            .map(|(seat, pane)| self.facts_of(tab, *seat, pane))
            .collect();
        // **The previews only up to what is left of the allowance** (Codex's part-2 r3 review,
        // P2-2): a tab whose terminals filled it walks no preview, and one that did not walks its
        // tree only as far as the allowance takes it — no list of every seat is made first.
        let room = limit.saturating_sub(panes.len());
        panes.extend(
            tab.seats
                .preview_seat_walk()
                .filter_map(|seat| {
                    seat_pane(window, tab, seat).map(|pane| PaneFacts {
                        pane,
                        title: tab.pane_title(seat),
                        folder: None,
                        agent: false,
                    })
                })
                .take(room),
        );
        TabFacts {
            tab: TabRef(tab.id.0),
            title: tab.display_title(),
            panes,
        }
    }

    /// **The pane of `tab` named `name`, its facts alone read**: a terminal by its session, else
    /// a preview seat by [`seat_pane`]'s id.
    fn named_pane_in(
        &self,
        window: &WindowRuntime<B>,
        tab: &TabState,
        name: &PaneName,
    ) -> Option<PaneFacts> {
        for (seat, pane) in &tab.sessions {
            if PaneRef::Terminal(pane.identity).is_named(name) {
                return Some(self.facts_of(tab, *seat, pane));
            }
        }
        tab.seats.preview_seats().into_iter().find_map(|seat| {
            let pane = seat_pane(window, tab, seat)?;
            pane.is_named(name).then(|| PaneFacts {
                pane,
                title: tab.pane_title(seat),
                folder: None,
                agent: false,
            })
        })
    }

    /// **Terminal pane `session`**, wherever it stands, with its tab.
    fn pane_of(&self, session: SessionId) -> Option<(&TabState, &TerminalPane)> {
        self.windows.in_order().find_map(|(_, window)| {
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
            pane: PaneRef::Terminal(pane.identity),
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
/// without its trailing blanks — read through the session's façade — and whether rows were left
/// unread above it.
fn screen_text(pane: &TerminalPane) -> (String, bool) {
    tail_of_rows(
        pane.session
            .terminal_model()
            .live_rows_from_the_bottom()
            .map(|row| {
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
                    line
                } else {
                    let mut piece = line.trim_end().to_owned();
                    piece.push('\n');
                    piece
                }
            }),
        bt_workbench::tool_face::PANE_READ_BOUND,
    )
}

/// **The tail of a screen, its rows' pieces handed in from the bottom**, read only as far as
/// `bound` characters of the text the reply carries — the newlines below the last text dropped,
/// so they count for nothing — and one row past it, which says it was cut; the rows above are
/// never captured. Answers the text and whether a row was left unread (Codex's part-2 r2 review,
/// P2-3: the count is the text's as it will be answered, so a tail of exactly `bound` characters
/// reads on, and a stop is said, not inferred).
fn tail_of_rows(pieces: impl Iterator<Item = String>, bound: usize) -> (String, bool) {
    let mut kept: Vec<String> = Vec::new();
    let mut length = 0_usize;
    // The newlines that end the text so far, which the answer drops; `None` until a row says
    // something.
    let mut trailing: Option<usize> = None;
    let mut blank_below = 0_usize;
    let mut cut = false;
    let mut pieces = pieces.peekable();
    while let Some(piece) = pieces.next() {
        length += piece.chars().count();
        if trailing.is_none() {
            let said = piece.trim_end_matches('\n');
            if said.is_empty() {
                blank_below += piece.len();
            } else {
                trailing = Some(blank_below + (piece.len() - said.len()));
            }
        }
        kept.push(piece);
        if length - trailing.unwrap_or(length) > bound {
            cut = pieces.peek().is_some();
            break;
        }
    }
    let mut text: String = kept.into_iter().rev().collect();
    while text.ends_with('\n') {
        text.pop();
    }
    (text, cut)
}

impl<B: Backend> DoorFacts for ProductHost<'_, B> {
    fn generation_now(&self, resource: &ResourceId) -> Option<Generation> {
        match resource.kind() {
            ResourceKind::Tier => Some(TIER_GENERATION),
            // A profile that stands, ready and not going (0.5.0 T-05-BROWSER-TOOLS).
            ResourceKind::Profile => crate::browser_profiles::profile_generation_now(
                &self.settings.browser,
                resource.id(),
            ),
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

    /// **The master switch** *Signed-in profiles are always allowed*, as `settings.json` holds it —
    /// its row is Settings ▸ Agents' (0.5.0 T-05-AGENTS-PAGE), read at every decision.
    fn signed_in_profiles_always_allowed(&self) -> bool {
        self.settings.signed_in_profiles_always_allowed
    }
}

impl<B: Backend> ToolHost for ProductHost<'_, B> {
    fn now_seconds(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }

    fn caller_tab(&self, caller: SessionId) -> Option<TabRef> {
        let (_, tab) = self.tab_of(caller)?;
        Some(TabRef(tab.id.0))
    }

    fn tab_panes(&self, tab: TabRef, panes: usize) -> Option<TabFacts> {
        self.windows.in_order().find_map(|(_, window)| {
            window
                .tabs
                .iter()
                .find(|held| held.id.0 == tab.0)
                .map(|held| self.tab_facts_at_most(window, held, panes))
        })
    }

    fn every_tab(&self, panes: usize) -> Vec<TabFacts> {
        let mut left = panes;
        let mut tabs = Vec::new();
        for (window, tab) in self
            .windows
            .in_order()
            .filter(|(_, window)| window.leaving.is_none())
            .flat_map(|(_, window)| window.tabs.iter().map(move |tab| (window, tab)))
        {
            if left == 0 {
                break;
            }
            let facts = self.tab_facts_at_most(window, tab, left);
            left -= facts.panes.len();
            tabs.push(facts);
        }
        tabs
    }

    fn title_of_tab(&self, tab: TabRef) -> Option<String> {
        self.windows
            .in_order()
            .flat_map(|(_, window)| window.tabs.iter())
            .find(|held| held.id.0 == tab.0)
            .map(TabState::display_title)
    }

    fn read_screen(&self, pane: SessionId) -> Option<ScreenRead> {
        let (_, pane) = self.pane_of(pane)?;
        let (text, truncated) = screen_text(pane);
        Some(ScreenRead {
            text,
            truncated,
            revision: pane.session.revision_of_output(),
        })
    }

    fn tab_recent_files(&self, tab: TabRef) -> Option<Vec<RecentFile>> {
        self.windows
            .in_order()
            .flat_map(|(_, window)| window.tabs.iter())
            .find(|held| held.id.0 == tab.0)
            .map(|held| crate::tab_activity::recent_files_of(&held.activity))
    }

    fn raise_card(&mut self, caller: &ToolCaller, operation: OperationId, question: CardQuestion) {
        // The agent as the strip names it: the program its hook named, for a run; *An agent* for
        // a program in the pane, which no hook line names.
        let program = match caller.principal {
            bt_workbench::tool_face::ToolPrincipal::Run(_) => self
                .registry
                .record(caller.session, caller.incarnation)
                .and_then(|record| bt_workbench::grant::ProgramName::recognised(&record.vendor)),
            bt_workbench::tool_face::ToolPrincipal::ProgramInPane => None,
        };
        let agent = crate::grant_card::agent_named_by(program.as_ref());
        self.questions.raise(caller, operation, question, agent);
    }

    fn withdraw_card(&mut self, operation: OperationId) {
        self.questions.withdraw(operation);
    }

    fn config_root(&self, caller: &ToolCaller) -> Result<Option<ConfigRoot>, RootUnresolved> {
        let Some(spelled) = self.spelled_root(caller) else {
            return Ok(None);
        };
        match self.roots_now.get(&spelled) {
            Some(Some(root)) => Ok(Some(root.clone())),
            Some(None) | None => Err(RootUnresolved),
        }
    }

    fn keep_always(&mut self, record: &bt_workbench::grant::AlwaysRecord) {
        let granted_at = self.now_seconds();
        let _ = self.grant_store.record_always(record, granted_at);
    }

    /// By its identity alone: only the pane named has its facts read (Codex's part-2 review,
    /// P2-4) — no tab is listed for it.
    fn pane_anywhere(&self, name: &PaneName) -> Option<(TabRef, PaneFacts)> {
        for (_, window) in self.windows.in_order() {
            if window.leaving.is_some() {
                continue;
            }
            for tab in &window.tabs {
                if let Some(facts) = self.named_pane_in(window, tab, name) {
                    return Some((TabRef(tab.id.0), facts));
                }
            }
        }
        None
    }

    fn open_pane(
        &mut self,
        caller: &ToolCaller,
        operation: OperationId,
        launch: &PaneLaunch,
        tab: TabRef,
    ) -> Result<(), CallRefusal> {
        let held: &TabState = self
            .windows
            .in_order()
            .flat_map(|(_, window)| window.tabs.iter())
            .find(|held| held.id.0 == tab.0)
            .ok_or(CallRefusal::NoSuchTab)?;
        crate::agent_panes_open::admit_launch(launch)?;
        let beside = held
            .sessions
            .values()
            .any(|pane| pane.identity == caller.session)
            .then_some(caller.session);
        self.roads.pane_orders.push(PaneOrder::Open {
            operation,
            launch: launch.clone(),
            tab,
            beside,
        });
        Ok(())
    }

    fn launch_defaults(
        &self,
        launch: &PaneLaunch,
        tab: TabRef,
    ) -> Result<Option<ResolvedLaunch>, CallRefusal> {
        let held: &TabState = self
            .windows
            .in_order()
            .flat_map(|(_, window)| window.tabs.iter())
            .find(|held| held.id.0 == tab.0)
            .ok_or(CallRefusal::NoSuchTab)?;
        if launch.kind == bt_workbench::tool_face::LaunchKind::Preview {
            return Ok(None);
        }
        Ok(Some(crate::agent_panes_open::card_launch(
            &crate::agent_panes_open::seed_beside(
                held,
                held.focused_leaf,
                self.registry,
                &self.settings.default_profile,
                launch,
            ),
            &self.settings.default_profile,
            self.programs,
        )))
    }

    fn withdraw_pane_open(&mut self, operation: OperationId) {
        self.roads
            .pane_orders
            .push(PaneOrder::WithdrawOpen(operation));
    }

    fn focus_pane(&mut self, operation: OperationId, pane: PaneRef) -> Result<(), CallRefusal> {
        let name = PaneName::of(pane);
        if self.pane_anywhere(&name).is_none() {
            return Err(CallRefusal::NoSuchPane);
        }
        self.roads
            .pane_orders
            .push(PaneOrder::Focus(operation, pane));
        Ok(())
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
        profile: Option<&NamedProfile>,
    ) -> Result<(), BrowserRefused> {
        let prepared = crate::agent_browsers::prepare_agent_browser(
            self.windows,
            self.platform,
            self.folders,
            &self.settings.browser,
            caller,
            profile,
        )?;
        self.roads
            .browser_orders
            .push(BrowserOrder::Open(operation, prepared));
        Ok(())
    }

    fn named_profile(&self, name: &str) -> Option<NamedProfile> {
        crate::browser_profiles::named_profile_called(&self.settings.browser, name)
    }

    fn browser_pane_profile(
        &self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<PaneProfileFacts, CallRefusal> {
        crate::agent_page_tools::browser_profile_in(
            self.windows,
            &self.settings.browser,
            caller,
            pane,
        )
    }

    fn browser_page(
        &mut self,
        caller: &ToolCaller,
        operation: OperationId,
        pane: BrowserPaneId,
        call: BrowserPageCall,
    ) -> Result<(), BrowserRefused> {
        // The pane is the caller's own now, or nothing is taken; the rest of the moment's checks
        // read the pane's seat and its reads as the call is carried out, on this turn.
        crate::agent_page_tools::browser_profile_in(
            self.windows,
            &self.settings.browser,
            caller,
            pane,
        )
        .map_err(|refusal| BrowserRefused {
            refusal,
            detail: String::new(),
        })?;
        self.roads.page_orders.push(PageOrder::Ask {
            caller: *caller,
            operation,
            pane,
            call,
        });
        Ok(())
    }

    fn withdraw_browser_page(&mut self, operation: OperationId) {
        self.roads.page_orders.push(PageOrder::Withdraw(operation));
    }

    fn withdraw_browser_open(&mut self, operation: OperationId) {
        self.roads
            .browser_orders
            .push(BrowserOrder::Withdraw(operation));
    }

    fn browser_panes(&self, caller: &ToolCaller) -> Option<Vec<BrowserPaneFacts>> {
        crate::agent_browsers::agent_browser_panes_in(self.windows, caller)
    }

    fn close_browser(
        &mut self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<(), CallRefusal> {
        crate::agent_browsers::may_close_agent_browser(self.windows, caller, pane)?;
        self.roads.browser_orders.push(BrowserOrder::Close(pane));
        Ok(())
    }
}

#[cfg(test)]
mod screen_tail_tests {
    use super::tail_of_rows;

    /// RED (Codex's part-2 r2 review, P2-3) — **a tail of exactly the bound reads on, and a stop is
    /// said**: the bottom line is `bound` characters and a row stands above it. Its ending newline
    /// is not text, so the reader goes on to the row above, and having stopped there with a row
    /// still above, says it was cut; a screen of exactly `bound` characters and nothing above is
    /// whole.
    ///
    /// MUTATION: count the bottom line's newline — the reader stops at `bound` characters with the
    /// rows above unread and says nothing was cut.
    #[test]
    fn a_tail_of_exactly_the_bound_is_not_a_whole_screen() {
        let bound = 8;
        let rows = |pieces: &[&str]| {
            pieces
                .iter()
                .map(|piece| (*piece).to_owned())
                .collect::<Vec<_>>()
        };
        let (text, cut) = tail_of_rows(
            rows(&["\n", "\n", "abcdefgh\n", "older\n", "oldest\n"]).into_iter(),
            bound,
        );
        assert!(cut, "rows were left unread above the tail: {text:?}");
        assert_eq!(text, "older\nabcdefgh");
        let (text, cut) = tail_of_rows(rows(&["\n", "abcdefgh\n"]).into_iter(), bound);
        assert_eq!(
            (text.as_str(), cut),
            ("abcdefgh", false),
            "the whole screen"
        );
        let (text, cut) = tail_of_rows(rows(&["abcdefgh\n", "x\n"]).into_iter(), bound);
        assert_eq!(
            (text.as_str(), cut),
            ("x\nabcdefgh", false),
            "read to the top"
        );
    }
}
