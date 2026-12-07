//! **An agent's Blank browser panes** (0.5.0 T-05-AGENT-BLANK-ENDPOINT, ticket 20; B1b on Windows,
//! the agent's side; `docs/plans/design/browser-multi-instance-2026-11-30.md` §2, §3, §6; the
//! session note §3.5).
//!
//! `folio browser open` asks, through the caller's tool credential, for a browser pane of its own:
//! a pane split beside the caller's pane in the caller's own tab, on a Blank profile made fresh for
//! it, whose browser carries a debugging endpoint on loopback. This module is the application's
//! side of the three verbs the tool face routes (`bt_workbench::tool_face`, `browser_open`,
//! `browser_list`, `browser_close`); the window's side is `runtime::agent_panes`.
//!
//! - **The opener is the credential's caller**, never an argument: the child and the run the
//!   credential resolved to ([`bt_workbench::tool_face::ToolCaller::opener`]). It is set once, on
//!   the seat, and only ever taken away — by a person's move of the page to another profile, or by
//!   its run's end ([`FolioApp::settle_agent_browsers`]), which moves the page to a fresh Blank of
//!   the person's so the agent's browser and its endpoint end whole while the pane lives on.
//! - **The endpoint is told once**, in the open's reply, read through the seat's one reader
//!   (`webhost::WebSeat::endpoint_for`) and nowhere else: never in an environment variable, a file
//!   or a log line. `browser_list` names it again to its opener alone.
//! - **No focus moves**: the pane opens beside the caller's pane without taking the keyboard, and
//!   a page that takes it on its own account — Playwright's `bringToFront` among them — is handed
//!   it back by the window's own rule (`Runtime::settle_the_web_keyboard`).
//! - **Not saved**: an agent's pane is never written into the session's layout as a page. Its slot
//!   comes back as an empty preview pane after a restart; its page, its profile and its endpoint do
//!   not (the coordinator's ruling 9). Its page puts no row in the tab's switcher either.
//! - **Not on this platform**, outside Windows until ticket 14: `browser_open` is refused
//!   `not_on_this_platform` (ruling 7).
//!
//! The three domain functions and the answers' queue are what ticket 24's production tool host
//! calls; until it lands they have no caller in the product.

use crate::window_seam::prelude::*;
use crate::{FolioApp, LeafId, PaneChild, browser_profiles};
use bt_layout::SeatId;
use bt_workbench::session::{BrowserOpener, BrowserPaneId};
use bt_workbench::tool_face::{
    BrowserOpened, BrowserPaneFacts, BrowserRefused, CallRefusal, OperationId, ToolCaller,
};
use winit::window::WindowId;

/// **What `browser_open` is refused with outside Windows** (ruling 7): one sentence, and no
/// promise of when.
pub(crate) const NOT_ON_THIS_PLATFORM: &str = bt_platform::AGENT_BLANK_NOT_ON_THIS_PLATFORM;

/// **What a waiting `browser_open` is answered when the person moved its pane to another browser
/// profile first** (Codex's review of ticket 20, P2): the pane is the person's now, with no
/// endpoint.
pub(crate) const MOVED_BEFORE_READY: &str = "The pane was moved to another browser profile before its browser was ready; it has no endpoint.";

/// **What `browser_open` is refused with when its caller's pane is in no tab.**
pub(crate) const NO_CALLERS_TAB: &str = "The pane this call came from is in no tab of this Folio.";

/// **The opens waiting on their browser, and the answers the tools have not yet taken** — on the
/// application, for `session_registry`'s reason: a pane moves between windows and its open goes
/// with it.
#[derive(Debug, Default)]
pub(crate) struct AgentBrowsers {
    /// Each open admitted and not yet answered, with the pane it made.
    waiting: Vec<(OperationId, BrowserPaneId)>,
    /// The answers, oldest first.
    answers: Vec<(OperationId, BrowserOpened)>,
}

impl AgentBrowsers {
    /// An open admitted: `pane` is its, and its answer waits for the browser.
    pub(crate) fn wait(&mut self, operation: OperationId, pane: BrowserPaneId) {
        self.waiting.push((operation, pane));
    }

