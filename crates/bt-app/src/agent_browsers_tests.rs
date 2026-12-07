//! **An agent's Blank browser panes through the window's own roads** (0.5.0
//! T-05-AGENT-BLANK-ENDPOINT, ticket 20): the split beside the caller's pane in its own tab, the
//! seat without the focus, the page neither saved nor listed, the close, the list, the release at
//! the end of its opener's run — on a headless application, whose seats have no engine. What a
//! real browser does with the endpoint is the guest probe's (`blank_endpoint_probe`).

use super::*;
use crate::browser_profiles::PaneProfile;
use crate::headless::{Headless, HeadlessApplication, HeadlessFolio};
use crate::test_support::{leaf_saying, tab_holding};
use crate::webhost::{WebBounds, WebOutcome, WebSeat};
use crate::{Runtime, TabId, TabState};
use bt_platform::BlankBrowserEvent;
use bt_workbench::grant::Requester;
use bt_workbench::session::{ChildLanding, ChildProgram, ChildPurpose};
use bt_workbench::tool_face::action_log::LogSlot;
use bt_workbench::tool_face::source_envelope::WireValue;
use bt_workbench::tool_face::{
    BrowserProfileKind, CallProgress, ToolFace, ToolPrincipal, ToolRequest,
};

pub(crate) const BOUNDS: WebBounds = WebBounds {
    x: 0,
    y: 0,
    width: 200,
    height: 200,
};

pub(crate) fn browser_pane(n: u8) -> BrowserPaneId {
    BrowserPaneId::parse(&format!("{:032x}", 0xa9e0_0000 + u128::from(n))).expect("an id")
}

/// **Operation ids as the tool face mints them** — one `browser_open` each, arriving at a face of
/// the test's own whose host admits every open: the ids the application's answers are keyed by.
/// `count` operations, as the face mints them.
pub(crate) fn operations(count: usize) -> Vec<OperationId> {
    struct Admits;
    impl bt_workbench::tool_face::grant_door::DoorFacts for Admits {
        fn generation_now(
            &self,
            _: &bt_workbench::grant::ResourceId,
        ) -> Option<bt_workbench::grant::Generation> {
            unreachable!("only browser_open is called")
        }
        fn marks_of_profile(
            &self,
            _: &bt_workbench::grant::ResourceId,
        ) -> bt_workbench::tool_face::grant_door::ProfileMarks {
            unreachable!("only browser_open is called")
        }
        fn always_allowed(&self, _: &bt_workbench::grant::GrantRequest) -> bool {
            unreachable!("only browser_open is called")
        }
        fn signed_in_profiles_always_allowed(&self) -> bool {
            unreachable!("only browser_open is called")
        }
    }
    impl bt_workbench::tool_face::ToolHost for Admits {
        fn now_seconds(&self) -> u64 {
            1_764_800_000
        }
        fn caller_tab(
            &self,
            _: bt_workbench::session::SessionId,
        ) -> Option<bt_workbench::tool_face::TabRef> {
            Some(bt_workbench::tool_face::TabRef(1))
        }
        fn tab_panes(
            &self,
            tab: bt_workbench::tool_face::TabRef,
            _: usize,
        ) -> Option<bt_workbench::tool_face::TabFacts> {
            Some(bt_workbench::tool_face::TabFacts {
                tab,
                title: String::new(),
                panes: Vec::new(),
            })
        }
        fn every_tab(&self, _: usize) -> Vec<bt_workbench::tool_face::TabFacts> {
            Vec::new()
        }
        fn title_of_tab(&self, _: bt_workbench::tool_face::TabRef) -> Option<String> {
            None
        }
        fn read_screen(
            &self,
            _: bt_workbench::session::SessionId,
        ) -> Option<bt_workbench::tool_face::ScreenRead> {
            None
        }
        fn tab_recent_files(
            &self,
            _: bt_workbench::tool_face::TabRef,
        ) -> Option<Vec<bt_workbench::tool_face::RecentFile>> {
            None
        }
        fn raise_card(
            &mut self,
            _: &ToolCaller,
            _: OperationId,
            _: bt_workbench::tool_face::CardQuestion,
        ) {
            unreachable!("only browser_open is called")
        }
        fn withdraw_card(&mut self, _: OperationId) {
            unreachable!("only browser_open is called")
        }
        fn keep_always(&mut self, _: &bt_workbench::grant::AlwaysRecord) {
            unreachable!("only browser_open is called")
        }
        fn launch_defaults(
            &self,
            _: &bt_workbench::tool_face::PaneLaunch,
            _: bt_workbench::tool_face::TabRef,
        ) -> Result<
            Option<bt_workbench::tool_face::ResolvedLaunch>,
            bt_workbench::tool_face::CallRefusal,
        > {
            unreachable!("only browser_open is called")
        }
        fn config_root(
            &self,
            _: &ToolCaller,
        ) -> Result<Option<bt_workbench::grant::ConfigRoot>, bt_workbench::tool_face::RootUnresolved>
        {
            unreachable!("only browser_open is called")
        }
        fn pane_anywhere(
            &self,
            _: &bt_workbench::tool_face::PaneName,
        ) -> Option<(
            bt_workbench::tool_face::TabRef,
            bt_workbench::tool_face::PaneFacts,
        )> {
            unreachable!("only browser_open is called")
        }
        fn open_pane(
            &mut self,
            _: &bt_workbench::tool_face::ToolCaller,
            _: OperationId,
            _: &bt_workbench::tool_face::PaneLaunch,
            _: bt_workbench::tool_face::TabRef,
        ) -> Result<(), bt_workbench::tool_face::CallRefusal> {
            Err(bt_workbench::tool_face::CallRefusal::NoSuchTab)
        }
        fn withdraw_pane_open(&mut self, _: OperationId) {}
        fn focus_pane(
            &mut self,
            _: OperationId,
            _: bt_workbench::tool_face::PaneRef,
        ) -> Result<(), bt_workbench::tool_face::CallRefusal> {
            Err(bt_workbench::tool_face::CallRefusal::NoSuchPane)
        }
        fn raise_grant_card(
            &mut self,
            _: &ToolCaller,
            _: OperationId,
            _: bt_workbench::grant::GrantRequest,
        ) -> bt_workbench::grant::AskId {
            unreachable!("only browser_open is called")
        }
        fn withdraw_grant_card(
            &mut self,
            _: OperationId,
        ) -> bt_workbench::tool_face::GrantCardWithdrawal {
            unreachable!("only browser_open is called")
        }
        fn end_granted_access(&mut self, _: &bt_workbench::tool_face::grant_door::DoorRevoked) {
            unreachable!("only browser_open is called")
        }
        fn dispatch_hosted(
            &mut self,
            _: &ToolCaller,
            _: OperationId,
            _: bt_workbench::tool_face::HostedCall,
        ) {
            unreachable!("only browser_open is called")
        }
        fn cancel_hosted(&mut self, _: OperationId) {
            unreachable!("only browser_open is called")
        }
        fn open_browser(
            &mut self,
            _: &ToolCaller,
            _: OperationId,
            _: Option<&bt_workbench::tool_face::browser_tools::NamedProfile>,
        ) -> Result<(), BrowserRefused> {
            Ok(())
        }
        fn named_profile(
            &self,
            _: &str,
        ) -> Option<bt_workbench::tool_face::browser_tools::NamedProfile> {
            unreachable!("only browser_open is called")
        }
        fn browser_pane_profile(
            &self,
            _: &ToolCaller,
            _: BrowserPaneId,
        ) -> Result<bt_workbench::tool_face::browser_tools::PaneProfileFacts, CallRefusal> {
            unreachable!("only browser_open is called")
        }
        fn browser_page(
            &mut self,
            _: &ToolCaller,
            _: OperationId,
            _: BrowserPaneId,
            _: bt_workbench::tool_face::browser_tools::BrowserPageCall,
        ) -> Result<(), BrowserRefused> {
            unreachable!("only browser_open is called")
        }
        fn withdraw_browser_page(&mut self, _: OperationId) {
            unreachable!("only browser_open is called")
        }
        fn withdraw_browser_open(&mut self, _: OperationId) {}
        fn browser_panes(&self, _: &ToolCaller) -> Option<Vec<BrowserPaneFacts>> {
            None
        }
        fn close_browser(&mut self, _: &ToolCaller, _: BrowserPaneId) -> Result<(), CallRefusal> {
            Err(CallRefusal::NoSuchPane)
        }
    }
    let mut registry = crate::test_support::fixture_registry();
    let session = registry
        .create(bt_platform::attention_pipe::unguessable_bits())
        .expect("fresh bits are no issued id");
    let credentials = crate::tool_credential::mint_child_credentials(Some("a test's pipe"));
    let verifier = credentials.fresh.tool.expect("a tool-enabled child");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            credentials.fresh,
            ChildProgram::Shell,
            None,
        )
        .expect("a live session takes its first child");
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("the token is the reservation");
    let connection = ToolFace::initialize(&mut registry, verifier).expect("connected");
    let mut face = ToolFace::new();
    (0..count)
        .map(|n| {
            match face.call(
                &registry,
                &mut Admits,
                ToolRequest {
                    connection,
                    credential: verifier,
                    tool: "browser_open",
                    arguments: &WireValue::Object(Vec::new()),
                },
                Ok(LogSlot::new(n as u64 + 1, |_| {})),
            ) {
                CallProgress::Waiting(operation) => operation,
                CallProgress::Replied(reply) => panic!("the open is admitted: {reply:?}"),
            }
        })
        .collect()
}

