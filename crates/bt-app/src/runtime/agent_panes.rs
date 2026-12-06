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
