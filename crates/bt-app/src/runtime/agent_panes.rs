//! `agent_panes` — **an agent's Blank browser panes in this window** (0.5.0
//! T-05-AGENT-BLANK-ENDPOINT, ticket 20): split beside the caller's own pane in its own tab, seated
//! without taking the focus, closed by the road a person's close takes, and let go of when their
//! opener's run ends. The application's side — the caller found from its credential, the admission,
//! the answers the tools wait for — is [`crate::agent_browsers`].

use crate::window_seam::prelude::*;
use crate::{LeafId, PreviewSurface, Runtime, browser_profiles, webhost};
use anyhow::Result;
use bt_layout::{Axis, SeatId};

impl<B: Backend> Runtime<'_, B> {
    /// **A new preview pane beside the caller's pane `beside`, in tab `index`**, for an agent's
    /// browser — the split a page's own new window takes (`Self::open_web_page_beside`), in the
    /// direction a split with no direction of its own takes, on the caller's tab whether or not it
    /// is the one in front. **No focus moves**: the pane holding the keyboard keeps it. `None` when
    /// the tab's tree does not hold `beside`.
    pub(crate) fn split_for_an_agent_browser(
        &mut self,
        index: usize,
        beside: SeatId,
    ) -> Result<Option<LeafId>> {
        let metrics = self.seat_metrics();
        let dir = self.split_axis_in(index, beside);
        let tab = &mut self.window.tabs[index];
        let Some(arriving) = tab.seats.split_preview(&metrics, beside, dir) else {
            return Ok(None);
        };
        let leaf = LeafId {
            tab: tab.id,
            seat: arriving,
        };
        // The tab on the glass is solved again now; one behind it is solved when it comes forward
        // (`Self::activate_tab`), as every tab is.
        if index == self.window.active_tab {
            self.settle_seat_set_change()?;
        }
        Ok(Some(leaf))
    }

    /// **A preview pane opened on `path` by an agent's `pane_open`**, beside `beside` in tab
    /// `index` (T-05-MCP-PANE-TOOLS, ruling 2026-12-05): the agent browser's split
    /// ([`Self::split_for_an_agent_browser`]), then the file by the lane its name takes — a
    /// picture or a video by the picture lane, a document by the document lane past its page fork
    /// ([`Self::land_document_by`]). **A page is not landed here**: its file is asked of the disk on
    /// a worker first (Codex's part-2 review, P2-5), and lands through [`Self::land_an_agents_page`].
    /// **No focus moves**, and the open is not the person's, so the tab's activity is left as it
    /// was. The new seat wears its preview id from the start. `None` when the tree has no room or
    /// holds no `beside`.
    pub(crate) fn open_a_preview_for_an_agent(
        &mut self,
        index: usize,
        beside: SeatId,
        path: std::path::PathBuf,
    ) -> Result<Option<AgentPreview>> {
        let Some(leaf) = self.split_for_an_agent_browser(index, beside)? else {
            return Ok(None);
        };
        let surface = PreviewSurface::Seat(leaf);
        let preview = self.window.tabs[index]
            .preview_panes
            .entry(surface)
            .tool_id
            .get();
        let by = super::preview::OpenedBy::Agent;
        match crate::preview_open_lane(&path) {
            crate::PreviewOpenLane::Page => {
                return Ok(Some(AgentPreview::PageToAsk { leaf, preview }));
            }
            crate::PreviewOpenLane::Picture | crate::PreviewOpenLane::Video => {
                self.open_preview_image_by(surface, path, by)?;
            }
            crate::PreviewOpenLane::Document => {
                let name = crate::files_row_display_name(&path);
                self.land_document_by(
                    surface,
                    crate::preview::PreviewSource::file(path),
                    name,
                    by,
                )?;
            }
        }
        Ok(Some(AgentPreview::Landed(leaf)))
    }

    /// **An agent's page, its file asked of the disk**, landed on the preview seat `leaf` the
    /// open made — only while that seat still stands as it was made: its preview id `preview`,
    /// nothing landed on it meanwhile (no page, no document, no picture). Answers whether it
    /// landed; a seat that changed or went is left as it is.
    pub(crate) fn land_an_agents_page(
        &mut self,
        leaf: LeafId,
        preview: bt_workbench::session::PreviewPaneId,
        path: std::path::PathBuf,
        canonical: std::io::Result<std::path::PathBuf>,
    ) -> Result<bool> {
        let surface = PreviewSurface::Seat(leaf);
        let stands = self
            .window
            .tabs
            .iter()
            .find(|tab| tab.id == leaf.tab)
            .is_some_and(|tab| {
                tab.seats.preview_seats().contains(&leaf.seat)
                    && tab.preview_panes.get(surface).is_some_and(|pane| {
                        pane.tool_id.get() == preview && pane.is_empty_for_an_agent()
                    })
            })
            && !self.window.web.contains_key(&leaf);
        if !stands {
            return Ok(false);
        }
        self.land_preview_web_file_by(surface, path, canonical, super::preview::OpenedBy::Agent)?;
        Ok(true)
    }

    /// **The axis a direction-less split of `seat` in tab `index` takes** —
    /// [`Self::settings_split_axis`]'s answer, measured on that tab's own last solve.
    fn split_axis_in(&self, index: usize, seat: SeatId) -> Axis {
        let tab = &self.window.tabs[index];
        let scale = self.window.renderer.scale_factor() as f32;
        let measured = crate::seats::pane_body_viewport(&tab.seats, &tab.seat_layout, seat, scale)
            .map_or(Axis::Row, |body| {
                crate::auto_split_axis(body.width, body.height)
            });
        crate::split_axis(self.app.settings_store.loaded().split_direction, measured)
    }

    /// **The agent's browser seat on `leaf`, without the focus** — the bookkeeping tail every
    /// page's seat takes (`Self::seat_a_web_page`) and nothing after it: no `focus_seat`, so the
    /// pane the person is typing in keeps the keyboard. `index` is the leaf's tab.
    pub(crate) fn seat_an_agent_browser(
        &mut self,
        leaf: LeafId,
        index: usize,
        web: webhost::WebSeat,
        engine_said: Vec<webhost::WebOutcome>,
    ) -> Result<()> {
        self.seat_a_web_page(leaf, index, web, engine_said)
    }

    /// **Open an agent's browser on `leaf`**: the seat ([`webhost::WebSeat::open_for_agent`]) on
    /// `request` — the agent's Blank, the one request that carries an endpoint
    /// ([`browser_profiles::agent_blank_request`]) — at the window's scale and scheme. What refuses
    /// it is answered as the sentence the reply says; the pane is the caller's to close.
    pub(crate) fn open_an_agent_browser_on(
        &mut self,
        leaf: LeafId,
        index: usize,
        pane: bt_workbench::session::BrowserPaneId,
        opener: bt_workbench::session::BrowserOpener,
        request: bt_platform::EnvironmentRequest,
    ) -> Result<Result<(), String>> {
        let address = match self.window.window.page_address(bt_platform::PageVisual {
            tab: leaf.tab.0,
            seat: leaf.seat.0,
        }) {
            Ok(address) => address,
            Err(why) => return Ok(Err(why)),
        };
        let proxy = self.app.event_proxy.clone();
        let opened = webhost::WebSeat::open_for_agent(
            address,
            pane,
            opener,
            request,
            (
                self.window.renderer.scale_factor(),
                self.web_color_scheme_in_force(),
            ),
            Box::new(move || {
                let _ = proxy.send_event(crate::AppEvent::WebPageSpoke);
            }),
        );
        match opened {
            Ok((web, engine_said)) => {
                self.seat_an_agent_browser(leaf, index, web, engine_said)?;
                Ok(Ok(()))
            }
            Err(why) => Ok(Err(why)),
        }
    }

    /// **Close the pane `leaf`, an agent's browser** — by the road a person's close of a pane
    /// takes on the tab in front (`Self::close_pane`), on a tab behind it by its tree alone, and
    /// carried by a float by that float's close (`Self::dismiss_float`): the pane holds no buffer to
    /// be asked about, and its seat, with no pane left, is closed with its whole browser on the
    /// window's next turn (`Self::advance_web_page`).
    pub(crate) fn close_an_agent_browser(&mut self, leaf: LeafId) -> Result<()> {
        if let Some(float) = self.float_holding_the_page(leaf) {
            return self.dismiss_float(float).map(|_| ());
        }
        let Some(index) = self.window.tabs.iter().position(|tab| tab.id == leaf.tab) else {
            return Ok(());
        };
        // A pane already out of its tree has nothing left to close: its seat is closing.
        if !self.window.tabs[index]
            .seats
            .preview_seats()
            .contains(&leaf.seat)
        {
            return Ok(());
        }
        if index == self.window.active_tab {
            return self.close_pane(leaf.seat);
        }
        if crate::runtime::tabs::closing_this_pane_closes_the_tab(
            self.window.tabs[index].seats.pane_count(),
        ) {
            return self.close_tab(index);
        }
        let metrics = self.seat_metrics();
        if self.window.tabs[index]
            .seats
            .close_seat(&metrics, leaf.seat)
        {
            self.leave_preview_buffer_in(index, PreviewSurface::Seat(leaf));
        }
        Ok(())
    }

    /// **What a Blank browser said, for the pane on `leaf`** (ticket 20): the open waiting on the
    /// pane answered, and an agent's pane closed, by [`crate::agent_browsers::pane_news`]'s rule.
    /// The endpoint is read here, through the seat's one reader, for the pane's own opener.
    pub(crate) fn agent_browser_heard(
        &mut self,
        leaf: LeafId,
        event: &bt_platform::BlankBrowserEvent,
    ) -> Result<()> {
        let Some(web) = self.window.web.get(&leaf) else {
            return Ok(());
        };
        let pane = web.browser_pane();
        // A download the rule did not cancel is a line in the action log, under the pane's
        // opener (a person's Blank has none, and its downloads are the person's).
        if let bt_platform::BlankBrowserEvent::Download(download) = event
            && let Some(opener) = web.opener().copied()
            && let Some(outcome) = crate::agent_browsers::download_outcome(download)
            && let Some(endpoint) = self.app.tool_desk.endpoint.clone()
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            let line = self.app.tool_desk.face.download_line(
                &self.app.session_registry,
                now,
                opener,
                outcome,
            );
            endpoint.log_line(line);
        }
        let news = crate::agent_browsers::pane_news(event, pane, web.opener().is_some(), || {
            web.opener()
                .and_then(|opener| web.endpoint_for(opener))
                .map(bt_platform::DebuggingEndpoint::http_url)
        });
        if let Some(answer) = news.answer {
            self.app.answer_agent_open(pane, answer);
        }
        if news.close {
            self.close_an_agent_browser(leaf)?;
        }
        Ok(())
    }

    /// **An engine that would not come up, for a pane whose open waits** (ticket 20): the seat
    /// wears its card, and the open is answered why and its pane closed, so no card is left in the
    /// person's tab for a pane nobody will use. Only while the pane is still its opener's: one the
    /// person moved to another profile is the person's now, card and all, and its open is the
    /// turn's settle's to answer (`FolioApp::settle_agent_browsers`; Codex's review P2).
    pub(crate) fn agent_browser_faulted(&mut self, leaf: LeafId, detail: String) -> Result<()> {
        let Some(web) = self.window.web.get(&leaf) else {
            return Ok(());
        };
        if web.opener().is_none() {
            return Ok(());
        }
        let pane = web.browser_pane();
        let engine_down = matches!(
            web.fault(),
            Some(
                webhost::WebFault::EngineDidNotStart { .. }
                    | webhost::WebFault::RuntimeMissing { .. }
            )
        );
        if engine_down
            && self.app.answer_agent_open(
                pane,
                bt_workbench::tool_face::BrowserOpened::Failed { detail },
            )
        {
            self.close_an_agent_browser(leaf)?;
        }
        Ok(())
    }

    /// **Its opener's run ended: the pane on `leaf` stays, its endpoint goes** (ticket 20, the
    /// coordinator's ruling 5): the seat moves to a fresh Blank of the person's, with no endpoint
    /// ([`webhost::WebSeat::release_from_its_opener`]), so the agent's browser ends whole — or, on
    /// a named profile, stays where it is with only its opener gone (T-05-BROWSER-TOOLS).
    pub(crate) fn release_an_agent_browser(&mut self, leaf: LeafId) -> Result<()> {
        // **The grant door is told at the handoff itself** (0.5.0 T-05-BROWSER-TOOLS; Codex's
        // second review, P2-b): the pane is the person's from here, whether or not a turn ever
        // saw it as the agent's.
        if let Some(web) = self.window.web.get(&leaf)
            && web.opener().is_some()
        {
            let pane = web.browser_pane();
            self.app.page_tools.handed_over(pane);
        }
        // **A named profile's pane stays on its profile, the person's now** (0.5.0
        // T-05-BROWSER-TOOLS, the coordinator's ruling 5 on its §1): it has no endpoint to end, and
        // the profile is the person's own; only the opener goes, so no tool reaches it again.
        if let Some(web) = self.window.web.get_mut(&leaf)
            && matches!(web.pane_profile(), browser_profiles::PaneProfile::Named(_))
        {
            web.lose_its_opener();
            return Ok(());
        }
        // A person's Blank, kept as this machine keeps profiles (ticket 14: a Mac's in a store of
        // its own).
        let keeping = self.app.profile_folders.profile_keeping();
        let fresh = self
            .app
            .profile_folders
            .web_folder()
            .ok_or_else(|| "this machine names no folder a web engine could be given".to_owned())
            .and_then(|folder| {
                browser_profiles::environment_request(
                    &browser_profiles::PaneProfile::Blank,
                    folder,
                    keeping,
                    None,
                )
            });
        let Some(web) = self.window.web.get_mut(&leaf) else {
            return Ok(());
        };
        match fresh {
            Ok(fresh) => {
                let outcomes = web.release_from_its_opener(fresh);
                self.apply_web_outcomes(leaf, outcomes)
            }
            // No Blank to move to: the opener goes all the same, so nobody reaches the endpoint,
            // and the pane is closed so its browser ends with it.
            Err(why) => {
                crate::diagnostics::stderr_line(format!("BT_WEB {why}"));
                web.lose_its_opener();
                self.close_an_agent_browser(leaf)
            }
        }
    }
}

