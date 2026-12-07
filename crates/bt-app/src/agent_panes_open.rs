//! **`pane_open` and `pane_focus` in the product** (MC1; 0.5.0 T-05-MCP-PANE-TOOLS;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §4).
//!
//! The face admits; the host ([`crate::tool_host::ProductHost`]) only reads the windows and queues
//! what was admitted ([`PaneOrder`]); here, once the face has answered and on the same turn, the
//! application carries each order out:
//!
//! - **an open**: a shell or an agent split beside the caller's pane (or the tab's focused pane
//!   when the caller is in another tab), in its tab whether or not that tab is in front, **with no
//!   focus moved, no window raised and nothing typed** — the profile's own launch only
//!   (`Runtime::split_for_an_agents_shell`). A preview is the same split's preview seat with the
//!   file put on it by the drop's door (`Runtime::open_a_preview_for_an_agent`), not the person's
//!   open in the tab's activity. Its answer, the new pane's session or preview id, goes back to the
//!   face as `pane_opened` on the next serve.
//! - **a focus**, after its card's Allow: the road a click on the pane's system notification takes
//!   (`Runtime::focus_for_an_agent`) — the window restored and brought forward, the tab selected,
//!   the seat focused.

use std::path::{Path, PathBuf};

use bt_workbench::tool_face::{
    CallRefusal, LaunchKind, OperationId, PaneFocused, PaneLaunch, PaneOpened, PaneRef,
    ResolvedLaunch, TabRef,
};

use crate::runtime::AgentPreview;
use crate::tool_host::PaneOrder;
use crate::window_seam::Backend;
use crate::{FolioApp, LeafSeed, profiles};

/// **Whether `launch` names what this machine can open**, asked before the face answers: a
/// profile this table holds, of the kind asked (an agent's profile for `agent`, any other for
/// `shell`; `agent` names one), and a folder that is absolute.
///
/// # Errors
///
/// [`CallRefusal::NoSuchProfile`], or [`CallRefusal::InvalidArguments`] for a folder or file that
/// is not absolute.
pub(crate) fn admit_launch(launch: &PaneLaunch) -> Result<(), CallRefusal> {
    for place in [&launch.folder, &launch.path].into_iter().flatten() {
        if !Path::new(place).is_absolute() {
            return Err(CallRefusal::InvalidArguments);
        }
    }
    match (launch.kind, launch.profile.as_deref()) {
        (LaunchKind::Agent, None) => Err(CallRefusal::NoSuchProfile),
        (LaunchKind::Shell | LaunchKind::Agent, Some(profile))
            if profiles::position_of(profile).is_none()
                || profiles::is_agent_id(profile) != (launch.kind == LaunchKind::Agent) =>
        {
            Err(CallRefusal::NoSuchProfile)
        }
        _ => Ok(()),
    }
}