/// **The caller**: the agent the grant door would name in `session`'s pane — its pane shown with
/// that agent's child — and the tool caller its credential resolves to.
fn caller_in(app: &mut crate::App<Headless>, tab: &mut TabState) -> ToolCaller {
    let seat = *tab.panes().next().expect("the caller's pane").0;
    let session = tab.panes().next().expect("the caller's pane").1.identity;
    let agent: Requester =
        crate::grant_card::grant_card_tests::agent_in_session(&mut app.session_registry, session);
    tab.sessions.get_mut(&seat).expect("the pane").child =
        crate::PaneChild::Committed(agent.incarnation());
    ToolCaller {
        session,
        incarnation: agent.incarnation(),
        principal: ToolPrincipal::Run(agent.run()),
        connection: app
            .session_registry
            .connect(session, agent.incarnation())
            .expect("a running child connects"),
    }
}

/// **Two tabs**: the person's in front (`TabId(1)`), the caller's behind it (`TabId(2)`), and
/// the caller.
pub(crate) fn the_caller_behind(tag: &str) -> (HeadlessFolio, ToolCaller) {
    let front = tab_holding(leaf_saying("person"));
    let mut behind = tab_holding(leaf_saying("agent"));
    behind.id = TabId(2);
    let mut folio = HeadlessFolio::with_tabs(tag, vec![front, behind], 0);
    let caller = caller_in(&mut folio.app, &mut folio.window.tabs[1]);
    (folio, caller)
}

/// **One tab, the caller's, in front**, and the caller.
pub(crate) fn the_caller_in_front(tag: &str) -> (HeadlessFolio, ToolCaller) {
    let mut folio = HeadlessFolio::with_tabs(tag, vec![tab_holding(leaf_saying("agent"))], 0);
    let caller = caller_in(&mut folio.app, &mut folio.window.tabs[0]);
    (folio, caller)
}

/// The agent's Blank request for `opener`, under the application's web folder.
pub(crate) fn agents_request(
    runtime: &Runtime<'_, Headless>,
    opener: &BrowserOpener,
) -> bt_platform::EnvironmentRequest {
    browser_profiles::agent_blank_request(
        runtime
            .app
            .profile_folders
            .web_folder()
            .expect("a web folder"),
        browser_profiles::ProfileKeeping::Folders,
        opener,
    )
    .expect("an agent's Blank")
}