    /// **The open `operation` withdrawn** — its caller cancelled or went: the pane it made, for
    /// the caller to close, and no answer. **An answer queued and not yet taken is withdrawn with
    /// it** (Codex's review of ticket 20, P2): until the turn hands it to the tool face the face
    /// still counts the call as waiting, so a withdrawal in between takes the answer back, and a
    /// ready pane's endpoint, which nobody will be told now, goes with its pane.
    fn withdraw(&mut self, operation: OperationId) -> Option<BrowserPaneId> {
        if let Some(pane) = self.stop_waiting(operation) {
            return Some(pane);
        }
        let at = self
            .answers
            .iter()
            .position(|(answered, _)| *answered == operation)?;
        match self.answers.remove(at).1 {
            BrowserOpened::Ready { pane, .. } => Some(pane),
            BrowserOpened::Failed { .. } | BrowserOpened::Closed => None,
        }
    }

    /// **An open whose seat never came, unwound**: its wait taken back and the open answered
    /// `opened` — unless the seat's own road answered it already.
    fn unwind(&mut self, operation: OperationId, opened: BrowserOpened) {
        if self.stop_waiting(operation).is_some() {
            self.answers.push((operation, opened));
        }
    }

    /// The open `operation` no longer waiting: its pane, when it was.
    fn stop_waiting(&mut self, operation: OperationId) -> Option<BrowserPaneId> {
        let at = self
            .waiting
            .iter()
            .position(|(waiting, _)| *waiting == operation)?;
        Some(self.waiting.remove(at).1)
    }

    /// **The open waiting on `pane` answered** `opened`; `false` when none waits on it. **A
    /// `Ready` queued for `pane` and not yet taken is answered again** when `opened` says the pane
    /// went or is no longer its opener's (Codex's part-2 review, P2-10): until the turn hands it to
    /// the tool face, an endpoint that is gone — the pane closed, its connection lost, the pane
    /// moved or let go of — is not told; a second `Ready` changes nothing.
    fn answer(&mut self, pane: BrowserPaneId, opened: BrowserOpened) -> bool {
        let Some(at) = self
            .waiting
            .iter()
            .position(|(_, waiting)| *waiting == pane)
        else {
            if matches!(opened, BrowserOpened::Ready { .. }) {
                return false;
            }
            let Some(queued) = self.answers.iter_mut().find(|(_, answer)| {
                matches!(answer, BrowserOpened::Ready { pane: ready, .. } if *ready == pane)
            }) else {
                return false;
            };
            queued.1 = opened;
            return true;
        };
        let (operation, _) = self.waiting.remove(at);
        self.answers.push((operation, opened));
        true
    }

    /// The panes a `Ready` not yet taken names.
    fn ready_panes(&self) -> impl Iterator<Item = BrowserPaneId> + '_ {
        self.answers.iter().filter_map(|(_, answer)| match answer {
            BrowserOpened::Ready { pane, .. } => Some(*pane),
            BrowserOpened::Failed { .. } | BrowserOpened::Closed => None,
        })
    }

    /// **Every answer not yet taken**, oldest first: the window's turn hands each to the tool face
    /// (`ToolFace::browser_opened`).
    pub(crate) fn take_answers(&mut self) -> Vec<(OperationId, BrowserOpened)> {
        std::mem::take(&mut self.answers)
    }
}

impl<B: Backend> crate::App<B> {
    /// **The open waiting on `pane` answered** `opened` — the window's one way to answer it, so
    /// the opens and their answers have one writer, this module; `false` when none waits on it.
    pub(crate) fn answer_agent_open(&mut self, pane: BrowserPaneId, opened: BrowserOpened) -> bool {
        self.agent_browsers.answer(pane, opened)
    }
}

/// **What a Blank browser's news does to its agent's pane**: answer the open waiting on it, close
/// the pane, both, or nothing (ticket 20). `endpoint` is the seat's own reader's answer for the
/// pane's opener, read only for an endpoint told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PaneNews {
    /// What the open waiting on the pane is answered, if one is.
    pub(crate) answer: Option<BrowserOpened>,
    /// Whether the pane is closed.
    pub(crate) close: bool,
}