impl<B: Backend> FolioApp<B> {
    /// **What the pane verbs admitted during the face's call, carried out**, in the order the face
    /// asked them. A withdrawal of an open still queued here takes it back unopened.
    pub(crate) fn carry_pane_orders(&mut self) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let mut orders = std::mem::take(&mut app.host_roads.pane_orders);
        let withdrawn: Vec<OperationId> = orders
            .iter()
            .filter_map(|order| match order {
                PaneOrder::WithdrawOpen(operation) => Some(*operation),
                _ => None,
            })
            .collect();
        orders.retain(|order| {
            !matches!(order, PaneOrder::Open { operation, .. } if withdrawn.contains(operation))
        });
        for order in orders {
            match order {
                PaneOrder::Open {
                    operation,
                    launch,
                    tab,
                    beside,
                } => {
                    // `None`: a page, answered once its file was asked of the disk and it landed.
                    if let Some(opened) = self.open_an_agents_pane(operation, &launch, tab, beside)
                        && let Some(app) = self.app.as_mut()
                    {
                        app.host_roads.pane_answers.push((operation, opened));
                    }
                }
                // Answered already, or taken back above: nothing waits for it.
                PaneOrder::WithdrawOpen(_) => {}
                PaneOrder::Focus(operation, pane) => {
                    let focused = self.focus_for_an_agent(pane);
                    if let Some(app) = self.app.as_mut() {
                        app.host_roads.focus_answers.push((operation, focused));
                    }
                }
            }
        }
    }

    /// **Approved panes that went before their shell landed, answered** — the tab or the pane
    /// closed while it was being born, so no landing will answer it.
    pub(crate) fn settle_agent_births(&mut self) {
        let Some(app) = self.app.as_ref() else {
            return;
        };
        let gone: Vec<bt_workbench::session::SessionId> = app
            .tool_desk
            .births
            .keys()
            .copied()
            .filter(|session| {
                !self.windows.in_order().any(|(_, window)| {
                    window
                        .tabs
                        .iter()
                        .any(|tab| tab.sessions.values().any(|pane| pane.identity == *session))
                })
            })
            .collect();
        let Some(app) = self.app.as_mut() else {
            return;
        };
        for session in gone {
            if let Some(waiting) = app.tool_desk.births.remove(&session) {
                app.host_roads.pane_answers.push((
                    waiting.operation,
                    PaneOpened::Failed {
                        detail: "The pane closed before its shell started.".to_owned(),
                    },
                ));
            }
        }
    }

    /// **The window, tab index and seat of `tab`'s pane to stand beside**: the caller's own when
    /// it stands in that tab, else the tab's focused pane.
    fn place_beside(
        &self,
        tab: TabRef,
        beside: Option<bt_workbench::session::SessionId>,
    ) -> Option<(winit::window::WindowId, usize, bt_layout::SeatId)> {
        self.windows.in_order().find_map(|(id, window)| {
            let index = window.tabs.iter().position(|held| held.id.0 == tab.0)?;
            let held = &window.tabs[index];
            let seat = beside
                .and_then(|session| {
                    held.sessions
                        .iter()
                        .find(|(_, pane)| pane.identity == session)
                        .map(|(seat, _)| *seat)
                })
                .unwrap_or(held.focused_leaf);
            Some((id, index, seat))
        })
    }

    /// **Open `launch` in `tab`**, unfocused: its new pane, or why there is none — `None` for a
    /// page, whose open is answered once its file was asked of the disk on a worker and it landed
    /// ([`Self::agents_page_resolved`]).
    fn open_an_agents_pane(
        &mut self,
        operation: OperationId,
        launch: &PaneLaunch,
        tab: TabRef,
        beside: Option<bt_workbench::session::SessionId>,
    ) -> Option<PaneOpened> {
        let failed = |detail: &str| {
            Some(PaneOpened::Failed {
                detail: detail.to_owned(),
            })
        };
        let Some((window, index, seat)) = self.place_beside(tab, beside) else {
            return failed("The tab closed before the pane was opened.");
        };
        // A page's file is asked on a worker of the bounded resolver lane: its place is taken
        // before any seat is made, and a full lane opens nothing (Codex's part-2 r2 review, P2-5).
        let page_place = match launch.path.as_deref().map(Path::new) {
            Some(path)
                if launch.kind == LaunchKind::Preview
                    && crate::preview_open_lane(path) == crate::PreviewOpenLane::Page =>
            {
                let Some(place) = self.app.as_ref().and_then(|app| app.tool_desk.page_place())
                else {
                    return Some(PaneOpened::Busy {
                        detail: "Folio is busy; the pane was not opened.".to_owned(),
                    });
                };
                Some(place)
            }
            _ => None,
        };
        let Some(mut runtime) = self.runtime(window) else {
            return failed("The tab's window is closing.");
        };
        if launch.kind == LaunchKind::Preview {
            // The face admits a preview only with its `path`.
            let Some(path) = launch.path.as_deref().map(PathBuf::from) else {
                return failed("A preview pane needs a file.");
            };
            let made = runtime.open_a_preview_for_an_agent(index, seat, path.clone());
            return match made {
                Ok(Some(AgentPreview::Landed(leaf))) => match self.pane_at(window, leaf) {
                    Some(pane) => Some(PaneOpened::Ready { pane, tab }),
                    None => failed("The pane closed as it was opened."),
                },
                Ok(Some(AgentPreview::PageToAsk { leaf, preview })) => {
                    let page = crate::tool_desk::PendingPage {
                        operation,
                        window,
                        leaf,
                        preview,
                        tab,
                        path,
                    };
                    let asked = match (self.app.as_mut(), page_place) {
                        (Some(app), Some(place)) => app.tool_desk.ask_for_page(page, place),
                        _ => Err(std::io::Error::other("no place in the resolver lane")),
                    };
                    match asked {
                        Ok(()) => None,
                        // **Nothing was asked, so nothing stays** (Codex's part-2 r3 review,
                        // P2-3): the seat made for the page is taken back, and the open is
                        // refused as the scheduling matter it is.
                        Err(error) => {
                            crate::diagnostics::stderr_line(format!(
                                "BT_TOOLS pane_open the page's worker did not start: {error}"
                            ));
                            if let Some(mut runtime) = self.runtime(window)
                                && let Err(error) = runtime.close_an_agent_browser(leaf)
                            {
                                crate::diagnostics::stderr_line(format!(
                                    "BT_TOOLS pane_open the page's seat stayed: {error:#}"
                                ));
                            }
                            Some(PaneOpened::Busy {
                                detail: format!(
                                    "Folio could not start the worker that reads the page ({error}); nothing was opened."
                                ),
                            })
                        }
                    }
                }
                Ok(None) => failed("The tab has no room for another pane."),
                Err(error) => {
                    crate::diagnostics::stderr_line(format!("BT_TOOLS pane_open {error:#}"));
                    failed("The pane could not be opened.")
                }
            };
        }
        let seed = runtime.agent_pane_seed(index, seat, launch);
        // An open into another tab starts only the birth its card showed: the tab resolving to
        // another profile or folder meanwhile, the profile's own starting place moved, a fallback
        // taken — or a birth not decidable now — opens nothing.
        if let Some(frozen) = launch.resolved.as_ref() {
            match runtime.agent_birth_as_decided(&seed) {
                Err(crate::BirthUndecided::Waiting) => {
                    return failed(
                        "Folio is still reading this computer's programs; nothing was opened.",
                    );
                }
                Err(crate::BirthUndecided::NothingStarts) => {
                    return failed(
                        "No shell this pane could start is on this computer; nothing was opened.",
                    );
                }
                Ok(now) if now != *frozen => {
                    return failed("The tab changed while the card waited; nothing was opened.");
                }
                Ok(_) => {}
            }
        }
        // **An open its card froze is born as the card showed or not at all** (Codex's part-2 r3
        // review, P1): no stand-in folder or shell, and answered when its shell lands.
        let approved = launch.resolved.is_some();
        let construction = if approved {
            crate::Construction::AsApproved
        } else {
            crate::Construction::New
        };
        match runtime.split_for_an_agents_shell(index, seat, seed, construction) {
            Ok(Some(session)) if approved => {
                if let Some(app) = self.app.as_mut() {
                    app.tool_desk
                        .births
                        .insert(session, crate::tool_desk::PendingBirth { operation, tab });
                }
                None
            }
            Ok(Some(session)) => Some(PaneOpened::Ready {
                pane: PaneRef::Terminal(session),
                tab,
            }),
            Ok(None) => failed("The tab has no room for another pane."),
            Err(error) => {
                crate::diagnostics::stderr_line(format!("BT_TOOLS pane_open {error:#}"));
                failed("The pane could not be started.")
            }
        }
    }

    /// **The pane on `leaf` of `window`, as the tools name it** ([`crate::tool_host::seat_pane`]).
    fn pane_at(&self, window: winit::window::WindowId, leaf: crate::LeafId) -> Option<PaneRef> {
        let (_, held) = self.windows.in_order().find(|(id, _)| *id == window)?;
        let tab = held.tabs.iter().find(|tab| tab.id == leaf.tab)?;
        crate::tool_host::seat_pane(held, tab, leaf.seat)
    }

    /// **An agent's page, its file asked of the disk under `ticket`**: landed on the seat its open
    /// made while that seat stands as it was made, and the open answered with the pane as the
    /// tools name it — or why there is no page there. A ticket no page waits under is let go.
    pub(crate) fn agents_page_resolved(
        &mut self,
        ticket: u64,
        canonical: std::io::Result<std::path::PathBuf>,
    ) {
        let Some(page) = self
            .app
            .as_mut()
            .and_then(|app| app.tool_desk.pages.remove(&ticket))
        else {
            return;
        };
        let landed = match self.runtime(page.window) {
            Some(mut runtime) => {
                runtime.land_an_agents_page(page.leaf, page.preview, page.path, canonical)
            }
            None => Ok(false),
        };
        let opened = match landed {
            Ok(true) => match self.pane_at(page.window, page.leaf) {
                Some(pane) => PaneOpened::Ready {
                    pane,
                    tab: page.tab,
                },
                None => PaneOpened::Failed {
                    detail: "The pane closed as its page was opened.".to_owned(),
                },
            },
            Ok(false) => PaneOpened::Failed {
                detail: "The pane changed before its page was opened.".to_owned(),
            },
            Err(error) => {
                crate::diagnostics::stderr_line(format!("BT_TOOLS pane_open {error:#}"));
                PaneOpened::Failed {
                    detail: "The page could not be opened.".to_owned(),
                }
            }
        };
        if let Some(app) = self.app.as_mut() {
            app.host_roads.pane_answers.push((page.operation, opened));
        }
    }

    /// **Bring `pane` forward** — its window, its tab, its seat, whatever kind of pane it is — by
    /// the road a click on its notification takes; answered after the move, from where the focus
    /// is then.
    pub(crate) fn focus_for_an_agent(&mut self, pane: PaneRef) -> PaneFocused {
        let found = self.windows.in_order().find_map(|(id, window)| {
            window.tabs.iter().find_map(|tab| {
                let seat = match pane {
                    PaneRef::Terminal(session) => tab
                        .sessions
                        .iter()
                        .find(|(_, held)| held.identity == session)
                        .map(|(seat, _)| *seat),
                    PaneRef::Browser(browser) => window
                        .web
                        .iter()
                        .find(|(leaf, web)| leaf.tab == tab.id && web.browser_pane() == browser)
                        .map(|(leaf, _)| leaf.seat),
                    PaneRef::Preview(preview) => {
                        tab.seats.preview_seats().into_iter().find(|seat| {
                            tab.preview_panes
                                .get(crate::PreviewSurface::Seat(tab.leaf_here(*seat)))
                                .is_some_and(|held| held.tool_id.get() == preview)
                        })
                    }
                }?;
                Some((id, tab.id, seat))
            })
        });
        let failed = |detail: &str| PaneFocused::Failed {
            detail: detail.to_owned(),
        };
        let Some((window, tab, seat)) = found else {
            return failed("The pane closed before it was brought forward.");
        };
        let Some(mut runtime) = self.runtime(window) else {
            return failed("The pane's window is closing.");
        };
        match runtime.focus_for_an_agent(tab, seat) {
            Ok(true) => PaneFocused::Focused(pane),
            Ok(false) => failed("The pane could not take the focus."),
            Err(error) => {
                crate::diagnostics::stderr_line(format!("BT_TOOLS pane_focus {error:#}"));
                failed("The pane could not be brought forward.")
            }
        }
    }
}