/// **An agent's browser seated beside `beside` in tab `index`** by the window's own roads — the
/// split, then the seat — with `opener` and `pane`, and no engine behind it.
pub(crate) fn seated(
    runtime: &mut Runtime<'_, Headless>,
    index: usize,
    beside: SeatId,
    pane: BrowserPaneId,
    opener: BrowserOpener,
) -> LeafId {
    let leaf = runtime
        .split_for_an_agent_browser(index, beside)
        .expect("the split is answered")
        .expect("the caller's pane splits");
    let request = agents_request(runtime, &opener);
    runtime
        .seat_an_agent_browser(
            leaf,
            index,
            WebSeat::shown_for_an_agent(BOUNDS, pane, opener, request),
            Vec::new(),
        )
        .expect("the seat is answered");
    leaf
}

/// The caller's own pane's seat in tab `index`.
pub(crate) fn callers_seat(runtime: &Runtime<'_, Headless>, index: usize) -> SeatId {
    *runtime.window.tabs[index]
        .panes()
        .next()
        .expect("the caller's pane")
        .0
}

/// RED — **the rule of a Blank browser's news, pure**: an endpoint told answers the pane and the
/// endpoint the seat's reader gives — or fails when it gives none; no endpoint answers why and
/// closes an agent's pane; Folio's own connection lost answers `Closed` and closes an agent's
/// pane; a download changes neither. A person's Blank is never closed by its news.
///
/// MUTATION: answer `EndpointTold` without asking the reader (`endpoint: None`) — the Ready
/// carries no endpoint; close on `NoEndpoint` whatever `agents` says — a person's Blank closes.
#[test]
fn the_news_of_a_blank_browser_answers_and_closes_by_the_rule() {
    let pane = browser_pane(1);
    let endpoint = || Some("http://127.0.0.1:50999".to_owned());
    assert_eq!(
        pane_news(&BlankBrowserEvent::EndpointTold, pane, true, endpoint),
        PaneNews {
            answer: Some(BrowserOpened::Ready {
                pane,
                endpoint: Some("http://127.0.0.1:50999".to_owned()),
            }),
            close: false,
        }
    );
    assert!(matches!(
        pane_news(&BlankBrowserEvent::EndpointTold, pane, true, || None).answer,
        Some(BrowserOpened::Failed { .. })
    ));
    for agents in [true, false] {
        assert_eq!(
            pane_news(
                &BlankBrowserEvent::NoEndpoint("refused".to_owned()),
                pane,
                agents,
                endpoint
            ),
            PaneNews {
                answer: Some(BrowserOpened::Failed {
                    detail: "refused".to_owned()
                }),
                close: agents,
            }
        );
        assert_eq!(
            pane_news(
                &BlankBrowserEvent::ConnectionLost("reset".to_owned()),
                pane,
                agents,
                endpoint
            ),
            PaneNews {
                answer: Some(BrowserOpened::Closed),
                close: agents,
            }
        );
    }
    let download = BlankBrowserEvent::Download(bt_platform::BlankDownload::Cancelled {
        guid: "a download".to_owned(),
    });
    assert_eq!(
        pane_news(&download, pane, true, || unreachable!(
            "a download reads no endpoint"
        )),
        PaneNews {
            answer: None,
            close: false,
        }
    );
}

/// RED — **an agent's browser opens beside its caller in the caller's own tab, behind the tab in
/// front, and nothing the person holds moves**: the pane lands in the caller's tab's tree; the tab
/// in front stays in front with its focus; the caller's tab's focus stays on the caller's pane;
/// no page holds the keyboard.
///
/// MUTATION: split in the tab in front (`self.window.active_tab` for `index`) — the pane lands in
/// the person's tab; `focus_seat(arriving)` after the seat — the caller's tab's focus moves.
#[test]
fn an_agents_browser_splits_beside_its_caller_in_a_tab_behind_without_the_focus() {
    let (mut folio, caller) = the_caller_behind("agent-browser-behind");
    let mut runtime = folio.runtime();
    let front_focus = runtime.window.tabs[0].seats.focus();
    let beside = callers_seat(&runtime, 1);
    let behind_focus = runtime.window.tabs[1].seats.focus();
    let leaf = seated(&mut runtime, 1, beside, browser_pane(1), caller.opener());
    assert_eq!(leaf.tab, TabId(2), "the caller's tab");
    assert!(
        runtime.window.tabs[1]
            .seats
            .preview_seats()
            .contains(&leaf.seat)
    );
    assert!(
        runtime.window.tabs[0].seats.preview_seats().is_empty(),
        "nothing in the person's tab"
    );
    assert_eq!(
        runtime.window.active_tab, 0,
        "the person's tab stays in front"
    );
    assert_eq!(runtime.window.tabs[0].seats.focus(), front_focus);
    assert_eq!(runtime.window.tabs[1].seats.focus(), behind_focus);
    assert_eq!(runtime.window.tabs[1].focused_leaf, beside);
    assert!(!runtime.page_holds_the_keyboard());
}

/// RED — **on the tab in front, a page that takes the keyboard on its own account is handed it
/// back** (Playwright's `bringToFront`): the split and the seat leave the focus on the caller's
/// pane, and the engine's own focus report is answered by the window's rule — the receipt torn
/// up, the layout's focus where it was.
///
/// MUTATION: `focus_seat(leaf.seat)` in `seat_an_agent_browser` — the layout's focus is the page.
#[test]
fn an_agents_browser_in_front_never_keeps_the_focus_even_when_its_page_asks() {
    let (mut folio, caller) = the_caller_in_front("agent-browser-front");
    let mut runtime = folio.runtime();
    let beside = callers_seat(&runtime, 0);
    let focus = runtime.window.tabs[0].seats.focus();
    let leaf = seated(&mut runtime, 0, beside, browser_pane(1), caller.opener());
    assert_eq!(
        runtime.window.tabs[0].seats.focus(),
        focus,
        "the split moved no focus"
    );
    assert_eq!(runtime.window.tabs[0].focused_leaf, beside);
    runtime
        .apply_web_outcomes(leaf, vec![WebOutcome::PageFocus(true)])
        .expect("the page's focus is answered");
    assert_eq!(
        runtime.window.web_keyboard, None,
        "the keyboard is taken back"
    );
    assert_eq!(runtime.window.tabs[0].seats.focus(), focus);
    assert!(!runtime.page_holds_the_keyboard());
}