/// **The rule** — pure, so it is tested without a browser: an endpoint told answers the pane and
/// its endpoint; an endpoint that will not come answers why, and closes an agent's pane, which has
/// nothing to offer its opener without one; Folio's own connection lost — rule A no longer held —
/// closes an agent's pane and answers a waiting open that it closed. A download's outcome changes
/// neither: the platform has said it, and its line in the action log is ticket 24's.
pub(crate) fn pane_news(
    event: &bt_platform::BlankBrowserEvent,
    pane: BrowserPaneId,
    agents: bool,
    endpoint: impl FnOnce() -> Option<String>,
) -> PaneNews {
    use bt_platform::BlankBrowserEvent as Event;
    match event {
        Event::EndpointTold => PaneNews {
            answer: Some(endpoint().map_or_else(
                || BrowserOpened::Failed {
                    detail: "the browser's endpoint went before it could be told".to_owned(),
                },
                |endpoint| BrowserOpened::Ready {
                    pane,
                    endpoint: Some(endpoint),
                },
            )),
            close: false,
        },
        Event::NoEndpoint(why) => PaneNews {
            answer: Some(BrowserOpened::Failed {
                detail: why.clone(),
            }),
            close: agents,
        },
        Event::ConnectionLost(_) => PaneNews {
            answer: Some(BrowserOpened::Closed),
            close: agents,
        },
        Event::Download(_) => PaneNews {
            answer: None,
            close: false,
        },
    }
}

/// **The action-log outcome of a download Folio's rule meant to cancel** (ticket 20's §7;
/// T-05-MCP-PANE-TOOLS): a file that landed, a download no browser context would cancel, or one
/// whose ending Folio's lost connection left unknown. A download cancelled as the rule says is
/// the rule holding, and writes no line.
pub(crate) const fn download_outcome(
    download: &bt_platform::BlankDownload,
) -> Option<bt_workbench::tool_face::action_log::DownloadOutcome> {
    use bt_platform::BlankDownload as Download;
    use bt_workbench::tool_face::action_log::DownloadOutcome as Outcome;
    match download {
        Download::Cancelled { .. } => None,
        Download::Landed { .. } => Some(Outcome::Landed),
        Download::NotCancelled { .. } => Some(Outcome::NotCancelled),
        Download::OutcomeUnknown { .. } => Some(Outcome::OutcomeUnknown),
    }
}

/// **Whether the browser pane on `leaf` stands**: its seat is not closing, and its pane is still in
/// its tab's tree or carried by a float (§7.14a). A pane closed this turn leaves both at once and
/// its seat closes on the window's next turn (`Runtime::advance_web_page`); between the two it is
/// gone to every verb.
pub(crate) fn stands<B: Backend>(
    window: &crate::WindowRuntime<B>,
    leaf: LeafId,
    web: &crate::webhost::WebSeat,
) -> bool {
    let in_its_tree = window
        .tabs
        .iter()
        .find(|tab| tab.id == leaf.tab)
        .is_some_and(|tab| tab.seats.preview_seats().contains(&leaf.seat));
    let floated = window.float.drawn().any(|float| {
        float
            .preview()
            .is_some_and(|preview| preview.page == Some(leaf))
    });
    !web.is_closing() && (in_its_tree || floated)
}

/// **Where the caller's own pane is**: the window, the tab's index in it and the seat whose pane
/// shows the caller's session with its committed child — found now, never stored (RS §4.7), so a
/// tab moved since is found where it is.
fn callers_pane_in<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    opener: &BrowserOpener,
) -> Option<(WindowId, usize, SeatId)> {
    windows
        .in_order()
        .filter(|(_, window)| window.leaving.is_none())
        .find_map(|(id, window)| {
            window.tabs.iter().enumerate().find_map(|(index, tab)| {
                tab.panes()
                    .find(|(_, pane)| {
                        pane.identity == opener.session
                            && matches!(pane.child, PaneChild::Committed(shown) if shown == opener.incarnation)
                    })
                    .map(|(seat, _)| (id, index, *seat))
            })
        })
}