/// **The seed of `launch` beside `seat` of `tab`** — what that pane runs and where it stands, read
/// through its session's façade, and the default profile ([`agent_pane_seed`]). One reading for
/// the card ([`crate::tool_host::ProductHost`]'s `launch_defaults`) and the open.
pub(crate) fn seed_beside(
    tab: &crate::TabState,
    seat: bt_layout::SeatId,
    registry: &crate::SessionRegistry,
    default_profile: &str,
    launch: &PaneLaunch,
) -> LeafSeed {
    let beside = tab.sessions.get(&seat);
    let profile = beside.map_or_else(
        || profiles::fallback_profile_id().to_owned(),
        |pane| pane.own_profile(registry).to_owned(),
    );
    let place = beside.and_then(|pane| pane.session.seed_place_for_a_new_shell());
    agent_pane_seed(launch, &profile, place, default_profile)
}

/// **What a seed starts, as its card shows it** — the birth as decided now
/// ([`crate::birth_as_decided`]); while that waits for the program walk, the profile the seed
/// names put down by its own starting rule, and the walk is asked for its rows so the Allow can
/// decide it. The open compares [`crate::birth_as_decided`] with this, so a birth still undecided
/// at the Allow opens nothing.
pub(crate) fn card_launch(
    seed: &LeafSeed,
    stored_default: &str,
    programs: &profiles::ProfilePrograms,
) -> ResolvedLaunch {
    let environment = &bt_pty::SystemShellEnvironment;
    crate::birth_as_decided(seed, stored_default, programs, environment).unwrap_or_else(|_| {
        crate::ask_the_walk_for_a_birth(seed, stored_default, programs);
        let place = profiles::spawn_place(
            profiles::index_of_id(&seed.profile),
            seed.cwd.clone(),
            environment,
        )
        .place;
        crate::launch_put_down(seed.profile.clone(), &place)
    })
}

/// The folder a launch names, as a seed's place.
pub(crate) fn named_folder(launch: &PaneLaunch) -> Option<profiles::SeedPlace> {
    launch
        .folder
        .as_ref()
        .map(|folder| profiles::SeedPlace::Named(PathBuf::from(folder)))
}

/// **The seed of an agent's pane**: the profile named, else (for a shell) the one beside it when
/// that is not an agent's, else the default; the folder named, else where the pane beside stands.
/// Nothing for its prompt — nothing is typed.
pub(crate) fn agent_pane_seed(
    launch: &PaneLaunch,
    beside_profile: &str,
    beside_place: Option<profiles::SeedPlace>,
    default_profile: &str,
) -> LeafSeed {
    let profile = launch.profile.clone().unwrap_or_else(|| {
        if profiles::is_agent_id(beside_profile) {
            default_profile.to_owned()
        } else {
            beside_profile.to_owned()
        }
    });
    let mut seed = crate::SplitSeed::Inherit.applied(&profile, beside_place.as_ref());
    if let Some(place) = named_folder(launch) {
        seed.cwd = Some(place);
    }
    seed
}