/// RED — **an agent's page is neither saved nor listed** (ruling 9): its commit puts no row in
/// its tab's switcher and leaves its pane showing no page buffer, so the layout writes an empty
/// preview pane in its slot. A person's page committed the same way is both.
///
/// MUTATION: drop `.filter(|web| !web.opened_by_an_agent())` from `commit_web_page` — the
/// agent's page gets its row and its buffer.
#[test]
fn an_agents_page_is_neither_saved_nor_listed() {
    let (mut folio, caller) = the_caller_in_front("agent-browser-unsaved");
    let mut runtime = folio.runtime();
    let beside = callers_seat(&runtime, 0);
    let agents = seated(&mut runtime, 0, beside, browser_pane(1), caller.opener());
    let persons = runtime
        .split_for_an_agent_browser(0, beside)
        .expect("the split is answered")
        .expect("the caller's pane splits");
    let blank = browser_profiles::environment_request(
        &PaneProfile::Blank,
        runtime
            .app
            .profile_folders
            .web_folder()
            .expect("a web folder"),
        browser_profiles::ProfileKeeping::Folders,
        None,
    )
    .expect("a person's Blank");
    runtime
        .seat_an_agent_browser(
            persons,
            0,
            WebSeat::shown_on_profile(BOUNDS, blank),
            Vec::new(),
        )
        .expect("the seat is answered");
    for (leaf, url) in [
        (agents, "https://example.com/agent"),
        (persons, "https://example.com/person"),
    ] {
        let said = runtime
            .window
            .web
            .get_mut(&leaf)
            .expect("the seat")
            .landed_at(url);
        assert!(said.contains(&WebOutcome::Committed), "{said:?}");
        runtime
            .apply_web_outcomes(leaf, said)
            .expect("the commit is answered");
    }
    let shows_a_page = |runtime: &Runtime<'_, Headless>, leaf: LeafId| {
        runtime.window.tabs[0]
            .preview_panes
            .get(crate::PreviewSurface::Seat(leaf))
            .is_some_and(|pane| matches!(pane.content(), crate::pane_content::PaneContent::Page(_)))
    };
    assert!(
        !shows_a_page(&runtime, agents),
        "the agent's pane holds no page buffer"
    );
    assert!(shows_a_page(&runtime, persons), "the person's does");
    assert_eq!(
        runtime.window.tabs[0].preview_pool.len(),
        1,
        "one row: the person's page alone"
    );
}

/// RED — **a window an agent's page asks for opens no pane**: the person's page's own request
/// opens one beside it, the agent's opens nothing.
///
/// MUTATION: drop the `opened_by_an_agent` arm in `apply_web_outcomes` — a pane opens.
#[test]
fn a_window_an_agents_page_asks_for_opens_no_pane() {
    let (mut folio, caller) = the_caller_in_front("agent-browser-no-window");
    let mut runtime = folio.runtime();
    let beside = callers_seat(&runtime, 0);
    let leaf = seated(&mut runtime, 0, beside, browser_pane(1), caller.opener());
    let panes = runtime.window.tabs[0].seats.pane_count();
    runtime
        .apply_web_outcomes(
            leaf,
            vec![WebOutcome::NewWindow(crate::webhost::NewWindow::Open(
                "https://example.com/popup".to_owned(),
            ))],
        )
        .expect("the request is answered");
    assert_eq!(runtime.window.tabs[0].seats.pane_count(), panes);
}

/// RED — **closing an agent's browser in a tab behind leaves the person where they are**: the
/// pane leaves the caller's tree and its seat closes, the tab in front stays in front, and a close
/// of a pane already gone is nothing.
///
/// MUTATION: `close_pane` whatever the tab (the active-tab road) — it closes the person's focused
/// seat in the tab in front, which does not hold the leaf.
#[test]
fn closing_an_agents_browser_in_a_tab_behind_leaves_the_person_where_they_are() {
    let (mut folio, caller) = the_caller_behind("agent-browser-close-behind");
    let mut runtime = folio.runtime();
    let beside = callers_seat(&runtime, 1);
    let leaf = seated(&mut runtime, 1, beside, browser_pane(1), caller.opener());
    let front_panes = runtime.window.tabs[0].seats.pane_count();
    runtime
        .close_an_agent_browser(leaf)
        .expect("the close is answered");
    assert!(
        !runtime.window.tabs[1]
            .seats
            .preview_seats()
            .contains(&leaf.seat)
    );
    assert_eq!(
        runtime.window.tabs[1].seats.pane_count(),
        1,
        "the caller's pane stays"
    );
    assert_eq!(runtime.window.tabs[0].seats.pane_count(), front_panes);
    assert_eq!(runtime.window.active_tab, 0);
    runtime
        .close_an_agent_browser(leaf)
        .expect("a second close is nothing");
    runtime
        .turn(std::time::Instant::now(), true)
        .expect("a turn");
    assert!(
        runtime
            .window
            .web
            .get(&leaf)
            .is_none_or(WebSeat::is_closing),
        "its seat closes with its pane"
    );
}