/// **The window and leaf of browser pane `pane`**, a seat that is not closing.
pub(crate) fn browser_seat_in<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    pane: BrowserPaneId,
) -> Option<(WindowId, LeafId)> {
    windows.in_order().find_map(|(id, window)| {
        window
            .web
            .iter()
            .find(|(leaf, web)| web.browser_pane() == pane && stands(window, **leaf, web))
            .map(|(leaf, _)| (id, *leaf))
    })
}

/// **A `browser_open` its checks admitted**: its opener, its Blank's request and the caller's
/// pane it splits beside — or why it could not be readied (answered `browser_failed` later, as
/// a pane that would not come is).
#[derive(Debug)]
pub(crate) enum PreparedOpen {
    Ready {
        opener: BrowserOpener,
        request: bt_platform::EnvironmentRequest,
        place: (WindowId, usize, SeatId),
    },
    Failed(String),
}

/// **`browser_open`'s refusals, before any pane exists** (ticket 20; a named profile,
/// T-05-BROWSER-TOOLS), read off the windows, the profiles' folders and the person's profiles as
/// they stand, changing nothing: outside the platforms with agent browser panes, with no caller's
/// tab; a Blank also at the cap, under a policy that would defeat it, on a runtime older than the
/// floor; a named profile — `profile`, once the grant door admitted it, which never carries an
/// endpoint (Q34) — where the platform keeps no profiles. What it admits is opened by
/// [`FolioApp::open_prepared_agent_browser`].
///
/// # Errors
///
/// Why no pane is made.
pub(crate) fn prepare_agent_browser<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    platform: bt_platform::HostPlatform,
    folders: &browser_profiles::ProfileFolders,
    browser: &bt_persist::BrowserV1,
    caller: &ToolCaller,
    profile: Option<&bt_workbench::tool_face::browser_tools::NamedProfile>,
) -> Result<PreparedOpen, BrowserRefused> {
    if !crate::first_run::Capability::AgentBrowserPanes.on(platform) {
        return Err(BrowserRefused {
            refusal: CallRefusal::NotOnThisPlatform,
            detail: NOT_ON_THIS_PLATFORM.to_owned(),
        });
    }
    let opener = caller.opener();
    let Some(place) = callers_pane_in(windows, &opener) else {
        return Err(BrowserRefused {
            refusal: CallRefusal::NotInYourTab,
            detail: NO_CALLERS_TAB.to_owned(),
        });
    };
    let keeping = folders.profile_keeping();
    let named_id = profile.map(|profile| profile.resource.id().to_owned());
    let request = match folders
        .web_folder()
        .ok_or_else(|| "this machine names no folder a web engine could be given".to_owned())
        .and_then(|folder| match &named_id {
            None => browser_profiles::agent_blank_request(folder, keeping, &opener),
            Some(id) => browser_profiles::named_store_of(browser, id).and_then(|store| {
                browser_profiles::agent_named_request(id, folder, keeping, store, &opener)
            }),
        }) {
        Ok(request) => request,
        Err(detail) => return Ok(PreparedOpen::Failed(detail)),
    };
    if named_id.is_some() {
        // A named profile is no Blank: it counts toward no cap and asks no endpoint, so the
        // Blank's admission is not its; the platform must keep profiles at all.
        if !browser_profiles::profiles_open_here() {
            return Err(BrowserRefused {
                refusal: CallRefusal::NotOnThisPlatform,
                detail: NOT_ON_THIS_PLATFORM.to_owned(),
            });
        }
    } else if let Err(refused) = bt_platform::agent_blank_admitted(&request) {
        let refusal = match refused {
            bt_platform::AgentBlankRefusal::NotOnThisPlatform => CallRefusal::NotOnThisPlatform,
            bt_platform::AgentBlankRefusal::Cap(_) => CallRefusal::BlankCap,
            bt_platform::AgentBlankRefusal::Policy(_) => CallRefusal::PolicyRefuses,
            bt_platform::AgentBlankRefusal::RuntimeTooOld(_) => CallRefusal::RuntimeTooOld,
        };
        return Err(BrowserRefused {
            refusal,
            detail: refused.to_string(),
        });
    }
    Ok(PreparedOpen::Ready {
        opener,
        request,
        place,
    })
}