/// **What an agent's preview open made**: a seat with its file on it, or a seat whose page's
/// file is still to be asked of the disk (`Runtime::land_an_agents_page`).
#[derive(Clone, Copy, Debug)]
pub(crate) enum AgentPreview {
    Landed(LeafId),
    PageToAsk {
        leaf: LeafId,
        preview: bt_workbench::session::PreviewPaneId,
    },
}

#[cfg(test)]
thread_local! {
    /// **The next agent's shell fails at its birth**, after its seat, its geometry and its view
    /// and before its session — the test's stand-in for a session that could not be made.
    static FAIL_NEXT_SHELL_BIRTH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// **The next agent's shell is born and then fails to be presented** — the test's stand-in
    /// for a geometry or a frame that failed after the child started.
    static FAIL_NEXT_PRESENTATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// **An agent's terminal panes** (`pane_open`, `pane_focus`; 0.5.0 T-05-MCP-PANE-TOOLS): opened
/// beside a pane without the focus, and brought forward only on the person's Allow, by the road a
/// notification's click takes.
impl<B: Backend> Runtime<'_, B> {
    /// **The seed of an agent's pane beside `seat` of tab `index`**: what that pane runs and where
    /// it stands, read through its session's façade, and the default profile.
    pub(crate) fn agent_pane_seed(
        &self,
        index: usize,
        seat: SeatId,
        launch: &bt_workbench::tool_face::PaneLaunch,
    ) -> crate::LeafSeed {
        crate::agent_panes_open::seed_beside(
            &self.window.tabs[index],
            seat,
            &self.app.session_registry,
            &self.app.settings_store.loaded().default_profile,
            launch,
        )
    }

    /// **How an agent's shell from `seed` would be born in this window now**
    /// ([`crate::birth_as_decided`]), from the answers its birth is decided from.
    pub(crate) fn agent_birth_as_decided(
        &self,
        seed: &crate::LeafSeed,
    ) -> Result<bt_workbench::tool_face::ResolvedLaunch, crate::BirthUndecided> {
        crate::birth_as_decided(
            seed,
            &self.app.settings_store.loaded().default_profile,
            &self.app.profile_programs,
            &bt_pty::SystemShellEnvironment,
        )
    }

    /// **A new terminal pane beside `beside` in tab `index`, seeded with `seed`** — the split a
    /// person's split takes (`Self::split_seat`), in the direction a split with no direction of its
    /// own takes, on that tab whether or not it is the one in front, **with no focus moved**: the
    /// pane holding the keyboard keeps it, the tab in front stays in front. A tab behind is solved
    /// for the new pane's size on this window's glass (as it is solved when it comes forward), and
    /// nothing of that solve is kept. Answers the new pane's session; `None` when the tree has no
    /// room or holds no `beside`.
    pub(crate) fn split_for_an_agents_shell(
        &mut self,
        index: usize,
        beside: SeatId,
        seed: crate::LeafSeed,
        construction: crate::Construction,
    ) -> Result<Option<bt_workbench::session::SessionId>> {
        let metrics = self.seat_metrics();
        let dir = self.split_axis_in(index, beside);
        let in_front = index == self.window.active_tab;
        let Some(arriving) = self.window.tabs[index]
            .seats
            .split_terminal(&metrics, beside, dir, false)
        else {
            return Ok(None);
        };
        // **Every way the pane is not born takes its seat back** (Codex's part-2 review, P2-12):
        // no body to give it, or a geometry, view or session that failed before its session was
        // in the tab — a terminal seat with no session is never left behind.
        let born = self.seat_an_agents_shell(index, arriving, in_front, seed, construction);
        if !matches!(born, Ok(Some(_))) {
            self.window.tabs[index].seats.close_seat(&metrics, arriving);
            if in_front {
                self.commit_seat_geometry()?;
            }
            return born;
        }
        // **Once the session is in the tab the pane is born** (Codex's part-2 r2 review, P2-8):
        // its child is running, so the open answers its id whatever the glass then says. A
        // presentation that fails is the window's to say — told on the diagnostics line and drawn
        // again by the next frame — never an `open_failed` that a retry would answer with a
        // second child.
        if in_front && let Err(error) = self.present_an_agents_new_seat() {
            crate::diagnostics::stderr_line(format!(
                "BT_TOOLS pane_open presented late: {error:#}"
            ));
        }
        born
    }

    /// **The tab in front, solved and drawn with the agent's new seat in it.**
    fn present_an_agents_new_seat(&mut self) -> Result<()> {
        #[cfg(test)]
        if FAIL_NEXT_PRESENTATION.with(|fail| fail.replace(false)) {
            anyhow::bail!("the test failed this pane's presentation");
        }
        self.settle_seat_set_change()?;
        self.refresh_chrome();
        self.publish_frame(bt_render::FrameTrigger {
            occurred_at: std::time::Instant::now(),
            source: bt_render::FrameSource::Expose,
        })
    }

    /// **The next agent's shell born on this thread fails to be presented** after its session is
    /// in the tab.
    #[cfg(test)]
    pub(crate) fn fail_the_next_shell_presentation(&self) {
        FAIL_NEXT_PRESENTATION.with(|fail| fail.set(true));
    }

    /// **The next agent's shell born on this thread fails** after its seat, geometry and view.
    #[cfg(test)]
    pub(crate) fn fail_the_next_shell_birth(&self) {
        FAIL_NEXT_SHELL_BIRTH.with(|fail| fail.set(true));
    }

    /// **The session of the new seat `arriving` of tab `index`, born and put in the tab** — or
    /// `None` when the seat has no body to give it; an error before the session is in the tab
    /// leaves the tab as it was but for the seat, which the caller takes back.
    fn seat_an_agents_shell(
        &mut self,
        index: usize,
        arriving: SeatId,
        in_front: bool,
        seed: crate::LeafSeed,
        construction: crate::Construction,
    ) -> Result<Option<bt_workbench::session::SessionId>> {
        let scale = self.window.renderer.scale_factor() as f32;
        let body = if in_front {
            self.commit_seat_geometry()?;
            crate::seats::pane_body_viewport(&self.seats, &self.seat_layout, arriving, scale)
        } else {
            let render_physical =
                crate::presentation_physical_size(self.window.renderer.presentation_geometry());
            let (layout, ..) = crate::solve_seats(
                &self.window.tabs[index].seats,
                &self.window.renderer,
                render_physical,
                self.window.size_policy,
                self.rail_posture(),
                self.platform_chrome(),
            );
            crate::seats::pane_body_viewport(
                &self.window.tabs[index].seats,
                &layout,
                arriving,
                scale,
            )
        };
        let Some(body) = body else {
            return Ok(None);
        };
        let seed = crate::born_in_tab(seed, self.window.tabs[index].carried_environment.as_ref());
        let wake = &self.window.pty_wake;
        let formulas = crate::FormulaSwitches::from_settings(self.app.settings_store.loaded());
        let scrollback = crate::scrollback_quota(self.app.settings_store.loaded().scrollback_lines);
        let view = crate::LeafView::at(
            &mut self.app.gpu,
            &self.window.renderer,
            crate::TextScale::ACTUAL,
        )?;
        #[cfg(test)]
        if FAIL_NEXT_SHELL_BIRTH.with(|fail| fail.replace(false)) {
            anyhow::bail!("the test failed this shell's birth");
        }
        let leaf = crate::create_leaf_session(
            view,
            body,
            LeafId {
                tab: self.window.tabs[index].id,
                seat: arriving,
            },
            construction,
            &mut self.app.session_registry,
            wake,
            None,
            &seed,
            &self.app.profile_programs,
            &self.app.settings_store.loaded().default_profile,
            formulas,
            scrollback,
            self.app.settings_store.loaded().line_wrapping,
            &bt_pty::SystemShellEnvironment,
        )?;
        let session = leaf.identity;
        self.window.tabs[index].sessions.insert(arriving, leaf);
        Ok(Some(session))
    }

    /// **Pane `seat` of tab `tab` brought forward** — the first half of the walk a click on its
    /// notification takes (`Self::bring_the_routes_tab_forward`: the window restored and raised,
    /// the tab selected), then the seat focused by the door a pane chord takes
    /// (`Self::focus_seat`), whatever the pane is — a terminal, a browser, a preview. Asked only
    /// for `pane_focus`, on its card's Allow. **Whatever holds the keyboard outside the tree lets
    /// it go first** (`Self::release_the_keyboard_to_the_tree`: Find, a question's field, the
    /// files column, a float — Codex's part-2 r2 review, P2-1), and the answer is read off the
    /// keyboard's owner, not the layout alone: whether the next keystroke goes to that seat.
    pub(crate) fn focus_for_an_agent(&mut self, tab: crate::TabId, seat: SeatId) -> Result<bool> {
        let route = crate::notify::NotificationRoute {
            window: u64::from(self.window.window.id()),
            tab: tab.0,
            seat: seat.0,
        };
        if self.bring_the_routes_tab_forward(route)?.is_none() {
            return Ok(false);
        }
        self.release_the_keyboard_to_the_tree()?;
        self.focus_seat(seat)?;
        // **A hosted browser takes the keyboard only by the native handoff** (Codex's part-2 r3
        // review, P2-1) — the one a press on its page makes: the layout's focus alone leaves the
        // keystrokes with the window. A handoff the engine refuses is a focus not taken.
        if let Some(Err(error)) = self.hand_the_page_the_keyboard(self.leaf_here(seat)) {
            crate::diagnostics::stderr_line(format!(
                "BT_TOOLS pane_focus the page did not take the keyboard: {error}"
            ));
            return Ok(false);
        }
        Ok(self.seats.focus() == seat && self.the_keys_go_to(seat))
    }

    /// **Whether the next keystroke goes to `seat`**, the focused seat: a shell owns it, or the
    /// preview reading that seat does; any other owner (a modal, a field) keeps it.
    fn the_keys_go_to(&self, seat: SeatId) -> bool {
        match crate::runtime::keyboard::ime_owner(self.keyboard_owner()) {
            crate::ImeOwner::Shell => true,
            crate::ImeOwner::Preview | crate::ImeOwner::GraphSearch => {
                self.preview_keyboard_surface() == Some(self.preview_here(seat))
            }
            _ => false,
        }
    }
}