/// **An application with the caller in front, and two agents' browsers beside it**: the caller's,
/// and another agent's in the same tab.
fn an_application_with_two_agents_browsers(tag: &str) -> (HeadlessApplication, ToolCaller) {
    let (folio, caller) = the_caller_in_front(tag);
    let mut application = HeadlessApplication::of(folio);
    let other = BrowserOpener {
        session: caller.session,
        incarnation: caller.incarnation,
        run: None,
    };
    let mut runtime = application.runtime();
    let beside = callers_seat(&runtime, 0);
    seated(&mut runtime, 0, beside, browser_pane(1), caller.opener());
    seated(&mut runtime, 0, beside, browser_pane(2), other);
    (application, caller)
}

/// RED — **`browser_list` names each browser pane of the caller's tab, and `browser_close` closes
/// the caller's own alone**: another opener's pane is refused `not_yours`, an id no pane has
/// `no_such_pane`, and the caller's own closes. No pane here has an engine, so none has an
/// endpoint to name.
///
/// MUTATION: compare sessions alone in `close_agent_browser` (`web.opener().map(|o| o.session)`)
/// — the program in the same pane's browser closes for the agent's run.
#[test]
fn list_names_the_callers_tab_and_close_closes_the_callers_own_alone() {
    let (mut application, caller) =
        an_application_with_two_agents_browsers("agent-browser-list-close");
    let listed = application
        .folio
        .agent_browser_panes(&caller)
        .expect("the caller's pane is in a tab");
    assert_eq!(
        listed,
        vec![
            BrowserPaneFacts {
                pane: browser_pane(1),
                profile: BrowserProfileKind::Blank,
                endpoint: None,
            },
            BrowserPaneFacts {
                pane: browser_pane(2),
                profile: BrowserProfileKind::Blank,
                endpoint: None,
            },
        ]
    );
    assert_eq!(
        application
            .folio
            .close_agent_browser(&caller, browser_pane(2)),
        Err(CallRefusal::NotYours)
    );
    assert_eq!(
        application
            .folio
            .close_agent_browser(&caller, browser_pane(9)),
        Err(CallRefusal::NoSuchPane)
    );
    assert_eq!(
        application
            .folio
            .close_agent_browser(&caller, browser_pane(1)),
        Ok(())
    );
    let left: Vec<BrowserPaneId> = application
        .folio
        .agent_browser_panes(&caller)
        .expect("the caller's pane is in a tab")
        .into_iter()
        .map(|facts| facts.pane)
        .collect();
    assert_eq!(left, [browser_pane(2)]);
}

/// RED — **`browser_open` is refused before any pane exists** where the platform opens no agent
/// pane — neither Windows nor macOS (a Mac opens one since T-05-BROWSER-TOOLS, with no endpoint)
/// — with its closed word and one sentence (ruling 7), and for a caller whose pane is in no tab.
///
/// MUTATION: drop the platform's check — another Unix goes on to look for the caller's tab.
#[test]
fn an_open_is_refused_where_no_agent_pane_opens_and_for_a_caller_in_no_tab() {
    let (folio, caller) = the_caller_in_front("agent-browser-refused");
    let mut application = HeadlessApplication::of(folio);
    let operation = operations(1)[0];
    let seats = |application: &mut HeadlessApplication| {
        application.runtime().window.tabs[0].seats.pane_count()
    };
    let panes = seats(&mut application);
    application.folio.platform = bt_platform::HostPlatform::OtherUnix;
    assert_eq!(
        application
            .folio
            .open_agent_browser(&caller, operation, None),
        Err(BrowserRefused {
            refusal: CallRefusal::NotOnThisPlatform,
            detail: NOT_ON_THIS_PLATFORM.to_owned(),
        })
    );
    application.folio.platform = bt_platform::HostPlatform::Windows;
    // A session no pane shows.
    let stranger = ToolCaller {
        session: application
            .folio
            .app
            .as_mut()
            .expect("the application")
            .session_registry
            .create(bt_platform::attention_pipe::unguessable_bits())
            .expect("fresh bits are no issued id"),
        ..caller
    };
    assert_eq!(
        application
            .folio
            .open_agent_browser(&stranger, operation, None),
        Err(BrowserRefused {
            refusal: CallRefusal::NotInYourTab,
            detail: NO_CALLERS_TAB.to_owned(),
        })
    );
    assert_eq!(application.folio.agent_browser_panes(&stranger), None);
    assert_eq!(seats(&mut application), panes, "no pane was made");
}

/// RED — **when its opener's run ends, the pane stays and nobody reaches its browser** (ruling 5):
/// the turn's settle lets the seat go of its opener and moves it off the agent's Blank, and the
/// open still waiting on it is answered `browser_closed`. While the run stands, nothing changes.
///
/// MUTATION: skip the release in `settle_agent_browsers` — the opener stays on the seat.
#[test]
fn when_its_openers_run_ends_the_pane_stays_and_its_open_is_answered_closed() {
    let (mut application, caller) = an_application_with_two_agents_browsers("agent-browser-ended");
    let operation = operations(1)[0];
    let app = application.folio.app.as_mut().expect("the application");
    app.agent_browsers.wait(operation, browser_pane(1));
    application.folio.settle_agent_browsers().expect("a settle");
    let app = application.folio.app.as_mut().expect("the application");
    assert!(
        app.agent_browsers.take_answers().is_empty(),
        "the run stands: nothing answered"
    );

    // The caller's child is replaced: its run is over.
    let _ = crate::grant_card::grant_card_tests::landed_child(
        &mut app.session_registry,
        caller.session,
    );
    application.folio.settle_agent_browsers().expect("a settle");
    let app = application.folio.app.as_mut().expect("the application");
    assert_eq!(
        app.agent_browsers.take_answers(),
        [(operation, BrowserOpened::Closed)]
    );
    let runtime = application.runtime();
    let web = runtime
        .window
        .web
        .values()
        .find(|web| web.browser_pane() == browser_pane(1))
        .expect("the pane stays");
    assert_eq!(web.opener(), None, "nobody is its opener");
    assert_eq!(web.endpoint_for(&caller.opener()), None);
    assert_eq!(web.pane_profile().kind(), BrowserProfileKind::Blank);
    assert!(
        !web.asks_an_endpoint(),
        "the person's Blank it moved to carries no endpoint"
    );
}

