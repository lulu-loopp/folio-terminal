//! `tooltips` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::window_seam::prelude::*;
use crate::{
    PreviewSurface, Runtime, WebHeadVerb, cmdrail, git_graph, git_panel, i18n, icons, marks, seats,
    tooltip, update,
};
use anyhow::Result;
use bt_layout::SeatId;
use std::time::Instant;
use winit::dpi::PhysicalPosition;

impl<B: Backend> Runtime<'_, B> {
    /// Rebuild the tooltip's anchor list from the geometry the strip is about to
    /// be drawn with.
    ///
    /// Beside the chrome and from the same numbers, so an anchor cannot describe
    /// a box the strip is not drawing. Order is innermost-first, which is how
    /// [`tooltip::TooltipAnchors`] reproduces the mock-up's `closest()`: the pin
    /// and the mark answer before the tab they sit on.
    ///
    /// Registration is also where every suppression lands, because "do not tip
    /// this" and "this has nothing to say" are the same instruction to a host
    /// that only ever sees a list (M141).
    ///
    /// **It answers to the layout**, which it did not, and the bug that was is
    /// the one `layout_peek_layer`, `profile_menu_layout` and `chrome_target_at`
    /// each already carry a comment about: `tab_strip_geometry` is a pure
    /// function of a width and a trailer list and knows nothing about a rail
    /// being on screen, so in vertical layout it went on handing back boxes for a
    /// strip nobody was drawing — tab 0's body landing over the top bar, where
    /// the sidebar toggle actually lives. First match wins in
    /// [`tooltip::TooltipAnchors`] and the phantom was pushed first, so hovering
    /// the visible toggle answered with some tab's name.
    pub(in crate::runtime) fn rebuild_tooltip_anchors(
        &mut self,
        scale: f32,
        width: f32,
        now: Instant,
    ) {
        // **A modal card owns every anchor there is.** The first-run card is
        // drawn over a scrim that swallows the pointer outright, so a tip about
        // a tab or a pane head under it would be this window explaining
        // something the reader cannot reach — the same instruction "do not tip
        // this" always is here: a list with nothing else in it.
        if self.window.first_run.is_open() {
            self.rebuild_first_run_tip_anchors();
            return;
        }
        let mut anchors = tooltip::TooltipAnchors::default();
        // A drag owns the pointer outright and everything else goes quiet for the
        // length of the gesture — the same rule hover, the peek flyout and the
        // terminal's own selection already live by. An empty list is how that is
        // said here: there is nothing to be over.
        if self.held_drag().is_none() {
            // **First, so it wins.** The picker floats over whichever surface
            // opened it, and first-match-wins is this list's whole ordering rule
            // — a row registered after the chevron under it would never be
            // reached. It is the innermost thing on screen, so it is pushed
            // innermost.
            if let Some(layout) = self.profile_menu_layout() {
                for (row, rect, text) in
                    layout.tips(&self.app.profile_programs, self.app.recent.entries())
                {
                    anchors.push(tooltip::TooltipAnchorId::ProfileRow(row), rect, text);
                }
            }
            // The other popup, on the same terms: its rows show a folder's last
            // segment, so the whole path has to be somewhere, and the tip is
            // where every other cropped caption in this window puts it.
            if let Some(layout) = self.root_menu_layout() {
                let choices = self
                    .window
                    .root_menu
                    .seat()
                    .map(|seat| self.root_choices(seat))
                    .unwrap_or_default();
                for (row, rect, text) in layout.tips(&choices) {
                    anchors.push(tooltip::TooltipAnchorId::RootRow(row), rect, text);
                }
            }
            // **A question strip's clipped choices** (P2-6): where the choices took the
            // sentence's room, each one's tip says the question and the choice whole.
            for (host, strip) in &self.window.notice_layouts {
                let crate::NoticeHost::Seat(seat) = *host else {
                    continue;
                };
                let Some(question) = self.window.question_strips.get(&seat) else {
                    continue;
                };
                for (index, rect, text) in strip.bar.question_choice_tips(&question.sentence) {
                    anchors.push(
                        tooltip::TooltipAnchorId::QuestionChoice(seat, index),
                        rect,
                        text,
                    );
                }
            }
            let strip = seats::tab_strip_geometry(
                width,
                scale,
                self.platform_chrome(),
                &self.tab_trailers(now),
                self.window.active_tab,
                self.window.tab_scroll,
            );
            let rail = self.rail_geometry_now(now);
            let renaming = self.window.rename.as_ref().and_then(|editor| {
                self.window
                    .tabs
                    .iter()
                    .position(|tab| Some(tab.id) == editor.tab())
            });
            // **The same phantom this function's own doc is about, one mode
            // later** (§7.1.6b′). `tab_strip_geometry` is a pure function of a
            // width and a trailer list and knows nothing about focus mode, so
            // under the card column it goes on handing back boxes for a strip
            // nobody is drawing — and first-match-wins would answer a hover over
            // the title bar with some tab's name. In focus mode neither tab
            // surface is on screen, so neither registers.
            //
            // The column's own tips are not here and are not owed by F1: a card
            // states its name in full and the way out says `Exit` on its face.
            if !self.window.focus_mode {
                for (id, rect) in tab_surface_tip_boxes(
                    self.window.rail.layout,
                    &strip,
                    rail.as_ref(),
                    scale,
                    self.window.profile_menu.is_open(),
                    renaming,
                ) {
                    anchors.push(id, rect, self.tab_surface_tip_text(id));
                }
            }
            // The posture and not the preference, for `panel_covers`'s reason:
            // the sidebar toggle is not drawn while the column is up, and a tip
            // on a button nobody drew is a tip on the drag strip.
            for (target, rect) in seats::window_chrome_boxes(
                width,
                scale,
                self.platform_chrome(),
                self.rail_posture(),
                self.is_quake_window(),
            ) {
                let text = match target {
                    // The gear, silenced while the dialog it opens is up — the
                    // chevron's rule, for the same reason.
                    seats::ChromeTarget::Settings if self.window.settings.is_open() => "",
                    seats::ChromeTarget::Settings => {
                        crate::i18n::intern(i18n::version_settings_tip_in(
                            i18n::current(),
                            update::gear_mark_tag(&self.app.update_job).as_deref(),
                        ))
                    }
                    // `title="Toggle sidebar"` (mock-up 2270), quoted rather than
                    // reworded: the tip is the mock-up's own text and it names the
                    // verb in both directions, which is what a toggle needs.
                    seats::ChromeTarget::PanelToggle => i18n::Text::ToggleSidebar.text(),
                    seats::ChromeTarget::Minimize => i18n::Text::Minimize.text(),
                    seats::ChromeTarget::Maximize => i18n::Text::Maximize.text(),
                    seats::ChromeTarget::CloseWindow => i18n::Text::CloseWindow.text(),
                    _ => "",
                };
                let Some(id) = tooltip_anchor_for(target) else {
                    continue;
                };
                anchors.push(id, rect, text);
            }
        }
        // Every pane head's `⌄` (user ruling, 2026-08-16). Inside the same
        // `drag.is_none()` guard as everything above, because a head under a
        // drag is a head nobody is pointing at — the list is empty for the whole
        // gesture and this would be registering into it.
        //
        // Pushed before the Git page's rows below and after the strip's above,
        // which is this list's innermost-first order read literally: a pane head
        // sits over its own pane and under the popups, and nothing else in the
        // window claims these nineteen pixels.
        if self.held_drag().is_none() {
            // **Every control on every pane's own run** (user ruling
            // 2026-08-27). One walk of `seats::pane_control_boxes`, which
            // answers for whichever layout the pane is in — its head's run, or
            // its corner's two doors — so a control that is on screen is a
            // control this pass has seen.
            //
            // It was the `⌄` and the corner's 🗀 alone. The argument for leaving
            // the head's folder and its `×` out was that both are idioms this
            // product has taught elsewhere; the ruling overturns it, on the
            // ground an idiom cannot say *what* a `×` closes.
            //
            // Silenced on the one control whose own layer is standing — the
            // gear's rule and the strip chevron's, for their reason: a tip
            // explaining what a button opens, standing beside the thing it just
            // opened, is a sentence about a fact already on screen. It is the
            // control and not the whole run, because the rest of the run is
            // saying nothing that is already on screen.
            let raised = self.head_that_raised_a_layer();
            let capsule = self.window.search.seat();
            let seats: Vec<SeatId> = self
                .seat_layout
                .rects
                .iter()
                .map(|placement| placement.id)
                .collect();
            for seat in seats {
                for (verb, box_) in
                    seats::pane_control_boxes(&self.seats, &self.seat_layout, seat, scale, capsule)
                {
                    if raised
                        == Some(seats::PaneLayer {
                            seat,
                            door: Some(verb),
                        })
                    {
                        continue;
                    }
                    anchors.push(
                        tooltip::TooltipAnchorId::PaneControl(seat, verb),
                        box_,
                        pane_control_tip(verb),
                    );
                }
            }
            // **Each pane head's text-size mark** (ticket 37), in the same pass and inside the
            // same guard: the verb a click on it is, and — only when the clamp changed what the
            // percentage says — the size the pane is actually drawn at.
            let text_sizes = self.pane_text_sizes();
            let base = self.app.gpu.terminal_font_size_logical_px();
            for seat in text_sizes.keys() {
                let Some(mark) = seats::pane_text_size_box(
                    &self.seats,
                    &self.seat_layout,
                    *seat,
                    &text_sizes,
                    scale,
                    capsule,
                ) else {
                    continue;
                };
                let Some(leaf) = self.sessions.get(seat) else {
                    continue;
                };
                anchors.push(
                    tooltip::TooltipAnchorId::PaneTextSize(*seat),
                    mark,
                    i18n::text_size_tip(
                        i18n::Text::ShortcutTextActualSize.text(),
                        base,
                        leaf.view.text_scale.percent(),
                        leaf.view.text_scale.effective_logical_px(base),
                    ),
                );
            }
            // A page's hand-off arrow, in the same pass and inside the same
            // guard: it is a pane head's control like the chevron above, and a
            // head under a drag is a head nobody is pointing at. Only the seats
            // whose head actually draws one register — `preview_head_tools`
            // answers `browser: false` for everything else, so the box is `None`
            // and nothing is pushed.
            let previews: Vec<SeatId> = self.seats.preview_seats();
            for seat in previews {
                let Some(rect) = self.preview_browser_box(seat) else {
                    continue;
                };
                anchors.push(
                    tooltip::TooltipAnchorId::PreviewBrowser(seat),
                    rect,
                    i18n::Text::PreviewOpenInBrowser.text(),
                );
            }
            // **Every control on every preview head**, in the same pass and
            // inside the same guard (user ruling 2026-08-27 — 「头/轨上每一枚可
            // 点的东西都必须有 tooltip」).
            //
            // One loop over one list, and that is the fix rather than a tidying.
            // This used to be three loops naming three of the six controls: the
            // padlock had its own, the source flip borrowed the rail's, the
            // developer tools rode the page's navigation loop — and `Save`, the
            // player's `■` and the pop-out `↗` were named by none of them,
            // because a control got words here by somebody remembering to add a
            // fourth loop. `seats::preview_head_tool_boxes` is the run the paint
            // and the hit test walk, so a control that is on screen is a control
            // this pass has already seen.
            let previews: Vec<SeatId> = self.seats.preview_seats();
            for seat in previews {
                let Some(rect) = seats::full_pane_rect(&self.seat_layout, seat) else {
                    continue;
                };
                let head = seats::pane_head_geometry(
                    rect,
                    bt_layout::SeatKind::Preview,
                    self.seat_layout.seat_is_on_stage(seat),
                    false,
                    scale,
                );
                let geometry =
                    seats::preview_head_geometry(&head, scale, self.preview_head_tools(seat));
                for (tool, box_) in seats::preview_head_tool_boxes(&geometry) {
                    anchors.push(
                        tooltip::TooltipAnchorId::PreviewHeadTool(seat, tool),
                        box_,
                        self.preview_head_tool_tip(seat, tool),
                    );
                }
            }
            // **A page's three navigation buttons**, in the same pass and inside
            // the same guard (§7.7 ②). Only the seats whose rail actually draws
            // them register: `rail_geometry` answers `None` for every other
            // seat, so nothing is pushed. (The developer tools were a fourth
            // entry here until 2026-08-27; they are drawn on the head and
            // register with the rest of that run, above.)
            let previews: Vec<SeatId> = self.seats.preview_seats();
            for seat in previews {
                let loading = self.web_on(seat).is_some_and(|web| web.page().loading);
                for (tool, box_, text) in [
                    (
                        tooltip::WebNavTool::Back,
                        self.preview_web_tool_box(seat, WebHeadVerb::Back),
                        i18n::Text::PreviewWebBack,
                    ),
                    (
                        tooltip::WebNavTool::Forward,
                        self.preview_web_tool_box(seat, WebHeadVerb::Forward),
                        i18n::Text::PreviewWebForward,
                    ),
                    (
                        tooltip::WebNavTool::Reload,
                        self.preview_web_tool_box(seat, WebHeadVerb::Reload),
                        // The tip changes with the button, because the button
                        // changes: one control, two states, and a tip that said
                        // `Reload` over a stop would be the head describing what
                        // it was doing a second ago.
                        if loading {
                            i18n::Text::PreviewWebStop
                        } else {
                            i18n::Text::PreviewWebReload
                        },
                    ),
                ] {
                    let Some(box_) = box_ else {
                        continue;
                    };
                    anchors.push(
                        tooltip::TooltipAnchorId::PreviewWebNav(seat, tool),
                        box_,
                        text.text(),
                    );
                }
            }
            // **The row under each head** (user ruling 2026-08-25). In the same
            // pass and inside the same guard as the head's own controls above,
            // because it is the same kind of surface one band lower — and after
            // them, which is this list's innermost-first order read literally:
            // the two rows do not overlap, so the order between them is only the
            // order they were built in.
            self.preview_rail_tip_anchors(&mut anchors);
            // The search capsule's own controls, pushed after the heads and
            // before the Git page's rows for this list's own innermost-first
            // rule: the capsule stands over one pane's body, so it is inside
            // everything the strip and the heads register and outside nothing.
            self.search_tip_anchors(&mut anchors);
        }
        // The Git page's own tips, from the page that was drawn (R5, and the
        // three teaching headings the mock-up wrote at 4950-4952). Pushed last of
        // the pane-level anchors and inside the same `drag.is_none()` guard as
        // everything above them, because a page under a drag is a page nobody is
        // pointing at.
        if self.held_drag().is_none() {
            let git_scale = scale;
            let pages: Vec<(SeatId, git_panel::GitPanelContent)> = self
                .window
                .git_pages_shown
                .iter()
                .map(|(seat, page)| (*seat, page.clone()))
                .collect();
            for (seat, page) in pages {
                let Some(rect) = seats::files_pane_rect(&self.seat_layout, seat) else {
                    continue;
                };
                let body = seats::files_pane_geometry(rect, git_scale, true).body;
                let geometry = git_panel::git_panel_geometry(body, &page, git_scale);
                // Which row the verbs are showing on — the same predicate the
                // painter uses, because a tip is a promise about something on
                // screen and a hover verb on a resting row is not (see
                // `git_panel::GIT_ACT_REVEAL`).
                let revealed_row = match self.window.seat_pointer.hover {
                    Some(seats::ChromeTarget::GitRow { seat: on, index })
                    | Some(seats::ChromeTarget::GitAct {
                        seat: on, index, ..
                    }) if on == seat => Some(index),
                    _ => None,
                };
                for (index, row) in page.rows.iter().enumerate() {
                    let box_ = geometry.row_rect(index);
                    // A row scrolled out from under the viewport has no tip:
                    // the anchor and the picture are the same rectangle or the
                    // tip arrives beside nothing.
                    if box_[3] <= body[1] || box_[1] >= body[3] {
                        continue;
                    }
                    // The buttons first, so they win the pixels they are on:
                    // first-match-wins is this list's ordering rule, and a row
                    // registered ahead of the verb inside it would swallow it.
                    let untracked = matches!(
                        row,
                        git_panel::GitRow::Change(change) if change.untracked
                    );
                    for (act, act_box) in
                        git_panel::act_boxes(row, box_, git_scale, revealed_row == Some(index))
                    {
                        anchors.push(
                            tooltip::TooltipAnchorId::GitAct(seat, index, act),
                            act_box,
                            act.tooltip(untracked),
                        );
                    }
                    // **The masthead's buttons register here too**, which they
                    // did not until R31's third moment put a second one beside
                    // the first: this loop used to reach the pills and then
                    // `continue`, so the door to the graph had been drawn, lit
                    // and pressable with nothing to say for itself since G24.
                    // The pills follow the buttons, on the ordering rule above —
                    // `pill_boxes` already stops where the buttons begin, so the
                    // two do not overlap and the order is a discipline rather
                    // than a fix.
                    if let git_panel::GitRow::Masthead(head) = row {
                        for (pill, pill_box) in head
                            .pills
                            .iter()
                            .zip(git_panel::pill_boxes(head, box_, git_scale))
                        {
                            anchors.push(
                                tooltip::TooltipAnchorId::GitPill(seat, index),
                                pill_box,
                                &pill.tooltip,
                            );
                        }
                        continue;
                    }
                    if let Some(text) = git_panel::row_tooltip(row) {
                        anchors.push(tooltip::TooltipAnchorId::GitRow(seat, index), box_, &text);
                    }
                }
            }
        }
        // The commit graph's toolbar (T1). Only the toolbar: the rows below it
        // carry a tooltip of their own and have never registered one, because a
        // list whose every row explains itself is a list that flickers.
        let graph_surfaces: Vec<PreviewSurface> =
            self.window.git_graphs_shown.keys().copied().collect();
        for surface in graph_surfaces {
            let Some(rects) = self.graph_toolbar_rects(surface) else {
                continue;
            };
            for (rect, tool) in [
                (rects.search_clear, git_graph::GraphTool::SearchClear),
                (rects.search, git_graph::GraphTool::Search),
                (Some(rects.filter), git_graph::GraphTool::Filter),
                (Some(rects.refresh), git_graph::GraphTool::Refresh),
            ] {
                let Some(rect) = rect else { continue };
                anchors.push(
                    tooltip::TooltipAnchorId::GitGraphTool(surface, tool),
                    rect,
                    tool.tooltip(),
                );
            }
        }
        // **The glance card, as one anchor and not one per tick.**
        //
        // The rail's whole pointer contract is that *the band* takes the pointer
        // and the nearest ordinal answers it (mock 8404-8409): a list of
        // nine-by-two boxes would put the card up only when a hand happened to
        // land on two pixels, which is precisely the target the crest exists
        // because nobody can hit. So the anchor is the crest's own box, its id
        // names the mark rather than the tick's index — the fisheye renumbers
        // indices under a hand that has not moved — and it is registered only
        // while a rail is hot, which is the only time there is anything to glance
        // at. `retain` below therefore takes the card down the moment the pointer
        // leaves the rail, and the wait in front of it is the card's own
        // `PEEK_INTENT_DELAY` (user report, 2026-08-19): the tip's single host and
        // single fade are still shared, only the length of the countdown is not.
        if self.held_drag().is_none()
            && let Some((id, host, text, face)) = self.command_tick_card()
        {
            anchors.push_faced(id, host, text, face);
        }
        // The colour under the pointer, on the pointer's own 380ms and the
        // tip's own surface (§7.1.6c-4c). Pushed after every other content
        // anchor, which is right: it is the innermost thing on screen that is
        // not a popup. The chip below is the only other box registered inside a
        // preview's body, and the two cannot overlap — this one is a token in a
        // source file and that one is a run of a rendered page, which are two
        // faces the same pane is never showing at once.
        if self.held_drag().is_none()
            && let Some(hover) = self.window.preview_hex_hover.as_ref()
        {
            anchors.push_faced(
                tooltip::TooltipAnchorId::PreviewHex(hover.surface, hover.offset),
                hover.host,
                hover.text.clone(),
                tooltip::TipFace::Swatch { rgba: hover.rgba },
            );
        }
        // **A chip's hover card** (§7.1.3k ⑬), on the same host and the same
        // clock as the colour card above it — the pointer is resting inside a
        // document in both, and a second mechanism for the second one would be
        // two ways for this window to say something about a run. In the plain
        // tip face rather than the colour card's swatch: what it has to show is
        // two lines of words.
        //
        // Read off the link the pointer is already over
        // ([`Runtime::note_preview_link_hover`]) rather than hit-tested again
        // here, so the pill that lights and the card that comes up cannot come
        // to disagree about which chip the hand is on.
        if self.held_drag().is_none()
            && let Some((surface, link)) = self.preview_link_hover.as_ref()
            && let Some(chip) = link.chip.as_ref()
        {
            anchors.push(
                tooltip::TooltipAnchorId::PreviewImageChip(*surface, chip.at),
                link.rect,
                chip.text.clone(),
            );
        }
        // A tip whose subject has left the strip has nothing left to say — and a
        // tip still counting down toward a subject that left has nothing to
        // arrive at. Retiring both here, against the list that was just built, is
        // what keeps the host from owing a frame it could never pay.
        self.window.tooltip.retain(|id| anchors.find(id).is_some());
        self.window.tooltip_anchors = anchors;
        // The peek's subject is a tab rather than an anchor, so it is retired
        // against the same predicate that armed it. Sampled into a slice first:
        // the closure cannot read `self` while the host it is retiring is part
        // of `self`.
        let eligible: Vec<bool> = (0..self.window.tabs.len())
            .map(|index| self.layout_peek_eligible(index))
            .collect();
        self.window
            .layout_peek
            .retain(|index| eligible.get(index).copied().unwrap_or(false));
    }

    /// Whether the tip on screen differs from the tip last painted — the strip's
    /// own frame-debt question ([`tab_owes_frame`]), asked about the fade.
    ///
    /// This and not "is it still fading" is what schedules the *landing* frame:
    /// the moment the fade ends there is one more frame owed, carrying the
    /// opacity from wherever the last wake left it up to a solid 1.
    fn tooltip_owes_frame(&self, now: Instant) -> bool {
        self.window.tooltip_drawn_opacity != self.tooltip_opacity(now)
    }

    /// The opacity the tip should be painted at this instant, or `None` when
    /// there is no tip.
    fn tooltip_opacity(&self, now: Instant) -> Option<f32> {
        self.window
            .tooltip
            .active()
            .map(|_| self.window.tooltip.opacity(now, self.app.motion))
    }

    /// When this window next has tooltip work: the settle deadline, or the next
    /// frame of a fade that has not landed.
    pub(in crate::runtime) fn tooltip_deadline(&self, now: Instant) -> Option<Instant> {
        let next_frame = self.next_animation_deadline();
        if self.tooltip_owes_frame(now) {
            return next_frame;
        }
        let owner =
            self.window
                .tooltip
                .deadline(now, self.app.motion, self.window.frame_clock.interval());
        if self.window.tooltip.is_fading(now, self.app.motion) {
            next_frame
        } else {
            owner.map(|deadline| self.clamp_animation_deadline(deadline))
        }
    }

    /// Note what the pointer is over — and in which face it would be answered,
    /// because that is what decides how long the pointer has to hold still
    /// ([`tooltip::TipFace::intent_delay`]) — and repaint if the answer took a tip
    /// down.
    pub(in crate::runtime) fn note_tooltip(
        &mut self,
        anchor: Option<(tooltip::TooltipAnchorId, tooltip::TipFace)>,
    ) -> Result<()> {
        if self.window.tooltip.observe(anchor, Instant::now()) && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// The anchor under the pointer right now and the face its tip wears, if any. **A question's
    /// clipped choice is asked of its strip as laid out now** (Codex's part-2 r3 review, P2-6):
    /// the anchor list is built with the chrome, and a question replaced by another of the same
    /// height repaints only the overlay — so the hit is checked against the current layout, and
    /// a point no current choice covers tips nothing.
    pub(crate) fn tooltip_anchor_at(
        &self,
        position: PhysicalPosition<f64>,
    ) -> Option<(tooltip::TooltipAnchorId, tooltip::TipFace)> {
        let (x, y) = (position.x as f32, position.y as f32);
        let anchor = self.window.tooltip_anchors.at(x, y)?;
        if let tooltip::TooltipAnchorId::QuestionChoice(seat, _) = anchor.id {
            return self
                .question_choice_tips_now(seat)
                .into_iter()
                .find(|(_, rect, _)| x >= rect[0] && x < rect[2] && y >= rect[1] && y < rect[3])
                .map(|(index, ..)| {
                    (
                        tooltip::TooltipAnchorId::QuestionChoice(seat, index),
                        anchor.face,
                    )
                });
        }
        Some((anchor.id, anchor.face))
    }

    /// **What the tip of anchor `id` says this frame, over which box, in which face** — read out
    /// of this frame's anchors, and a question's clipped choice out of its strip as laid out now
    /// ([`Self::question_choice_tips_now`]; P2-6, r3). `None` when its subject has gone.
    pub(crate) fn tooltip_of(
        &self,
        id: tooltip::TooltipAnchorId,
    ) -> Option<(String, [f32; 4], tooltip::TipFace)> {
        let anchor = self.window.tooltip_anchors.find(id)?;
        match id {
            tooltip::TooltipAnchorId::QuestionChoice(seat, index) => self
                .question_choice_tips_now(seat)
                .into_iter()
                .find(|(choice, ..)| *choice == index)
                .map(|(_, rect, text)| (text, rect, anchor.face)),
            _ => Some((anchor.text.clone(), anchor.rect, anchor.face)),
        }
    }

    /// **The clipped choices of the question on `seat` and their tips, from its strip as it is
    /// laid out now** — the window's notice layout and the question on the seat this frame, never
    /// the anchor list's copy: the one source both the hover and the tip's words are read from.
    pub(crate) fn question_choice_tips_now(&self, seat: SeatId) -> Vec<(u8, [f32; 4], String)> {
        match (
            self.window
                .notice_layouts
                .get(&crate::NoticeHost::Seat(seat)),
            self.window.question_strips.get(&seat),
        ) {
            (Some(strip), Some(question)) => strip.bar.question_choice_tips(&question.sentence),
            _ => Vec::new(),
        }
    }

    /// Show a settled tip, and keep paying the fade's frames until it lands.
    pub(in crate::runtime) fn advance_tooltip_if_due(&mut self, now: Instant) -> Result<()> {
        // **The wait maturing is state, and state is never paced** (closure
        // review O4, 2026-09-18): behind the gate, a tip whose three hundred and
        // eighty milliseconds ran out while a neighbouring pane was printing
        // would not appear at all until the printing stopped. See
        // [`Self::animation_frame_is_due`] for the three things an advancer does.
        let promoted = self.window.tooltip.activate_if_due(now);
        // And then the fade's own frame, which is the only paced thing here — a
        // turn that promoted a tip has something new to say and goes through.
        // Asked only with work: a tip that owes no frame asks the gate nothing.
        if !self.paced_frame(promoted, |rt| rt.tooltip_owes_frame(now)) {
            return Ok(());
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Take the tip down — any press, a lost window, a menu opening (M142, I94).
    pub(in crate::runtime) fn hide_tooltip(&mut self) -> Result<()> {
        if self.window.tooltip.hide() && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// The tip's own layer, or nothing when none is showing.
    ///
    /// The text is read out of this frame's anchors rather than remembered from
    /// the frame the tip appeared on, so a tab renamed under an open tip says its
    /// new name on the next frame — the mock-up rewrites `el.title` on every
    /// paint for the same reason (line 4331).
    pub(in crate::runtime) fn tooltip_layer(&mut self) -> marks::Band {
        // Recorded at the end and only on the paths that actually paint, so the
        // frame-debt comparison is against what is *on screen*. Recording the
        // intent instead would let a tip that could not be laid out report itself
        // as drawn, and the debt would be settled by a frame nobody ever saw.
        self.window.tooltip_drawn_opacity = None;
        let now = Instant::now();
        let Some(opacity) = self.tooltip_opacity(now) else {
            return marks::Band::default();
        };
        let Some((text, host, face)) = self
            .window
            .tooltip
            .active()
            .and_then(|id| self.tooltip_of(id))
        else {
            return marks::Band::default();
        };
        let scale = self.window.renderer.scale_factor() as f32;
        let font_px = face.font_logical_px() * scale;
        // Only the font knows how wide a line is, so the measuring happens here,
        // beside the renderer, exactly as the badge's and the editor's do — first
        // to bring the text inside the width bound, then to size the box to the
        // lines that came out. Which face measures is the face that draws: a
        // monospace card measured with the sans metrics is a box its own text
        // overflows.
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let gap = tooltip::TIP_GAP_LOGICAL_PX * scale;
        let max_width = (face.max_width_logical_px() * scale).min(width as f32 - 2.0 * gap);
        let (text, widths) = {
            let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
            let line_height = (font_px * face.line_height()).round();
            let mut measure = |run: &str| -> f32 {
                if face.monospace() {
                    renderer.measure_preview_paragraph_width(
                        gpu,
                        &[bt_render::PreviewRun {
                            text: run.to_owned(),
                            color: [0, 0, 0],
                            mono: true,
                            bold: false,
                            italic: false,
                            font_scale: 1.0,
                            inline_box_px: None,
                        }],
                        font_px,
                        line_height,
                    )
                } else {
                    renderer.measure_chrome_text(gpu, run, font_px)
                }
            };
            // `white-space: pre-line` and a wrap, or `nowrap` and an ellipsis —
            // the two faces answer "too wide" differently and that difference is
            // the point of [`tooltip::TipFace`].
            let text = if face.wraps() {
                tooltip::wrap(&text, max_width, &mut measure).join("\n")
            } else {
                // Per line, because the box is `white-space: pre-line` in both
                // faces: a `\n` in a nowrap tip is a deliberate second line (the
                // glance card's quoted error), and cutting the whole string as
                // one run would swallow it into the first line's ellipsis.
                text.split('\n')
                    .map(|line| tooltip::ellipsize(line, max_width, &mut measure))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let widths: Vec<f32> = text.split('\n').map(&mut measure).collect();
            (text, widths)
        };
        let Some(layout) = tooltip::layout(
            &text,
            host,
            &widths,
            (width as f32, height as f32),
            scale,
            face,
        ) else {
            return marks::Band::default();
        };
        let palette = bt_render::chrome_palette();
        self.window.tooltip_drawn_opacity = Some(opacity);
        tooltip::build(&layout, &palette, scale, opacity, face)
    }

    /// Everything the hot rail's glance card is: where it stands, what it says,
    /// what it is, and which face it wears.
    ///
    /// **One derivation with two readers.** `rebuild_tooltip_anchors` registers
    /// it, and [`Self::command_tick_anchor`] hands the same identity to the
    /// pointer path one line before the anchor list has caught up with the crest.
    /// They used to build the id twice over, which was survivable while the face
    /// was only ever consulted by the painter — and is not now that the face is
    /// what sets the clock, because the second reader would have had to invent a
    /// muteness that only the ledger can answer.
    ///
    /// Answers only while a rail is hot, which is the only time there is anything
    /// to glance at.
    pub(crate) fn command_tick_card(
        &self,
    ) -> Option<(tooltip::TooltipAnchorId, [f32; 4], String, tooltip::TipFace)> {
        let (seat, index) = self.window.command_rail_hover?;
        let cache = self.window.command_rails.get(&seat)?;
        let tick = cache.rail().ticks.get(index).copied()?;
        let host = cmdrail::peek_host(cache.rail(), index)?;
        let crate::TerminalPane { session: leaf, .. } = self.sessions.get(&seat)?;
        // The matched line's own text, for a tick the search put there —
        // read once, here, because it is the only place a rail ever needs a
        // line rather than a command.
        let line = match tick.target {
            cmdrail::Target::Match(hit) => self.search_hit_line_text(hit),
            cmdrail::Target::Command(_) => None,
        };
        // And the failing command's own last word, read the same way and for
        // the same reason: it is the one thing a card can add that saves the
        // reader opening the pane. Asked only of a mark the shell called
        // failed, so a wall of successful commands walks the transcript
        // exactly never.
        let tail = match tick.target {
            cmdrail::Target::Command(id) => leaf
                .terminal_model()
                .command_mark(id)
                .is_some_and(bt_term::CommandMark::failed)
                .then(|| leaf.terminal_model().command_output_last_line(id))
                .flatten(),
            cmdrail::Target::Match(_) => None,
        };
        let (text, muted) = cmdrail::peek_text(
            &tick,
            leaf.terminal_model().command_marks(),
            line.as_deref(),
            tail.as_deref(),
        );
        Some((
            tooltip::TooltipAnchorId::CommandTick(seat, tick.target),
            host,
            text,
            tooltip::TipFace::Peek { muted },
        ))
    }
}

/// **What one control of a pane's own run says it does** (user ruling
/// 2026-08-27 — 「头/轨上每一枚可点的东西都必须有 tooltip,且由注册表守着」).
///
/// **It reads the registry**, which is the second half of the ruling: the words
/// a verb wears live in `icons::ActionIcon::bare_tip` beside the shape it
/// wears, and this only spends them. None of a pane run's four changes with the
/// state, so the first entry is the whole of what each has to say — the two
/// controls on this window that do change (a preview's padlock and a page's
/// reload) are the head's and the rail's, and their own passes choose between
/// the two words the registry lists for them.
///
/// A free function, so a gate can read the same table without a live window.
/// The empty string is unreachable: the gate walks every verb a run can answer
/// with and fails the build if one has no words.
fn pane_control_tip(verb: icons::ActionIcon) -> &'static str {
    verb.bare_tip()
        .and_then(|words| words.first())
        .map_or("", |text| text.text())
}

/// The tooltip anchor a window-chrome target answers to, for the boxes the title
/// bar owns: the caption run, and the panel toggle when the bar carries one.
///
/// A function rather than a `From`, because it is deliberately partial: most of
/// [`seats::ChromeTarget`] names something a click does that nothing hovers for
/// (a divider, a pane head), and the two enums are separate precisely so neither
/// has to grow entries for the other's questions.
pub(crate) fn tooltip_anchor_for(target: seats::ChromeTarget) -> Option<tooltip::TooltipAnchorId> {
    match target {
        seats::ChromeTarget::Settings => Some(tooltip::TooltipAnchorId::Settings),
        seats::ChromeTarget::Minimize => Some(tooltip::TooltipAnchorId::Minimize),
        seats::ChromeTarget::Maximize => Some(tooltip::TooltipAnchorId::Maximize),
        seats::ChromeTarget::CloseWindow => Some(tooltip::TooltipAnchorId::CloseWindow),
        seats::ChromeTarget::PanelToggle => Some(tooltip::TooltipAnchorId::PanelToggle),
        _ => None,
    }
}

/// Every tippable box of the **tab surface** that is actually on screen, in
/// innermost-first order.
///
/// One function for two surfaces, and the layout picks which. That is the whole
/// of the bug it exists to close: `tab_strip_geometry` is a pure function of a
/// width and a trailer list and knows nothing about a rail being on screen, so
/// asking it unconditionally — which is what the tooltip rebuild used to do —
/// yields a full run of tab, pin and mark boxes lying across the top bar in
/// vertical layout, where the only thing actually drawn is the app's name and
/// the sidebar toggle. [`tooltip::TooltipAnchors`] is first-match-wins and those
/// phantoms are pushed before the window chrome, so the visible toggle answered
/// with some tab's name. `layout_peek_layer`, `profile_menu_layout` and
/// `chrome_target_at` each already carry a comment about meeting this in their
/// own corner; this is the fourth, and the last of the four to be told.
///
/// Pure, and that is deliberate: the *words* need a live window (which tab is
/// running what), the *boxes* need only two geometries, and separating them is
/// what makes "vertical registers nothing from the strip" a claim a test can
/// make without a GPU. [`Runtime::tab_surface_tip_text`] is the other half.
///
/// `renaming` is the index of the tab whose name is being edited, if any: the
/// editor IS the answer (mock-up 4193-4196), and a box telling you what the name
/// currently is would be covering the box you are typing it into.
pub(crate) fn tab_surface_tip_boxes(
    layout: seats::TabLayoutMode,
    strip: &seats::TabStripGeometry,
    rail: Option<&seats::RailGeometry>,
    scale: f32,
    profile_menu_open: bool,
    renaming: Option<usize>,
) -> Vec<(tooltip::TooltipAnchorId, [f32; 4])> {
    let mut boxes = Vec::new();
    // Per row: the trailing controls and the mark first, then the body they sit
    // in — the innermost-first order `TooltipAnchors` reproduces `closest()`
    // with.
    //
    // **The close `×` is here now** (user ruling 2026-08-28, §7.37). It used to
    // be deliberately absent, on the argument that `tabTrailer` writes no `title`
    // on it (mock-up 4207) so a pointer there falls through to the tab — the tip
    // you wanted anyway. The ruling overturns that on the same ground the pane
    // head's `×` was: an idiom can say "this is a cross", it cannot say the cross
    // closes *the tab* and not the document or the window. It registers exactly
    // where the tab draws one — `slot.close` is `Some` — which is exactly where
    // `hit_tab_chrome` answers `TabClose`, so a pinned tab (pin in the slot, no
    // `×`) and a squeezed one (no room for one) tip nothing there and fall
    // through as before.
    //
    // Each box is handed in already measured against its surface's own clip,
    // because "cropped away" is the one thing the two surfaces answer
    // differently — the strip clips on X, the rail on Y.
    let mut row = |index: usize, parts: [(tooltip::TooltipAnchorId, Option<[f32; 4]>); 5]| {
        if renaming == Some(index) {
            return;
        }
        boxes.extend(parts.into_iter().filter_map(|(id, rect)| Some((id, rect?))));
    };
    let (new_tab, new_tab_menu) = match layout {
        seats::TabLayoutMode::Horizontal => {
            // What is cropped away is not there to be tipped, exactly as it is
            // not there to be clicked (`hit_tab_chrome`). The strip scrolls on X.
            let visible =
                |rect: [f32; 4]| rect[0] >= strip.viewport[0] && rect[2] <= strip.viewport[1];
            for (index, slot) in strip.tabs.iter().enumerate() {
                row(
                    index,
                    [
                        (
                            tooltip::TooltipAnchorId::TabFiles(index),
                            slot.files.filter(|files| visible(*files)),
                        ),
                        (
                            tooltip::TooltipAnchorId::TabPin(index),
                            slot.pin.filter(|pin| visible(*pin)),
                        ),
                        (
                            tooltip::TooltipAnchorId::TabClose(index),
                            slot.close.filter(|close| visible(*close)),
                        ),
                        (
                            tooltip::TooltipAnchorId::TabIcon(index),
                            Some(seats::tab_mark_box(slot, scale)).filter(|rect| visible(*rect)),
                        ),
                        (
                            tooltip::TooltipAnchorId::Tab(index),
                            Some(slot.body).filter(|rect| visible(*rect)),
                        ),
                    ],
                );
            }
            (
                Some(strip.new_tab).filter(|rect| visible(*rect)),
                Some(strip.new_tab_menu).filter(|rect| visible(*rect)),
            )
        }
        // `None` is a real answer here as everywhere else the rail is asked: a
        // collapsed rail puts no list on screen, so there is nothing to be over.
        seats::TabLayoutMode::Vertical => match rail {
            None => (None, None),
            Some(rail) => {
                // The rail scrolls on Y, so its clip is a band rather than a pair
                // of X bounds — the same rule on the other axis.
                let visible =
                    |rect: [f32; 4]| rect[1] >= rail.viewport[0] && rect[3] <= rail.viewport[1];
                for (index, slot) in rail.tabs.iter().enumerate() {
                    row(
                        index,
                        [
                            (
                                tooltip::TooltipAnchorId::TabFiles(index),
                                slot.files.filter(|files| visible(*files)),
                            ),
                            (
                                tooltip::TooltipAnchorId::TabPin(index),
                                slot.pin.filter(|pin| visible(*pin)),
                            ),
                            (
                                tooltip::TooltipAnchorId::TabClose(index),
                                slot.close.filter(|close| visible(*close)),
                            ),
                            (
                                tooltip::TooltipAnchorId::TabIcon(index),
                                Some(slot.mark).filter(|rect| visible(*rect)),
                            ),
                            (
                                tooltip::TooltipAnchorId::Tab(index),
                                Some(slot.body).filter(|rect| visible(*rect)),
                            ),
                        ],
                    );
                }
                // The `+` row is `position: sticky` and never scrolls out from
                // under the list, so it is not measured against that band.
                (Some(rail.new_tab), rail.new_tab_menu)
            }
        },
    };
    if let Some(rect) = new_tab {
        boxes.push((tooltip::TooltipAnchorId::NewTab, rect));
    }
    // I94: the chevron's own tip is silenced while its menu is up. You just
    // clicked it and the answer is on screen, so the question is closed and the
    // tip would be noise sitting on top of the answer.
    if let Some(rect) = new_tab_menu.filter(|_| !profile_menu_open) {
        boxes.push((tooltip::TooltipAnchorId::NewTabMenu, rect));
    }
    boxes
}