/// **`browser_list`**: every browser pane of the caller's tab, and the caller's own panes moved
/// to another; each its id, its profile's kind, and — on the caller's own alone — its endpoint
/// (ruling 10). `None` when the caller's pane is in no tab.
pub(crate) fn agent_browser_panes_in<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    caller: &ToolCaller,
) -> Option<Vec<BrowserPaneFacts>> {
    let opener = caller.opener();
    let (window, index, _) = callers_pane_in(windows, &opener)?;
    let tab = windows.in_order().find(|(id, _)| *id == window)?.1.tabs[index].id;
    Some(
        windows
            .in_order()
            .flat_map(|(_, window)| {
                window
                    .web
                    .iter()
                    .filter(|(leaf, web)| stands(window, **leaf, web))
            })
            .filter(|(leaf, web)| leaf.tab == tab || web.opener() == Some(&opener))
            // One past what `browser_list` answers, which says it was cut: no more collected.
            .take(bt_workbench::tool_face::BROWSER_LIST_LIMIT + 1)
            .map(|(_, web)| BrowserPaneFacts {
                pane: web.browser_pane(),
                profile: web.pane_profile().kind(),
                endpoint: web
                    .endpoint_for(&opener)
                    .map(bt_platform::DebuggingEndpoint::http_url),
            })
            .collect(),
    )
}

/// **Whether `caller` may close browser pane `pane`**: its own — opened by it — standing.
///
/// # Errors
///
/// `no_such_pane` for an id no standing pane has; `not_yours` for a person's pane, another
/// agent's, or one whose opener's run has ended.
pub(crate) fn may_close_agent_browser<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    caller: &ToolCaller,
    pane: BrowserPaneId,
) -> Result<(), CallRefusal> {
    let (window, leaf) = browser_seat_in(windows, pane).ok_or(CallRefusal::NoSuchPane)?;
    let opener = caller.opener();
    let theirs = windows
        .in_order()
        .find(|(id, _)| *id == window)
        .and_then(|(_, window)| window.web.get(&leaf))
        .is_some_and(|web| web.opener() == Some(&opener));
    if theirs {
        Ok(())
    } else {
        Err(CallRefusal::NotYours)
    }
}

impl<B: Backend> FolioApp<B> {
    /// The window and leaf of browser pane `pane` ([`browser_seat_in`]).
    pub(crate) fn browser_seat(&self, pane: BrowserPaneId) -> Option<(WindowId, LeafId)> {
        browser_seat_in(&self.windows, pane)
    }

    /// **`browser_open`** (ticket 20): an agent's Blank browser pane, split beside the caller's
    /// own pane in its own tab, without the focus — its checks ([`prepare_agent_browser`]), then
    /// the open ([`Self::open_prepared_agent_browser`]). Admitted, its answer waits for the
    /// browser and is queued ([`AgentBrowsers::take_answers`]).
    ///
    /// # Errors
    ///
    /// Why no pane is made.
    #[cfg(test)]
    pub(crate) fn open_agent_browser(
        &mut self,
        caller: &ToolCaller,
        operation: OperationId,
        profile: Option<&bt_workbench::tool_face::browser_tools::NamedProfile>,
    ) -> Result<(), BrowserRefused> {
        let Some(app) = self.app.as_ref() else {
            return Err(BrowserRefused {
                refusal: CallRefusal::NotInYourTab,
                detail: NO_CALLERS_TAB.to_owned(),
            });
        };
        let prepared = prepare_agent_browser(
            &self.windows,
            self.platform,
            &app.profile_folders,
            &app.settings_store.loaded().browser,
            caller,
            profile,
        )?;
        self.open_prepared_agent_browser(operation, prepared);
        Ok(())
    }