/// RED — **an open withdrawn before its answer closes its pane**: nobody would be told its
/// endpoint.
///
/// MUTATION: forget the pane in `withdraw_agent_browser_open` (return before the close) — the
/// pane stays.
#[test]
fn a_withdrawn_open_closes_its_pane() {
    let (mut application, _) = an_application_with_two_agents_browsers("agent-browser-withdrawn");
    let operation = operations(1)[0];
    let app = application.folio.app.as_mut().expect("the application");
    app.agent_browsers.wait(operation, browser_pane(1));
    application.folio.withdraw_agent_browser_open(operation);
    assert_eq!(
        application.folio.browser_seat(browser_pane(1)),
        None,
        "the withdrawn open's pane is closed"
    );
    assert!(
        application.folio.browser_seat(browser_pane(2)).is_some(),
        "the other stays"
    );
    let app = application.folio.app.as_mut().expect("the application");
    assert!(
        app.agent_browsers.take_answers().is_empty(),
        "and nothing is answered"
    );
}

/// RED (P1) — **no endpoint but on an agent's Blank** (Q34): a person's Blank, Folio's own profile
/// and a named profile ask their browser for none; the one request that does is the agent's.
///
/// MUTATION: `endpoint = true` in `environment_request`'s Blank arm — a person's Blank asks for
/// one.
#[test]
fn a_persons_blank_has_no_endpoint() {
    let (mut folio, caller) = the_caller_in_front("agent-browser-no-person-endpoint");
    let runtime = folio.runtime();
    let folder = runtime
        .app
        .profile_folders
        .web_folder()
        .expect("a web folder")
        .to_path_buf();
    for profile in [
        PaneProfile::Blank,
        PaneProfile::Own,
        PaneProfile::Named("p1".to_owned()),
    ] {
        let request = browser_profiles::environment_request(
            &profile,
            &folder,
            browser_profiles::ProfileKeeping::Folders,
            None,
        )
        .expect("a person's profile is asked for");
        assert!(!request.endpoint(), "{profile:?} asks for no endpoint");
    }
    assert!(agents_request(&runtime, &caller.opener()).endpoint());
}

/// RED (Codex's review of ticket 20, P2) — **an engine refused where it stands answers the open
/// and closes its pane**, through the admitted open itself: the seat applies its engine's refusal
/// on the way in, and the open is already waiting on its pane, so it is answered why, the pane is
/// closed, and nothing is left waiting. (The headless window is scripted to give the page an
/// address, so the seat is made; its environment is then refused where it stands — in a test
/// process the WebView2 override variables were never cleared, or the engine door refuses a test
/// thread — which is the engine's immediate refusal the open meets.)
///
/// MUTATION: register the wait after `open_an_agent_browser_on` returns, as before — the fault
/// finds no open, and the open waits on a pane whose engine has already failed.
#[test]
fn an_engine_refused_where_it_stands_answers_the_open_and_closes_its_pane() {
    let (folio, caller) = the_caller_in_front("agent-browser-engine-refused");
    folio
        .window
        .window
        .answers
        .set(crate::headless::PlatformAnswers {
            hosts_pages: true,
            ..crate::headless::PlatformAnswers::default()
        });
    let mut application = HeadlessApplication::of(folio);
    let operation = operations(1)[0];
    let opener = caller.opener();
    let panes = application.runtime().window.tabs[0].seats.pane_count();
    let request = agents_request(&application.runtime(), &opener);
    let place = super::callers_pane_in(&application.folio.windows, &opener)
        .expect("the caller's pane is in a tab");
    application
        .folio
        .open_admitted_agent_browser(operation, opener, request, place, browser_pane(7))
        .expect("an admitted open is answered");
    let app = application.folio.app.as_mut().expect("the application");
    assert!(app.agent_browsers.waiting.is_empty(), "nothing waits");
    let answers = app.agent_browsers.take_answers();
    assert!(
        matches!(
            answers.as_slice(),
            [(answered, BrowserOpened::Failed { detail })]
                if *answered == operation && !detail.contains("headless window")
        ),
        "the seat was made, and its engine's own refusal is the answer: {answers:?}"
    );
    assert_eq!(application.folio.browser_seat(browser_pane(7)), None);
    assert_eq!(
        application.runtime().window.tabs[0].seats.pane_count(),
        panes,
        "the pane is closed"
    );
}

/// RED (Codex's review of ticket 20, P2) — **a move to another profile while the browser starts
/// answers the open, and leaves the pane, now the person's, open**: before the environment was
/// adopted (no engine) and after it but before any endpoint was told (the engine up), the person's
/// move takes the opener away, and the turn's settle answers the open why.
///
/// MUTATION: drop the moved panes' answers from `settle_agent_browsers` — the open waits for good.
#[test]
fn a_move_while_its_browser_starts_answers_the_open_and_keeps_the_pane() {
    let (mut application, _) = an_application_with_two_agents_browsers("agent-browser-moved");
    let operations = operations(2);
    {
        let app = application.folio.app.as_mut().expect("the application");
        app.agent_browsers.wait(operations[0], browser_pane(1));
        app.agent_browsers.wait(operations[1], browser_pane(2));
    }
    // Pane 2's engine is up, its endpoint not yet told; pane 1 has no engine at all.
    let (_, up) = application
        .folio
        .browser_seat(browser_pane(2))
        .expect("pane 2");
    {
        let mut runtime = application.runtime();
        let said = runtime
            .window
            .web
            .get_mut(&up)
            .expect("the seat")
            .landed_at("about:blank");
        runtime.apply_web_outcomes(up, said).expect("answered");
    }
    for pane in [browser_pane(1), browser_pane(2)] {
        let (_, leaf) = application.folio.browser_seat(pane).expect("the pane");
        application
            .runtime()
            .move_web_page_to_profile(leaf, &PaneProfile::Own)
            .expect("the move is answered");
    }
    application.folio.settle_agent_browsers().expect("a settle");
    let app = application.folio.app.as_mut().expect("the application");
    assert!(app.agent_browsers.waiting.is_empty(), "nothing waits");
    let mut answers = app.agent_browsers.take_answers();
    answers.sort_by_key(|(operation, _)| *operation);
    let moved = BrowserOpened::Failed {
        detail: MOVED_BEFORE_READY.to_owned(),
    };
    assert_eq!(
        answers,
        [
            (operations[0], moved.clone()),
            (operations[1], moved.clone())
        ]
    );
    for pane in [browser_pane(1), browser_pane(2)] {
        let (window, leaf) = application
            .folio
            .browser_seat(pane)
            .expect("the pane stays");
        let runtime = application.folio.runtime(window).expect("its window");
        let web = runtime.window.web.get(&leaf).expect("its seat");
        assert_eq!(web.opener(), None, "the person's now");
        assert!(!web.asks_an_endpoint());
    }
}

/// RED (Codex's review of ticket 20, P2) — **a ready answer the turn has not yet handed to the
/// face is withdrawn with its open**, and its pane closed: the face still counts the call as
/// waiting, so a cancel, a closed connection or a revoke in between reaches the host's
/// withdrawal, which takes the answer back; the drain then hands nothing over. (That a closed
/// connection withdraws every waiting open is the face's own test,
/// `an_open_withdrawn_or_disconnected_closes_its_pane`.)
///
/// MUTATION: search only the waiting opens in `AgentBrowsers::withdraw` — the ready pane and its
/// endpoint stay, and the drain hands over an answer for a call nobody waits for.
#[test]
fn a_ready_answer_not_yet_taken_is_withdrawn_with_its_open() {
    let (mut application, _) = an_application_with_two_agents_browsers("agent-browser-queued");
    let operations = operations(2);
    let app = application.folio.app.as_mut().expect("the application");
    app.agent_browsers.wait(operations[0], browser_pane(1));
    app.agent_browsers.wait(operations[1], browser_pane(2));
    for pane in [browser_pane(1), browser_pane(2)] {
        assert!(app.answer_agent_open(
            pane,
            BrowserOpened::Ready {
                pane,
                endpoint: Some("http://127.0.0.1:1".to_owned()),
            },
        ));
    }
    // The first call is withdrawn (its connection closed) before the turn drains the answers.
    application.folio.withdraw_agent_browser_open(operations[0]);
    assert_eq!(
        application.folio.browser_seat(browser_pane(1)),
        None,
        "the withdrawn open's ready pane is closed"
    );
    assert!(application.folio.browser_seat(browser_pane(2)).is_some());
    let app = application.folio.app.as_mut().expect("the application");
    let drained = app.agent_browsers.take_answers();
    assert_eq!(
        drained
            .iter()
            .map(|(operation, _)| *operation)
            .collect::<Vec<_>>(),
        [operations[1]],
        "the drain hands over the other's answer alone"
    );
}

/// RED (review P2-2) — **an agent's `pane_focus` brings a browser seat forward and focuses it**:
/// the caller's browser stands in the tab behind; the focus the Allow carries out puts that tab in
/// front and the layout's focus on the browser's seat — a seat no terminal holds — and answers
/// `Focused` only then. A browser no window holds answers that it failed, and moves nothing.
///
/// MUTATION: walk the notification's route alone (its terminal-only seat check) — the tab comes
/// forward, the browser's seat is not focused, and the answer is `Failed`.
#[test]
fn an_agents_focus_brings_a_browser_seat_in_a_tab_behind_forward() {
    use bt_workbench::tool_face::{PaneFocused, PaneRef};

    let (folio, caller) = the_caller_behind("agent-browser-focus");
    let mut application = HeadlessApplication::of(folio);
    let leaf = {
        let mut runtime = application.runtime();
        let beside = callers_seat(&runtime, 1);
        seated(&mut runtime, 1, beside, browser_pane(1), caller.opener())
    };
    crate::webhost::WebSeat::answer_the_next_page_focus(Ok(()));
    assert_eq!(
        application
            .folio
            .focus_for_an_agent(PaneRef::Browser(browser_pane(1))),
        PaneFocused::Focused(PaneRef::Browser(browser_pane(1)))
    );
    {
        let runtime = application.runtime();
        assert_eq!(
            runtime.window.active_tab, 1,
            "the browser's tab is in front"
        );
        assert_eq!(
            runtime.window.tabs[1].seats.focus(),
            leaf.seat,
            "the browser's seat holds the focus"
        );
    }
    assert!(matches!(
        application
            .folio
            .focus_for_an_agent(PaneRef::Browser(browser_pane(9))),
        PaneFocused::Failed { .. }
    ));
    assert_eq!(
        application.runtime().window.tabs[1].seats.focus(),
        leaf.seat
    );
}

/// RED (Codex's part-2 r3 review, P2-1) — **`pane_focus` on a browser hands its page the
/// keyboard, or answers that it did not**: the caller's browser stands in the tab behind. A focus
/// whose native handoff the engine takes answers `Focused` with the page holding the keyboard; one
/// whose handoff is refused answers `Failed`, and the page is not said to hold it.
///
/// MUTATION: answer from the layout's focus alone, without the handoff — the page never holds
/// the keyboard and a refused handoff still answers `Focused`.
#[test]
fn an_agents_focus_on_a_browser_hands_its_page_the_keyboard_or_says_it_did_not() {
    use bt_workbench::tool_face::{PaneFocused, PaneRef};

    let (folio, caller) = the_caller_behind("agent-browser-keyboard");
    let mut application = HeadlessApplication::of(folio);
    let leaf = {
        let mut runtime = application.runtime();
        let beside = callers_seat(&runtime, 1);
        seated(&mut runtime, 1, beside, browser_pane(1), caller.opener())
    };
    crate::webhost::WebSeat::answer_the_next_page_focus(Err("refused".to_owned()));
    assert!(
        matches!(
            application
                .folio
                .focus_for_an_agent(PaneRef::Browser(browser_pane(1))),
            PaneFocused::Failed { .. }
        ),
        "a refused handoff is a focus not taken"
    );
    assert_eq!(application.runtime().window.web_keyboard, None);
    crate::webhost::WebSeat::answer_the_next_page_focus(Ok(()));
    assert_eq!(
        application
            .folio
            .focus_for_an_agent(PaneRef::Browser(browser_pane(1))),
        PaneFocused::Focused(PaneRef::Browser(browser_pane(1)))
    );
    assert_eq!(
        application.runtime().window.web_keyboard,
        Some(leaf),
        "the page holds the keyboard"
    );
}