    /// **Open what [`prepare_agent_browser`] admitted** — after the tool face has answered, on the
    /// same turn (the tool face's host reads the windows; this changes them): the pane's id minted
    /// by the session registry, the caller's pane split and the Blank seated. A failure past the
    /// checks is the open's answer, `browser_failed`, its pane closed.
    pub(crate) fn open_prepared_agent_browser(
        &mut self,
        operation: OperationId,
        prepared: PreparedOpen,
    ) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let (opener, request, place) = match prepared {
            PreparedOpen::Failed(detail) => {
                app.agent_browsers
                    .answers
                    .push((operation, BrowserOpened::Failed { detail }));
                return;
            }
            PreparedOpen::Ready {
                opener,
                request,
                place,
            } => (opener, request, place),
        };
        let pane = match app
            .session_registry
            .mint_browser_pane(bt_platform::attention_pipe::unguessable_bits())
        {
            Ok(pane) => pane,
            Err(_) => {
                app.agent_browsers.answers.push((
                    operation,
                    BrowserOpened::Failed {
                        detail: "a fresh browser pane id was already issued".to_owned(),
                    },
                ));
                return;
            }
        };
        if let Err(refused) =
            self.open_admitted_agent_browser(operation, opener, request, place, pane)
            && let Some(app) = self.app.as_mut()
        {
            app.agent_browsers.answers.push((
                operation,
                BrowserOpened::Failed {
                    detail: refused.detail,
                },
            ));
        }
    }

    /// **The admitted open**: the pane split beside the caller's and seated on `request`, its
    /// answer waiting for the browser. **The wait is registered first** (Codex's review of ticket
    /// 20, P2): the seat applies what its engine said on the way in, and an engine refused where it
    /// stands is a fault on that road — answered, and its pane closed, only if the open already
    /// waits on it. A seat that never came is unwound: the wait taken back, the open answered why.
    fn open_admitted_agent_browser(
        &mut self,
        operation: OperationId,
        opener: bt_workbench::session::BrowserOpener,
        request: bt_platform::EnvironmentRequest,
        (window, index, beside): (WindowId, usize, SeatId),
        pane: BrowserPaneId,
    ) -> Result<(), BrowserRefused> {
        let Some(mut runtime) = self.runtime(window) else {
            return Err(BrowserRefused {
                refusal: CallRefusal::NotInYourTab,
                detail: NO_CALLERS_TAB.to_owned(),
            });
        };
        runtime.app.agent_browsers.wait(operation, pane);
        let opened =
            runtime
                .split_for_an_agent_browser(index, beside)
                .and_then(|leaf| match leaf {
                    Some(leaf) => runtime
                        .open_an_agent_browser_on(leaf, index, pane, opener, request)
                        .map(|opened| opened.map_err(|why| (Some(leaf), why))),
                    None => Ok(Err((
                        None,
                        "the caller's pane could not be split".to_owned(),
                    ))),
                });
        match opened {
            Ok(Ok(())) => {}
            Ok(Err((leaf, detail))) => {
                runtime
                    .app
                    .agent_browsers
                    .unwind(operation, BrowserOpened::Failed { detail });
                if let Some(leaf) = leaf
                    && let Err(error) = runtime.close_an_agent_browser(leaf)
                {
                    crate::diagnostics::stderr_line(format!("BT_WEB {error:#}"));
                }
            }
            Err(error) => {
                crate::diagnostics::stderr_line(format!("BT_WEB {error:#}"));
                runtime.app.agent_browsers.unwind(
                    operation,
                    BrowserOpened::Failed {
                        detail: format!("{error:#}"),
                    },
                );
            }
        }
        Ok(())
    }

    /// **An open withdrawn before it was answered** (its caller cancelled, or its connection
    /// went): the pane it made is closed, so no endpoint is left that nobody will be told.
    pub(crate) fn withdraw_agent_browser_open(&mut self, operation: OperationId) {
        let Some(pane) = self
            .app
            .as_mut()
            .and_then(|app| app.agent_browsers.withdraw(operation))
        else {
            return;
        };
        self.close_browser_pane(pane);
    }

    /// **`browser_list`** ([`agent_browser_panes_in`]), over this application's windows.
    #[cfg(test)]
    pub(crate) fn agent_browser_panes(&self, caller: &ToolCaller) -> Option<Vec<BrowserPaneFacts>> {
        agent_browser_panes_in(&self.windows, caller)
    }

    /// **`browser_close`**: the caller's own pane closed, by the road a person's close takes, its
    /// whole browser with it ([`may_close_agent_browser`], then [`Self::close_browser_pane`]).
    ///
    /// # Errors
    ///
    /// As [`may_close_agent_browser`].
    #[cfg(test)]
    pub(crate) fn close_agent_browser(
        &mut self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<(), CallRefusal> {
        may_close_agent_browser(&self.windows, caller, pane)?;
        self.close_browser_pane(pane);
        Ok(())
    }

    /// Close browser pane `pane`, wherever it is.
    pub(crate) fn close_browser_pane(&mut self, pane: BrowserPaneId) {
        let Some((window, leaf)) = self.browser_seat(pane) else {
            return;
        };
        if let Some(mut runtime) = self.runtime(window)
            && let Err(error) = runtime.close_an_agent_browser(leaf)
        {
            crate::diagnostics::stderr_line(format!("BT_WEB {error:#}"));
        }
    }

    /// **Once a turn, against the session registry the turn's events moved** (ticket 20): a pane
    /// whose opener no longer stands — its run ended, its child was replaced, its session ended —
    /// is let go of (`Runtime::release_an_agent_browser`): the pane stays, its endpoint goes; an
    /// open whose pane is gone, or was let go of, is answered `browser_closed`; and an open whose
    /// pane stands with no opener — the person moved it to another profile while it started — is
    /// answered why ([`MOVED_BEFORE_READY`]), its pane, the person's now, left open.
    pub(crate) fn settle_agent_browsers(&mut self) -> anyhow::Result<()> {
        let released = self.settle_agent_browser_answers();
        for (window, leaf, _) in released {
            if let Some(mut runtime) = self.runtime(window) {
                runtime.release_an_agent_browser(leaf)?;
            }
        }
        Ok(())
    }

    /// **The answers of [`Self::settle_agent_browsers`], nothing let go of**: an open — waiting,
    /// or answered `Ready` and not yet taken — whose pane is gone or whose opener no longer stands
    /// is answered `browser_closed`; one whose pane the person moved, why. Asked again just before
    /// the tools take the answers (`FolioApp::serve_tools_turn`), so a `Ready` never outlives its
    /// pane between two turns. Answers the panes whose opener no longer stands, to be let go of.
    pub(crate) fn settle_agent_browser_answers(
        &mut self,
    ) -> Vec<(WindowId, LeafId, BrowserPaneId)> {
        let Some(app) = self.app.as_ref() else {
            return Vec::new();
        };
        let mut live: Vec<BrowserPaneId> = Vec::new();
        let mut moved: Vec<BrowserPaneId> = Vec::new();
        let mut released: Vec<(WindowId, LeafId, BrowserPaneId)> = Vec::new();
        for (id, window) in self.windows.in_order() {
            for (leaf, web) in &window.web {
                if !stands(window, *leaf, web) {
                    continue;
                }
                live.push(web.browser_pane());
                if web.opener().is_none() {
                    moved.push(web.browser_pane());
                }
                if web
                    .opener()
                    .is_some_and(|opener| !app.session_registry.opener_stands(opener))
                {
                    released.push((id, *leaf, web.browser_pane()));
                }
            }
        }
        if let Some(app) = self.app.as_mut() {
            let gone: Vec<BrowserPaneId> = app
                .agent_browsers
                .waiting
                .iter()
                .map(|(_, pane)| *pane)
                .chain(app.agent_browsers.ready_panes())
                .filter(|pane| !live.contains(pane))
                .chain(released.iter().map(|(_, _, pane)| *pane))
                .collect();
            for pane in gone {
                app.agent_browsers.answer(pane, BrowserOpened::Closed);
            }
            for pane in moved {
                app.agent_browsers.answer(
                    pane,
                    BrowserOpened::Failed {
                        detail: MOVED_BEFORE_READY.to_owned(),
                    },
                );
            }
        }
        released
    }
}

#[cfg(test)]
#[path = "agent_browsers_tests.rs"]
pub(crate) mod tests;