/// RED (Codex's part-2 review, P2-10) — **a `Ready` not yet taken does not outlive its pane**:
/// both opens are answered `Ready` and queued; before the turn hands them to the face, the first
/// pane's browser loses Folio's connection (its news answers the pane `Closed`) and the second is
/// closed. The drain hands over `Closed` for both — never an endpoint that is gone. A second
/// `Ready` for a pane changes nothing.
///
/// MUTATION: answer only the opens still waiting in `AgentBrowsers::answer`, or settle only the
/// waiting opens — the drain hands over a dead endpoint.
#[test]
fn a_queued_ready_is_answered_again_when_its_pane_goes_before_it_is_taken() {
    let (mut application, _) = an_application_with_two_agents_browsers("agent-browser-ready-gone");
    let operations = operations(2);
    let app = application.folio.app.as_mut().expect("the application");
    app.agent_browsers.wait(operations[0], browser_pane(1));
    app.agent_browsers.wait(operations[1], browser_pane(2));
    for pane in [browser_pane(1), browser_pane(2)] {
        assert!(app.answer_agent_open(
            pane,
            BrowserOpened::Ready {
                pane,
                endpoint: Some("http://127.0.0.1:1".to_owned()),
            },
        ));
        assert!(
            !app.answer_agent_open(
                pane,
                BrowserOpened::Ready {
                    pane,
                    endpoint: Some("http://127.0.0.1:2".to_owned()),
                },
            ),
            "a second Ready changes nothing"
        );
    }
    // The first pane's connection is lost: its news answers the pane `Closed`.
    assert!(app.answer_agent_open(browser_pane(1), BrowserOpened::Closed));
    // The second pane is closed before the turn drains.
    application.folio.close_browser_pane(browser_pane(2));
    let _ = application.folio.settle_agent_browser_answers();
    let app = application.folio.app.as_mut().expect("the application");
    let drained = app.agent_browsers.take_answers();
    assert_eq!(
        drained,
        vec![
            (operations[0], BrowserOpened::Closed),
            (operations[1], BrowserOpened::Closed),
        ],
        "no endpoint that went is handed over"
    );
}

/// RED (Codex's part-2 review, P2-12) — **a terminal open that fails before its session is in the
/// tab takes its seat back**: in the tab behind and in the tab in front, a shell's birth that
/// fails after its split leaves the tab's seats and sessions as they were — every terminal seat
/// with its session, none without.
///
/// MUTATION: return the birth's error without closing the seat in `split_for_an_agents_shell` —
/// the tab keeps a seat no session stands on.
#[test]
fn a_failed_shell_birth_takes_its_seat_back() {
    for (tag, index) in [("behind", 1), ("front", 0)] {
        let (mut folio, _) = the_caller_behind(&format!("agent-shell-fails-{tag}"));
        let mut runtime = folio.runtime();
        let beside = *runtime.window.tabs[index].panes().next().expect("a pane").0;
        let before = (
            runtime.window.tabs[index].seats.pane_count(),
            runtime.window.tabs[index].sessions.len(),
        );
        runtime.fail_the_next_shell_birth();
        let seed = crate::SplitSeed::Inherit.applied(crate::profiles::fallback_profile_id(), None);
        assert!(
            runtime
                .split_for_an_agents_shell(index, beside, seed, crate::Construction::New)
                .is_err(),
            "{tag}: the birth failed"
        );
        let tab = &runtime.window.tabs[index];
        assert_eq!(
            (tab.seats.pane_count(), tab.sessions.len()),
            before,
            "{tag}: the tab's seats and sessions are as they were"
        );
    }
}

/// RED (Codex's part-2 r2 review, P2-8) — **a shell born in the tab in front is the open's answer
/// even when its presentation fails**: the session is in the tab, so the split answers its id —
/// never an error a retry would meet with a second child — and the tab holds exactly one new
/// session, on a seat of its own.
///
/// MUTATION: return the presentation's error with `?` — the split answers an error while its
/// child runs.
#[test]
fn a_born_shell_whose_presentation_fails_is_still_the_opens_answer() {
    let (mut folio, _) = the_caller_behind("agent-shell-presented-late");
    let mut runtime = folio.runtime();
    let index = runtime.window.active_tab;
    let beside = *runtime.window.tabs[index].panes().next().expect("a pane").0;
    let before = runtime.window.tabs[index].sessions.len();
    runtime.fail_the_next_shell_presentation();
    let seed = crate::SplitSeed::Inherit.applied(crate::profiles::fallback_profile_id(), None);
    let born = runtime
        .split_for_an_agents_shell(index, beside, seed, crate::Construction::New)
        .expect("a born pane is answered, its presentation failing or not")
        .expect("room for the pane");
    let tab = &runtime.window.tabs[index];
    assert_eq!(tab.sessions.len(), before + 1, "one child, not two");
    assert!(
        tab.sessions.values().any(|pane| pane.identity == born),
        "the answer names the pane in the tab"
    );
    assert_eq!(
        tab.seats.pane_count(),
        tab.sessions.len(),
        "every seat has its session"
    );
}
