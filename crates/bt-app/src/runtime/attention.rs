//! `attention` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::window_seam::prelude::*;
use crate::{
    AttentionDelivery, Motion, NoticeHost, NoticeStrip, OVER_IN_PANE_TOP_FIRST, OverInPane,
    PointerTarget, PreviewSurface, Runtime, StatusClaim, TabState, TaskbarFlash, TerminalPane,
    UserInputKind, WindowRuntime, attention, attention_is_consumed, attention_trace,
    document_request, emit_attention_lines, float, i18n, marks, notice, notify, profiles, quit,
    seats, taskbar_lane, toast,
};
use crate::{attention_delivery, attention_map, hang_watch};
use anyhow::Result;
use bt_layout::SeatId;
use std::time::Instant;
use winit::dpi::PhysicalPosition;

impl<B: Backend> Runtime<'_, B> {
    /// **Deliver arrivals the registry resolved to this window's panes** ([`crate::deliver_attention`]),
    /// raise what they allowed, and mark the layout owed a write when an agent record changed.
    ///
    /// **A fresh reading of its own, not the next turn's** (ticket 48, coordinator ruling
    /// 2026-09-24). The endpoint's arm can run where no turn follows it for seconds: inside
    /// Windows' modal move/size loop winit sends no `AboutToWait`, so a message parked for the
    /// turn would wait for the hand to let go. Through the one writer, so the reading it decides
    /// on is also the one the window keeps.
    pub(crate) fn deliver_arrivals(
        &mut self,
        arrivals: &[crate::AttentionArrival],
        installed: &[attention::MappingRow],
        now: Instant,
    ) -> Result<()> {
        self.observe_window_place();
        let place = self.window.observed_place;
        let mut raised = Vec::new();
        let switches = self.notification_switches();
        let recorded = crate::deliver_attention(
            &mut self.window.tabs,
            &mut self.app.session_registry,
            self.window.active_tab,
            place,
            switches,
            &mut self.window.attention_next_place,
            arrivals,
            installed,
            now,
            attention_trace::global(),
            &mut raised,
        );
        // A pane's agent named a session it had not named: the layout says so.
        if recorded {
            self.mark_session_dirty(now);
        }
        self.raise_attention(raised)
    }

    /// **The lines a child's capability brought while it was being landed, delivered now that it
    /// stands in its seat** (the note's §2.3, "parked lines"): as if they had arrived now, in the
    /// order they were sent, to the child the commit named — heard by the registry first, as every
    /// arrival is (`crate::hear_attention`; the note's §2.6).
    pub(crate) fn replay_attention(
        &mut self,
        session: bt_workbench::session::SessionId,
        incarnation: bt_workbench::session::Incarnation,
        lines: Vec<crate::attention_wire::Message>,
    ) -> Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        let arrivals =
            crate::hear_attention(&mut self.app.session_registry, session, incarnation, lines);
        if arrivals.is_empty() {
            return Ok(());
        }
        self.deliver_arrivals(
            &arrivals,
            &crate::installed_attention_rows(),
            Instant::now(),
        )
    }

    /// Raise a notice (user ruling, 2026-08-16).
    ///
    /// The one door. Everything that wants to say "this just happened" comes
    /// through here, so that the timing, the cap and the z-order are decided
    /// once — and so that the thing raising it has to name the **surface** it is
    /// about, which is what the ruling is: a notice appears where the attention
    /// already is, not in a corner of the window.
    pub(crate) fn toast(
        &mut self,
        kind: toast::ToastKind,
        anchor: toast::ToastAnchor,
        title: Option<String>,
        body: impl Into<String>,
    ) -> Result<()> {
        self.window.toasts.raise(
            kind,
            anchor,
            title,
            body,
            None,
            self.app.motion,
            Instant::now(),
        );
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        // A card born under a still pointer is a card the pointer is on: the
        // real machine raised one over the very row that was clicked, drew it
        // with its `×` lit — the paint reads the pointer afresh — and then let
        // its clock run, because the hold is a *hover* and no hover event had
        // arrived. Asked here, the way `drive_rail_zone` is asked after a float
        // opens: the answer changed without the pointer moving.
        if let Some(position) = self.window.pointer_position {
            self.drive_toast_hover(position)?;
        }
        Ok(())
    }

    /// Where a notice's surface is this frame, or `None` when it has gone.
    ///
    /// Resolved afresh every time it is asked, exactly as a tip's text is: a
    /// column can be dragged wider and a seat can be split while a card is
    /// standing on it, and a card holding the rectangle it was born with would be
    /// a confident sentence over somewhere else. `None` is what sends it to the
    /// window's corner — the fallback, and only that.
    fn toast_anchor_rect(&self, anchor: toast::ToastAnchor) -> Option<[f32; 4]> {
        let scale = self.window.renderer.scale_factor() as f32;
        match anchor {
            // The column's page body, whichever page it is showing. A notice
            // about what this column was asked to do does not move to the corner
            // because the reader glanced at the tree.
            toast::ToastAnchor::FilesColumn(seat) => {
                let rect = seats::files_pane_rect(&self.seat_layout, seat)?;
                Some(seats::files_pane_geometry(rect, scale, self.git_panel_on()).body)
            }
            // **Its own tab's pane, or nowhere** (§7.12 ⓑ). A notice outlives a
            // tab switch and the strip is the only thing on the glass that
            // changed, so a card anchored to a pane on some other tab is a
            // confident sentence pointing at a stranger. `None` is the corner,
            // which is exactly what "the surface this was about is not in front
            // of you" means.
            toast::ToastAnchor::PreviewSeat(leaf) => (leaf.tab == self.id)
                .then(|| {
                    seats::preview_seat_body_rect(&self.seats, &self.seat_layout, leaf.seat, scale)
                })
                .flatten(),
            toast::ToastAnchor::Window => None,
        }
    }

    /// The notices' own layer, and the boxes the pointer will be tested against.
    ///
    /// Both come out of one call for [`Self::tooltip_layer`]'s reason: the text
    /// is measured here, beside the renderer, because only the font can say how
    /// wide a line is — and measuring it twice is how the drawn `×` and the
    /// pressable `×` drift apart.
    pub(in crate::runtime) fn toast_layer(&mut self) -> marks::Band {
        // Recorded at the end and only on the path that paints, so the debt is
        // against what is *on screen* — [`Self::tooltip_layer`]'s own note.
        self.window.toasts_drawn = Vec::new();
        self.window.toast_layouts = Vec::new();
        self.window.toast_pointer_drawn = toast::ToastPointer::default();
        if self.window.toasts.is_empty() {
            return marks::Band::default();
        }
        let now = Instant::now();
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        // The rectangles first, while nothing is borrowed: `place` needs both the
        // anchor resolver (which reads the layout) and the measurer (which holds
        // the renderer), and the two cannot both borrow `self`.
        let anchors: Vec<(toast::ToastAnchor, Option<[f32; 4]>)> = self
            .window
            .toasts
            .toasts()
            .iter()
            .map(|toast| (toast.anchor(), self.toast_anchor_rect(toast.anchor())))
            .collect();
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let layouts = toast::place(
            self.window.toasts.toasts(),
            |anchor| {
                anchors
                    .iter()
                    .find(|(id, _)| *id == anchor)
                    .and_then(|(_, rect)| *rect)
            },
            (width as f32, height as f32),
            scale,
            &mut |run, size| renderer.measure_chrome_text(gpu, run, size),
        );
        let pointer = self.toast_pointer(&layouts);
        let palette = bt_render::chrome_palette();
        let motion = self.app.motion;
        let layers = toast::build(
            &layouts,
            &self.window.toasts,
            pointer,
            &palette,
            scale,
            now,
            motion,
        );
        self.window.toasts_drawn = self.window.toasts.frame_state(now, motion);
        self.window.toast_pointer_drawn = pointer;
        self.window.toast_layouts = layouts;
        layers
    }

    /// Raise a card that carries a verb, and answer which card it is.
    ///
    /// **A deletion is immediate and its way back is a button on the notice**
    /// (plan §2.3, user ruling 2026-08-17 Q3): this dialog has no dirty gate to
    /// route a confirmation through and every choice in it is written the instant
    /// it is made, so what an irreversible one is owed is not a second question
    /// but an undo — the register `Ctrl+Shift+T` already struck in this product.
    /// A confirmation would be its first modal over a modal.
    ///
    /// The id comes back because the caller has to remember which card its undo
    /// belongs to: a second deletion while the first card is still standing
    /// replaces the pending undo, and a verb pressed on a card that is no longer
    /// the one holding it must do nothing rather than undo the wrong thing.
    pub(crate) fn toast_with_verb(
        &mut self,
        kind: toast::ToastKind,
        anchor: toast::ToastAnchor,
        body: impl Into<String>,
        verb: &str,
    ) -> Result<toast::ToastId> {
        let id = self.window.toasts.raise(
            kind,
            anchor,
            None,
            body,
            Some(verb.to_owned()),
            self.app.motion,
            Instant::now(),
        );
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(id)
    }

    /// **Say where the edits a stop kept are** (T-RECOVERED-FOLDER): one card on the window, its
    /// sentence naming the folder, and its one verb — the reveal's own words — opening that
    /// folder ([`Self::take_recovered_folder`]). An error card: a file did not take an edit, and
    /// the error kind's life is the longest a card has.
    pub(crate) fn announce_recovered_edits(
        &mut self,
        announcement: &crate::recovered::Announcement,
    ) -> Result<()> {
        let card = self.toast_with_verb(
            toast::ToastKind::Error,
            toast::ToastAnchor::Window,
            announcement.sentence(),
            i18n::Text::MenuRevealInExplorer.text(),
        )?;
        self.window.recovered_card = Some(crate::recovered::Raised::of(card, announcement));
        Ok(())
    }

    /// **Say a cancelled quit on this window** (T-QUIT-DOCUMENTS; design note 2026-10-11,
    /// revision (d)2): one Error card naming the files that could not be saved, with its one
    /// choice ([`raise_cancelled_quit_card_on`]). A card an earlier cancellation raised here is
    /// taken down first: the newest cancellation is the one its choice is about.
    pub(crate) fn raise_cancelled_quit_card(&mut self, cancelled: quit::Cancelled) -> Result<()> {
        let now = Instant::now();
        if let Some(earlier) = self.swap_quit_card(None) {
            self.window
                .toasts
                .dismiss(earlier.card, now, self.app.motion);
        }
        let card =
            raise_cancelled_quit_card_on(&mut self.window.toasts, &cancelled, self.app.motion, now);
        self.swap_quit_card(Some(quit::Raised { card, cancelled }));
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **Say on this window what a batch of re-reads' merges replaced**
    /// (T-STORE-NOTICE; design note 2026-10-11 §3.6): the card
    /// ([`merge_notice_card`]) through the one door, [`Self::toast`] — no title,
    /// no verb, and the hover asked at birth as for every card; nothing for an
    /// empty notice.
    pub(crate) fn raise_merge_notice(
        &mut self,
        notice: &crate::document_request::MergeNotice,
    ) -> Result<()> {
        let Some((kind, anchor, body)) = merge_notice_card(notice) else {
            return Ok(());
        };
        self.toast(kind, anchor, None, body)
    }

    /// **The cancelled quit's one choice** (revision (d)2): *Leave without this change* asks
    /// for the quit again, carrying the documents the card named. A verb pressed on another
    /// card leaves the offer standing; the card's `×` is not a choice and never reaches here.
    fn take_quit_choice(&mut self, card: toast::ToastId) {
        let Some(raised) = self.swap_quit_card(None) else {
            return;
        };
        match raised.press(toast::ToastHit::Action(card)) {
            Some(chosen) => self.app.leave_without(chosen),
            None => {
                self.swap_quit_card(Some(raised));
            }
        }
    }

    /// **The one writer of this window's `quit_card`**: put `next` there and answer what
    /// was — the card raised ([`Self::raise_cancelled_quit_card`]) and the card its verb
    /// spends ([`Self::take_quit_choice`]).
    fn swap_quit_card(&mut self, next: Option<quit::Raised>) -> Option<quit::Raised> {
        std::mem::replace(&mut self.window.quit_card, next)
    }

    /// **The verb on the card that says where kept edits are**: the folder, handed to the
    /// system's file manager through the window's one reveal. A verb pressed on another card
    /// leaves the offer standing.
    fn take_recovered_folder(&mut self, card: toast::ToastId) -> Result<()> {
        let Some(raised) = self.window.recovered_card.take() else {
            return Ok(());
        };
        match raised.press(toast::ToastHit::Action(card)) {
            Some(folder) => {
                let folder = folder.to_path_buf();
                self.reveal_in_explorer(&folder)?;
            }
            None => self.window.recovered_card = Some(raised),
        }
        Ok(())
    }

    /// Which card, which `×` and which verb the pointer is on, for the reveal
    /// ladder.
    fn toast_pointer(&self, layouts: &[toast::ToastLayout]) -> toast::ToastPointer {
        let Some(position) = self.window.pointer_position else {
            return toast::ToastPointer::default();
        };
        match toast::at(layouts, position.x as f32, position.y as f32) {
            Some(toast::ToastHit::Close(id)) => toast::ToastPointer {
                card: Some(id),
                close: Some(id),
                action: None,
            },
            Some(toast::ToastHit::Action(id)) => toast::ToastPointer {
                card: Some(id),
                close: None,
                action: Some(id),
            },
            Some(toast::ToastHit::Card(id)) => toast::ToastPointer {
                card: Some(id),
                close: None,
                action: None,
            },
            None => toast::ToastPointer::default(),
        }
    }

    /// Whether the cards on screen differ from the cards last painted.
    fn toasts_owe_frame(&self, now: Instant) -> bool {
        self.window.toasts_drawn != self.window.toasts.frame_state(now, self.app.motion)
    }

    /// When this window next has notice work: an entrance landing, a life running
    /// out, an exit finishing — or this instant, when a frame is already owed.
    pub(in crate::runtime) fn toast_deadline(&self, now: Instant) -> Option<Instant> {
        if self.toasts_owe_frame(now) || self.window.toasts.is_animating(now, self.app.motion) {
            return self.next_animation_deadline();
        }
        self.window.toasts.deadline(now, self.app.motion)
    }

    /// Move every card's clock on, and pay the frames the movement owes.
    pub(in crate::runtime) fn advance_toasts(&mut self, now: Instant) -> Result<()> {
        // **The clocks first, and never paced** (closure review O4,
        // 2026-09-18). A notice's life running out and a departed card being
        // dropped are *state* rather than a frame of animation — see
        // [`Self::animation_frame_is_due`] for the three things an advancer
        // does — and behind the gate they are a notice that a neighbouring pane
        // printing every five milliseconds can keep on the reader's screen for
        // as long as it keeps printing.
        let moved = self.window.toasts.advance(now, self.app.motion);
        // **And then the fade's own frame** (owner's report 2026-09-18): a turn
        // inside the frame the glass is already showing has nothing it could put
        // on it, and the refusal books the turn that has. A turn on which the
        // service changed something is not that turn — what it has to say is new
        // — so it goes through.
        // And a turn with neither news nor a debt asks the gate nothing.
        if !self.paced_frame(moved, |rt| rt.toasts_owe_frame(now)) {
            return Ok(());
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Note which card the pointer is on — the hover that holds a card's clock,
    /// and the one that lights its `×`. Returns whether the press should stop
    /// here.
    pub(in crate::runtime) fn drive_toast_hover(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let hit = toast::at(
            &self.window.toast_layouts,
            position.x as f32,
            position.y as f32,
        );
        let card = hit.map(|hit| match hit {
            toast::ToastHit::Close(id)
            | toast::ToastHit::Card(id)
            | toast::ToastHit::Action(id) => id,
        });
        // Two questions, and both have to be asked: the clock stops for the card
        // under the pointer, and the ladder's rung changes when the pointer
        // crosses into the `×` *without* changing which card it is on.
        let moved =
            self.toast_pointer(&self.window.toast_layouts) != self.window.toast_pointer_drawn;
        let held = self.window.toasts.hover(card, Instant::now());
        if (held || moved) && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(hit.is_some())
    }

    /// A press on a card: the `×` sends it away, and anywhere else is swallowed.
    ///
    /// **Swallowed, not ignored.** A toast stands over a list of files with a
    /// verb on every row; a press that fell through it would stage whatever
    /// happened to be under the card you were reaching for.
    pub(in crate::runtime) fn press_toast(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let Some(hit) = toast::at(
            &self.window.toast_layouts,
            position.x as f32,
            position.y as f32,
        ) else {
            return Ok(false);
        };
        // The verb first: pressing it does the thing and sends the card away,
        // because a card whose verb has been taken is a card whose sentence is
        // no longer true.
        if let toast::ToastHit::Action(id) = hit {
            self.take_profile_undo(id)?;
            self.take_powershell_profile_undo(id);
            self.take_checkout_undo(id)?;
            self.take_recovered_folder(id)?;
            self.take_newer_copy(id)?;
            self.take_quit_choice(id);
            if self
                .window
                .toasts
                .dismiss(id, Instant::now(), self.app.motion)
                && self.refresh_overlay()
            {
                self.present_chrome_change()?;
            }
            return Ok(true);
        }
        if let toast::ToastHit::Close(id) = hit
            && self
                .window
                .toasts
                .dismiss(id, Instant::now(), self.app.motion)
            && self.refresh_overlay()
        {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// What one host's strip is saying, or nothing when it wears none.
    ///
    /// A preview seat or float answers from the buffer under it; a terminal seat
    /// carries no preview notice and therefore answers `None`.
    pub(crate) fn notice_on(&self, host: NoticeHost) -> Option<notice::Notice> {
        let NoticeHost::Seat(seat) = host else {
            return self.preview_disk_notice_on(self.notice_surface(host));
        };
        self.preview_disk_notice_on(self.preview_here(seat))
    }

    /// **Which preview surface a notice host is about.**
    ///
    /// The one translation between the two vocabularies, so that every verb a
    /// strip offers a document — `Reload`, `Keep`, the `×` that means the same
    /// as `Keep` — is written once and reaches the buffer whichever host was
    /// pressed. A terminal seat resolves to its tab's preview leaf, which holds
    /// no buffer, and the preview verbs it can never show therefore find none.
    pub(in crate::runtime) fn notice_surface(&self, host: NoticeHost) -> PreviewSurface {
        match host {
            NoticeHost::Seat(seat) => self.preview_here(seat),
            NoticeHost::Float(id) => PreviewSurface::Float(id),
        }
    }

    /// Every strip's own level of the overlay stack, and the rectangles a press
    /// is tested against — stored here for the capsule's reason: the box you can
    /// press is the box you can see.
    ///
    /// **The one pass that settles the band, for every host** (B1, 2026-09-01).
    /// It returns the *panes'* layers, because they are drawn in the pane lane;
    /// a float's strip is drawn in that window's own lane, above its face and
    /// under any window in front of it, and is built from the row this pass
    /// wrote ([`Self::float_notice_layer`]). Measuring it a second time over
    /// there would be a second answer to "where is this row and how much of the
    /// sentence fits", which is the disagreement between what is drawn and what
    /// is pressed that this map exists to prevent.
    pub(in crate::runtime) fn notice_layers(&mut self) -> Vec<marks::OverlayLayer> {
        let scale = self.window.renderer.scale_factor() as f32;
        let palette = bt_render::chrome_palette();
        let font = notice::FONT_LOGICAL_PX * scale;
        // Both kinds of seat, because both kinds wear this band since the
        // 2026-08-29 ruling, and every preview float, because a window torn off
        // a preview wears it too. `notice_on` is what tells them apart, and a
        // host that wears none answers `None` and costs one lookup.
        let now = Instant::now();
        // Preview news is a *pill* over the bottom edge of its document because
        // a document is a surface. Terminal seats remain in the walk so the
        // shared host projection explicitly clears any stale strip geometry.
        let wearers: Vec<(NoticeHost, bool)> = self
            .seats
            .terminals()
            .into_iter()
            .map(|seat| (NoticeHost::Seat(seat), false))
            .chain(
                self.seats
                    .preview_seats()
                    .into_iter()
                    .map(|seat| (NoticeHost::Seat(seat), true)),
            )
            .chain(
                self.preview_float_ids()
                    .into_iter()
                    .map(|id| (NoticeHost::Float(id), true)),
            )
            .collect();
        let mut layouts = std::collections::BTreeMap::new();
        let mut layers = Vec::new();
        'hosts: for (host, floats) in wearers {
            // The words first, because a pill's are not always a `Notice`: a
            // confirmation has no verbs and a refusal's sentence comes off the
            // buffer (see [`Self::preview_pill_say`]).
            let floating = floats
                .then(|| self.preview_pill_say(self.notice_surface(host), now))
                .flatten();
            let standing = (!floats).then(|| self.notice_on(host)).flatten();
            // **A terminal's band is its agent's grant strip** (0.5.0 T-05-CARD, option A): the
            // words are the desk's, settled by `settle_pane_notices` with the row they take.
            let grant = match host {
                NoticeHost::Seat(seat) if !floats => self.window.grant_strips.get(&seat).cloned(),
                NoticeHost::Seat(_) | NoticeHost::Float(_) => None,
            };
            // **Or its agent's own question** (`card_ask`, the coordinator's ruling of 2026-12-05),
            // when no grant card of its agent is up.
            let question = match host {
                NoticeHost::Seat(seat) if !floats => {
                    self.window.question_strips.get(&seat).cloned()
                }
                NoticeHost::Seat(_) | NoticeHost::Float(_) => None,
            };
            // The field's line, and its caret's offset while it holds the keyboard: measured here,
            // against the font that draws it.
            let field_line = question.as_ref().and_then(|strip| {
                let hold = self
                    .window
                    .question_field
                    .as_ref()
                    .filter(|hold| hold.operation == strip.operation)?;
                let before = format!("{}{}", hold.field.before_caret(), hold.field.preedit());
                let caret =
                    self.window
                        .renderer
                        .measure_chrome_text(&mut self.app.gpu, &before, font);
                Some((
                    hold.field.composed().into_owned(),
                    hold.holds_keyboard.then_some(caret),
                ))
            });
            // **Or the offer of Folio's MCP entry** (0.5.0 T-05-REGISTRATION), behind any
            // question an agent asks there.
            let offer = match host {
                NoticeHost::Seat(seat) if !floats && grant.is_none() => {
                    self.window.offer_strips.get(&seat).cloned()
                }
                NoticeHost::Seat(_) | NoticeHost::Float(_) => None,
            };
            // **A proposal's card offers *Allow* only while its picture is drawn** (0.5.0
            // T-05-BROWSER-TOOLS; the rework of Codex's review, P1-3): laid out once, and once more
            // without its *Allow* when its picture found no room under an open record — so what
            // the person allows is what they could see.
            let allows = |verb: &notice::NoticeVerb| {
                matches!(
                    verb,
                    notice::NoticeVerb::Grant(
                        crate::grant_card::GrantVerb::Allow
                            | crate::grant_card::GrantVerb::AlwaysAllow
                    )
                )
            };
            let without_allow: Vec<notice::NoticeVerb> = grant
                .as_ref()
                .map(|strip| {
                    strip
                        .verbs
                        .iter()
                        .copied()
                        .filter(|verb| !allows(verb))
                        .collect()
                })
                .unwrap_or_default();
            let mut withheld = false;
            let (saying, bar, picture_layers) = loop {
                let saying = match (&floating, standing, &grant, &question) {
                    (Some((words, verbs)), _, _, _) => notice::NoticeSay::pill(words, verbs),
                    (None, Some(state), _, _) => notice::NoticeSay::band(state),
                    (None, None, Some(strip), _) => notice::NoticeSay::grant(
                        &strip.sentence,
                        if withheld {
                            &without_allow
                        } else {
                            &strip.verbs
                        },
                        !strip.record.is_empty(),
                        !strip.put_away,
                    ),
                    (None, None, None, Some(strip)) => notice::NoticeSay::question(
                        &strip.sentence,
                        &strip.verbs,
                        &strip.choices,
                        Some(match &field_line {
                            Some((line, caret)) => notice::NoticeField {
                                text: line,
                                caret: *caret,
                            },
                            None => notice::NoticeField {
                                text: "",
                                caret: None,
                            },
                        }),
                        !strip.put_away,
                    ),
                    // **The offer of Folio's MCP entry** (0.5.0 T-05-REGISTRATION): its two answers, no
                    // record and no `×`.
                    (None, None, None, None) => match &offer {
                        Some(strip) => {
                            notice::NoticeSay::grant(&strip.sentence, &strip.verbs, false, false)
                        }
                        None => continue 'hosts,
                    },
                };
                let verbs = saying.verbs;
                // Measured against the font that will draw them, which is what keeps
                // a Chinese verb from being given an English word's box. **Before
                // the rectangle and not after it since the owner's ruling of
                // 2026-09-12**: a pill is as wide as what it says, so what it says
                // has to be measured before there is anywhere to say it.
                let widths: Vec<f32> = verbs
                    .iter()
                    .map(|verb| {
                        if verb.is_mark() {
                            // A mark, not a word: the close tool's own box.
                            notice::tool_verb_width(scale)
                        } else if *verb == notice::NoticeVerb::QuestionField {
                            // A place to type, as wide as a short line whatever it holds.
                            notice::question_field_width(scale)
                        } else {
                            self.window.renderer.measure_chrome_text(
                                &mut self.app.gpu,
                                saying.word(*verb),
                                font,
                            )
                        }
                    })
                    .collect();
                // Each host's own rectangle: a terminal's is the complement of the
                // subtraction that made room for it, and a preview's is cut out of
                // the body it floats over, takes nothing from it, and is no wider
                // than the sentence and the words inside it.
                let strip = if floats {
                    let sentence = self.window.renderer.measure_chrome_text(
                        &mut self.app.gpu,
                        saying.text,
                        font,
                    );
                    let content = notice::pill_content_width(sentence, &widths, scale);
                    self.preview_surface_body_rect(self.notice_surface(host), scale)
                        .and_then(|body| seats::news_pill_box(body, scale, content))
                } else {
                    match host {
                        NoticeHost::Seat(seat) => {
                            seats::pane_notice_strip(&self.seats, &self.seat_layout, seat, scale)
                        }
                        // A float is never a terminal, so a window never wears the
                        // band: the one notice a torn-off preview can carry is its
                        // own document's, and that is a pill.
                        NoticeHost::Float(_) => None,
                    }
                };
                let Some(strip) = strip else {
                    continue 'hosts;
                };
                let mut bar = notice::lay_out(strip, saying, &widths, scale);
                let mut picture_layers: Vec<marks::OverlayLayer> = Vec::new();
                // **The record its `⌄` opened**, under the strip and over the pane's body — only while
                // the `⌄` itself is still on the row, so a pane too narrow to offer it shows none. The
                // whole of the record, wrapped to the panel and paged (the fix round of 2026-12-04),
                // and in its foot every answer the row had no room for.
                if let (NoticeHost::Seat(seat), Some(strip)) = (host, &grant)
                    && bar
                        .verbs
                        .iter()
                        .any(|(verb, _)| *verb == notice::NoticeVerb::GrantRecord)
                    && let Some(body) =
                        seats::pane_below_notice(&self.seats, &self.seat_layout, seat, scale)
                    && self
                        .window
                        .grant_record_open
                        .as_ref()
                        .is_some_and(|view| view.id == strip.id)
                {
                    let spill: Vec<(notice::NoticeVerb, f32)> = bar
                        .dropped
                        .iter()
                        .map(|verb| {
                            let width = if verb.is_mark() {
                                notice::tool_verb_width(scale)
                            } else {
                                self.window.renderer.measure_chrome_text(
                                    &mut self.app.gpu,
                                    verb.text(),
                                    font,
                                )
                            };
                            (*verb, width)
                        })
                        .collect();
                    let width = notice::record_text_width(&bar, scale);
                    let at = (width.to_bits(), font.to_bits());
                    let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
                    if let Some(view) = self.window.grant_record_open.as_mut() {
                        if view.wrapped.as_ref().is_none_or(|wrapped| wrapped.at != at) {
                            let lines = notice::wrap_record(
                                &strip.record,
                                width,
                                font,
                                &mut |text, size| renderer.measure_chrome_text(gpu, text, size),
                            );
                            view.wrapped = Some(crate::grant_card::WrappedRecord { at, lines });
                        }
                        let wrapped = view
                            .wrapped
                            .as_ref()
                            .map_or(&[][..], |wrapped| wrapped.lines.as_slice());
                        let record =
                            notice::lay_out_record(&bar, body, wrapped, view.page, &spill, scale);
                        if let Some(record) = &record {
                            view.page = record.page;
                        }
                        // **A proposal's picture, under its record** (0.5.0 T-05-BROWSER-TOOLS, the
                        // coordinator's ruling 3): the picture of the very proposal the record is for
                        // — its call and its digest — fitted under the panel within the pane's body,
                        // the element outlined.
                        if let (Some(record), Some(shown)) = (&record, &strip.picture)
                            && let Some(picture) = self
                                .app
                                .page_tools
                                .proposal_picture_of(&shown.operation, &shown.digest)
                            && let Some(decoded) = &picture.decoded
                        {
                            picture_layers = proposal_picture_layers(
                                record.frame,
                                body,
                                decoded,
                                picture.element,
                                &palette,
                                scale,
                            );
                        }
                        bar.record = record;
                    }
                }
                if !withheld
                    && picture_layers.is_empty()
                    && let Some(strip) = &grant
                    && strip.picture.is_some()
                    && strip.verbs.iter().any(allows)
                {
                    withheld = true;
                    continue;
                }
                break (saying, bar, picture_layers);
            };
            // **And the sentence, cut to the row it was left** (§7.43). The
            // words keep their whole boxes and the prose is what gives way, so
            // what is drawn is the longest prefix of it that fits with a `…` —
            // `settings::ellipsized`, which is the one answer in this window to
            // "how much of this fits", and not a second count of characters.
            let say = {
                let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
                notice::sentence(saying, &bar, font, &mut |text, size| {
                    renderer.measure_chrome_text(gpu, text, size)
                })
            };
            // A pane's band is drawn here; a window's is drawn in its own lane
            // from the same row, so only the panes' layers go back.
            if let NoticeHost::Seat(_) = host {
                let hover = self
                    .window
                    .notice_hover
                    .filter(|(hovered, _)| *hovered == host)
                    .map(|(_, element)| element);
                layers.push(notice::build(&bar, &say, hover, &palette, scale));
                layers.extend(picture_layers);
            }
            layouts.insert(host, NoticeStrip { bar, say });
        }
        self.window.notice_layouts = layouts;
        layers
    }

    /// **One floating window's strip, drawn** (B1, 2026-09-01).
    ///
    /// Built from the row [`Self::notice_layers`] settled earlier in this same
    /// frame rather than measured again, which is that pass's own note: the box
    /// you can press is the box you can see, and two measurements are two boxes.
    ///
    /// A layer of its own, chained after this window's face for
    /// [`Self::preview_float_bar_layers`]'s reason exactly — above the window it
    /// belongs to, and under any window standing in front of it, because a float
    /// in front covers this one whole. It is not passed through the notice
    /// band's own passage (`Layered::Notice`, the downward arrival a pane's
    /// strip is staged with): a float's chassis has no passages at all (P49 ③ —
    /// a preview window is simply there at full strength), and a band inside a
    /// window's layer cannot arrive on a clock the window itself does not keep.
    pub(in crate::runtime) fn float_notice_layer(
        &mut self,
        id: float::FloatId,
    ) -> Option<marks::OverlayLayer> {
        let scale = self.window.renderer.scale_factor() as f32;
        let palette = bt_render::chrome_palette();
        let host = NoticeHost::Float(id);
        let strip = self.window.notice_layouts.get(&host)?.clone();
        let hover = self
            .window
            .notice_hover
            .filter(|(hovered, _)| *hovered == host)
            .map(|(_, element)| element);
        Some(notice::build(
            &strip.bar, &strip.say, hover, &palette, scale,
        ))
    }

    /// Which strip's control the pointer is on, and whether it is on a strip at
    /// all.
    ///
    /// The `bool` is what the routing above it reads, for
    /// [`Self::drive_search_hover`]'s reason: a pointer standing on the strip is
    /// not standing on a cell, and the pane must not be told about it.
    pub(in crate::runtime) fn drive_notice_hover(
        &mut self,
        position: Option<PhysicalPosition<f64>>,
    ) -> Result<bool> {
        let hover = position.and_then(|at| self.notice_at(at));
        if self.window.notice_hover != hover {
            self.window.notice_hover = hover;
            if self.refresh_overlay() {
                self.present_chrome_change()?;
            }
        }
        Ok(hover.is_some())
    }

    /// A press on a strip.
    ///
    /// **One door for both hosts** (B1, 2026-09-01). The three shell verbs are
    /// asked of a seat because only a seat can show them — a window is torn off
    /// a preview and its band can only ever say what a document's file did — and
    /// the two document verbs are asked of the *surface*, which both hosts have.
    pub(in crate::runtime) fn press_notice(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let Some((host, element)) = self.notice_at(position) else {
            return Ok(false);
        };
        // Which seat, when the host is one. `None` is a float, and every arm
        // below that needs a seat is an arm a float's strip cannot show.
        match element {
            notice::NoticeElement::Close => self.close_pane_notice(host)?,
            // **The grant strip's answers, by the pointer only** (option A, 2026-12-04): a press is
            // the one road to an answer, and it is taken once — the desk forgets the ask as it
            // answers it, so a second press finds nothing to answer.
            notice::NoticeElement::Verb(notice::NoticeVerb::Grant(verb)) => {
                if let NoticeHost::Seat(seat) = host {
                    self.press_grant_strip(seat, verb)?;
                }
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::Offer(verb)) => {
                if let NoticeHost::Seat(seat) = host {
                    self.press_offer_strip(seat, verb)?;
                }
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::GrantRecord) => {
                if let NoticeHost::Seat(seat) = host
                    && let Some(id) = self.window.grant_strips.get(&seat).map(|strip| strip.id)
                {
                    let open = self
                        .window
                        .grant_record_open
                        .as_ref()
                        .is_some_and(|view| view.id == id);
                    self.window.grant_record_open =
                        (!open).then(|| crate::grant_card::GrantRecordView::opened(id));
                    if self.refresh_overlay() {
                        self.present_chrome_change()?;
                    }
                }
            }
            // **The record's pager**: a page back or on, never past either end (the layout clamps
            // the last).
            notice::NoticeElement::Verb(
                pager @ (notice::NoticeVerb::RecordEarlier | notice::NoticeVerb::RecordLater),
            ) => {
                if let Some(view) = self.window.grant_record_open.as_mut() {
                    view.page = if pager == notice::NoticeVerb::RecordEarlier {
                        view.page.saturating_sub(1)
                    } else {
                        view.page + 1
                    };
                    if self.refresh_overlay() {
                        self.present_chrome_change()?;
                    }
                }
            }
            // **Show**: the oldest question this pane's agent put away comes back in its place; its
            // asker hears nothing (the fix round of 2026-12-04).
            notice::NoticeElement::Verb(notice::NoticeVerb::GrantReopen) => {
                if let NoticeHost::Seat(seat) = host {
                    self.reopen_grant_strip(seat)?;
                }
            }
            // **A question strip** (`card_ask`, the coordinator's ruling of 2026-12-05): a choice is
            // the answer, pressed once; the field takes the keyboard because it was clicked into;
            // *Answer* sends its line; *Show* brings back what was put away.
            notice::NoticeElement::Verb(notice::NoticeVerb::QuestionChoice(n)) => {
                if let NoticeHost::Seat(seat) = host {
                    self.answer_question_strip(
                        seat,
                        bt_workbench::tool_face::CardAnswer::Chosen(usize::from(n)),
                    )?;
                }
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::QuestionField) => {
                if let NoticeHost::Seat(seat) = host {
                    self.click_into_question_field(seat)?;
                }
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::QuestionAnswer) => {
                if let NoticeHost::Seat(seat) = host {
                    self.send_question_field(seat)?;
                }
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::QuestionReopen) => {
                if let NoticeHost::Seat(seat) = host {
                    self.reopen_question_strip(seat)?;
                }
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::ReloadFromDisk) => {
                self.reload_preview_from_disk(host)?;
            }
            notice::NoticeElement::Verb(notice::NoticeVerb::KeepMyEdits) => {
                self.close_pane_notice(host)?;
            }
            // **The one way out of a page this window will not edit** (owner's
            // ruling 2026-09-12) — the refused card's own verb, on the pill
            // that answers a reader who has just tried to type into it.
            notice::NoticeElement::Verb(notice::NoticeVerb::OpenExternally) => {
                self.open_preview_externally_on(self.notice_surface(host))?;
            }
            // The strip's own width. It takes the press and answers nothing — a
            // bar with a hole in it lets a click through onto a cell that is
            // nowhere near the pointer. (A pill with no verb in it never gets
            // here: [`Self::notice_at`] does not count it as under the pointer.)
            notice::NoticeElement::Body => {}
        }
        Ok(true)
    }

    /// **A record stays open only on the card it was opened on**: once that card has left every
    /// strip in `grants`, the `⌄` it was opened with is gone too.
    pub(in crate::runtime) fn close_grant_record_unless_shown(
        &mut self,
        grants: &std::collections::BTreeMap<SeatId, crate::grant_card::GrantStrip>,
    ) {
        if self
            .window
            .grant_record_open
            .as_ref()
            .is_some_and(|open| !grants.values().any(|strip| strip.id == open.id))
        {
            self.window.grant_record_open = None;
        }
    }

    /// **The person asks for the questions this pane's agent put away**: the oldest of them is
    /// shown again in its own place in the queue, through the process's desk, and the strips are
    /// settled again. Its asker hears nothing.
    pub(in crate::runtime) fn reopen_grant_strip(&mut self, seat: SeatId) -> Result<()> {
        let Some(session) = self.sessions.get(&seat).map(|pane| pane.identity) else {
            return Ok(());
        };
        let _ = self.app.reopen_grant_card(session);
        self.settle_pane_notices()
    }

    /// **A press on a pane's grant strip**: `verb` on the card that pane shows, through the
    /// process's desk — the asker settled against the session registry first, an *Always allow*
    /// handed to `grants.json`'s owner with this second as its date — and the strips settled
    /// again, which is what takes an answered card off the row in this window. Another window
    /// showing the same card meets the answer at its own next settle.
    pub(in crate::runtime) fn press_grant_strip(
        &mut self,
        seat: SeatId,
        verb: crate::grant_card::GrantVerb,
    ) -> Result<()> {
        let Some(id) = self.window.grant_strips.get(&seat).map(|strip| strip.id) else {
            return Ok(());
        };
        let _ = self.app.press_grant_card(id, verb);
        self.settle_pane_notices()
    }

    /// **The question this seat's strip shows, while it asks** — `None` on a strip that only says
    /// its agent is waiting.
    fn question_shown_on(&self, seat: SeatId) -> Option<bt_workbench::tool_face::OperationId> {
        self.window
            .question_strips
            .get(&seat)
            .filter(|strip| !strip.put_away)
            .map(|strip| strip.operation)
    }

    /// **The person answered the question this seat's strip shows** with `answer`, through the
    /// process's desk — the one road to an answer, taken once: the desk forgets the question as it
    /// takes the answer, so a second press finds nothing. An answer the card does not offer is not
    /// taken. The strips are settled again, which takes it off the row in this window; another
    /// window showing it meets the answer at its own next settle. The tool face hears it at the
    /// turn's end (`serve_tools_turn`).
    pub(in crate::runtime) fn answer_question_strip(
        &mut self,
        seat: SeatId,
        answer: bt_workbench::tool_face::CardAnswer,
    ) -> Result<()> {
        let Some(operation) = self.question_shown_on(seat) else {
            return Ok(());
        };
        let registry = &self.app.session_registry;
        if self.app.question_desk.answer(operation, answer, |caller| {
            crate::tool_desk::caller_stands(registry, caller)
        }) && self
            .window
            .question_field
            .as_ref()
            .is_some_and(|hold| hold.operation == operation)
        {
            self.window.question_field = None;
        }
        self.settle_pane_notices()
    }

    /// **A press on a pane's offer of Folio's MCP entry** (0.5.0 T-05-REGISTRATION): `verb` on the
    /// offer that pane shows, through the process's offers — *Add* writes the entry as this copy,
    /// *Not now* records the folder — and the strips settled again. An answer that took effect takes
    /// the offer off the row here, and every other window meets it at its next settle; one that did
    /// not leaves the strip standing — after an *Add*, saying *The entry was not added.* with both
    /// answers again ([`crate::mcp_offer::McpOffers::press`]). What the press answered, the reason
    /// included, goes to the diagnostics log.
    pub(in crate::runtime) fn press_offer_strip(
        &mut self,
        seat: SeatId,
        verb: crate::mcp_offer::OfferVerb,
    ) -> Result<()> {
        let Some(strip) = self.window.offer_strips.get(&seat).cloned() else {
            return Ok(());
        };
        let exe = crate::attention_ownership::this_copy();
        if let Some(outcome) = self.app.mcp_offers.press(
            &crate::mcp_registration::MCP_ENTRIES,
            strip.agent,
            &strip.folder,
            verb,
            exe.as_deref(),
            &crate::persist::storage_dir(),
        ) {
            crate::diagnostics::stderr_line(format!(
                "BT_MCP_ENTRY {} offer {verb:?}: {outcome:?} at={}",
                strip.agent.tag(),
                strip.folder.display()
            ));
        }
        self.settle_pane_notices()
    }

    /// **The field's line, sent** — *Answer*, and `Enter` in the field. An empty line is no answer.
    pub(in crate::runtime) fn send_question_field(&mut self, seat: SeatId) -> Result<()> {
        let Some(operation) = self.question_shown_on(seat) else {
            return Ok(());
        };
        let line = self
            .window
            .question_field
            .as_ref()
            .filter(|hold| hold.operation == operation)
            .map(|hold| hold.field.text().to_owned())
            .unwrap_or_default();
        self.answer_question_strip(seat, bt_workbench::tool_face::CardAnswer::Typed(line))
    }

    /// **The person clicked into this seat's question field**: it takes the keyboard now, and
    /// only now — the line typed before stays. The search capsule's caret was given back by the
    /// same press (the button router's click-away).
    pub(in crate::runtime) fn click_into_question_field(&mut self, seat: SeatId) -> Result<()> {
        let Some(operation) = self.question_shown_on(seat) else {
            return Ok(());
        };
        // **One field holds the keys at a time** (Codex's part-2 review, P2-8): the search
        // capsule lets its caret go as the question's field takes the keyboard, whichever door
        // focused it.
        if self.window.search.is_focused() {
            self.window.search.blur();
            self.after_search_change()?;
        }
        match self.window.question_field.as_mut() {
            Some(hold) if hold.operation == operation => {
                hold.seat = seat;
                hold.holds_keyboard = true;
            }
            _ => {
                self.window.question_field = Some(crate::question_card::QuestionFieldHold {
                    operation,
                    seat,
                    field: crate::text_field::TextField::default(),
                    holds_keyboard: true,
                });
            }
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **The `×` or `Escape` on this seat's question strip**: the question is put away and keeps
    /// waiting; its asker hears nothing. A field on it lets the keyboard go.
    pub(in crate::runtime) fn put_away_question_strip(&mut self, seat: SeatId) -> Result<()> {
        let Some(operation) = self.question_shown_on(seat) else {
            return Ok(());
        };
        let _ = self.app.question_desk.put_away(operation);
        self.settle_pane_notices()
    }

    /// **The person asks for the questions this pane's agent put away**: the oldest comes back in
    /// its own place in the queue. Its asker hears nothing.
    pub(in crate::runtime) fn reopen_question_strip(&mut self, seat: SeatId) -> Result<()> {
        let Some(session) = self.sessions.get(&seat).map(|pane| pane.identity) else {
            return Ok(());
        };
        let _ = self.app.question_desk.reopen(session);
        self.settle_pane_notices()
    }

    /// **One key into the question field that holds the keyboard**, and whether it was the
    /// field's: `Enter` sends the line; the editing keys every one-line field shares edit it;
    /// every other key is swallowed — while the caret is in the field, no key is the shell's.
    pub(in crate::runtime) fn question_field_key(
        &mut self,
        event: &crate::input::Keystroke,
    ) -> Result<bool> {
        let modifiers = self.window.modifiers;
        let Some(hold) = self
            .window
            .question_field
            .as_mut()
            .filter(|hold| hold.holds_keyboard)
        else {
            return Ok(false);
        };
        if let winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter) = &event.logical_key {
            if !event.repeat {
                let seat = hold.seat;
                self.send_question_field(seat)?;
            }
            return Ok(true);
        }
        let _ = crate::input::one_line_field_key(&mut hold.field, &event.logical_key, modifiers);
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// **A composition into the question field that holds the keyboard**: a pre-edit is drawn at
    /// its caret and is not in the line; a commit is an ordinary insert.
    pub(in crate::runtime) fn question_ime(&mut self, event: &winit::event::Ime) -> Result<()> {
        let Some(hold) = self
            .window
            .question_field
            .as_mut()
            .filter(|hold| hold.holds_keyboard)
        else {
            return Ok(());
        };
        match event {
            winit::event::Ime::Preedit(text, _) => hold.field.set_preedit(text),
            winit::event::Ime::Commit(text) => {
                let _ = hold.field.insert(text);
            }
            winit::event::Ime::Enabled | winit::event::Ime::Disabled => return Ok(()),
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **Which strip — and which part of it — owns this point**, asked of the
    /// one door every pointer question goes through
    /// ([`Self::pointer_target_at`], T-STRIP-HOVER-THROUGH 2026-10-04).
    ///
    /// The hover and the press both ask it, so the strip that lights and the
    /// strip that takes the click are the strip the router says is on top: a
    /// pane's band answers where no floating window stands over it, and a
    /// window's own band answers inside that window. It used to be a walk of
    /// every strip beside the router, which agreed with it only for as long as
    /// nothing else was drawn where a strip is.
    pub(in crate::runtime) fn notice_at(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Option<(NoticeHost, notice::NoticeElement)> {
        match self.pointer_target_at(position)? {
            PointerTarget::Notice(seat, element) => Some((NoticeHost::Seat(seat), element)),
            // A window's own pill, which only a band painted over the window
            // can cover — the part of `OVER_IN_PANE_TOP_FIRST` above it.
            PointerTarget::Float(id, _) => {
                let host = NoticeHost::Float(id);
                let element = self.notice_part_at(host, position)?;
                let over_the_window = OVER_IN_PANE_TOP_FIRST
                    .split(|family| *family == OverInPane::Float)
                    .next()
                    .unwrap_or_default();
                (!self.painted_over_in_pane_at(position, over_the_window))
                    .then_some((host, element))
            }
            PointerTarget::Search(_) | PointerTarget::Chrome(_) => None,
        }
    }

    /// The docked strip under this point — a pane's band, never a window's —
    /// for [`Self::pointer_target_at`] to place between the floats and the
    /// docked chrome.
    pub(in crate::runtime) fn docked_notice_at(
        &self,
        position: PhysicalPosition<f64>,
    ) -> Option<(SeatId, notice::NoticeElement)> {
        self.window
            .notice_layouts
            .keys()
            .find_map(|host| match *host {
                NoticeHost::Seat(seat) => self
                    .notice_part_at(*host, position)
                    .map(|element| (seat, element)),
                NoticeHost::Float(_) => None,
            })
    }

    /// What one host's strip, as it was last drawn, claims at this point —
    /// [`notice::claim`], so a strip with nothing to press claims nothing.
    fn notice_part_at(
        &self,
        host: NoticeHost,
        position: PhysicalPosition<f64>,
    ) -> Option<notice::NoticeElement> {
        let strip = self.window.notice_layouts.get(&host)?;
        notice::claim(&strip.bar, position.x as f32, position.y as f32)
    }

    /// **Ask for all three agent configurations again**, on the Agents page's open edge (0.4.10
    /// plan row 67b, R7).
    ///
    /// The carry pass reads them on its worker, repairs what it may, and its answer sets the rows
    /// (`adopt_agent_hooks_snapshot`); nothing is read here. A refused row takes no press at all,
    /// so this is the only way a machine that has been put right becomes a machine Folio will act
    /// on again without a relaunch.
    pub(crate) fn refresh_agent_rows(&mut self) {
        crate::carry_pass::begin_carry_pass(crate::carry_pass::CarryAsk::HOOKS);
    }

    /// Whether one of the built-in agent profiles has its program on this
    /// machine.
    ///
    /// **The same lookup the picker greys a row with**, and deliberately not a
    /// second one: `ProfilePrograms` already asked the machine, once, where
    /// `claude.cmd`, `codex.cmd` and `copilot.cmd` are, and a card that answered
    /// the question a different way could offer a row for a program the picker
    /// says is not installed.
    pub(in crate::runtime) fn agent_is_on_this_machine(&self, id: &str) -> bool {
        // `position_of` and not `index_of_id`: that one must answer with *some*
        // profile because a pane has to start something, and "this table has no
        // such row" is exactly the answer this question needs.
        profiles::has_id(id) && self.app.profile_programs.is_available(id)
    }

    pub(crate) fn apply_terminal_notifications(&mut self, enabled: bool) {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.terminal_notifications = enabled;
        self.app.settings_store.store(settings);
    }

    /// Whether the end of a turn may reach the desktop (`attention` plan §11.7).
    ///
    /// [`Self::apply_terminal_notifications`]'s shape and every one of its three reasons, on the
    /// row beneath it — with one difference worth stating because it is where the two rows part.
    /// That switch is read **where a toast would be raised**; this one is read **at the door**,
    /// before the ledger evaluates anything, because §11.7 requires that with it off the lane is
    /// not walked at all: no evaluation, no trace line, and no bit set. A switch that only
    /// suppressed the delivery would leave the ledger having decided this turn's ending was dealt
    /// with, so switching the row back on mid-turn would find a turn already marked answered —
    /// half a state left behind by a preference being turned off and on again.
    ///
    /// **Nothing inside the window moves either way.** The bell dot, the unread dot and the
    /// queue's own badge are the ledger's, and this row is about the desktop outside — which is
    /// the same division the row above is filed under and the one the ledger's predicate is kept
    /// clear of.
    pub(crate) fn apply_turn_end_notification(&mut self, enabled: bool) {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.turn_end_notification = enabled;
        self.app.settings_store.store(settings);
    }

    /// **Do what the ledger's answer says**, for every interruption it allowed this turn
    /// (`attention` plan §11.7, slice C3).
    ///
    /// **Not a gate, and that is red line 12.** Both doors have already evaluated the one
    /// condition either of them is allowed to; what arrives here is a decision with a
    /// [`attention::Reach`] attached, and this is the three-armed consumer of it. Nothing here asks
    /// again whether the interruption was owed — a second opinion on this side is exactly the
    /// second gate the red line forbids, and it would be one taken from a reading of the window
    /// made after the decision rather than at it.
    ///
    /// * **`Nothing`** — the reader is looking at the pane. It is not deferred and not queued; a
    ///   notification held for later is a notification about something they finished doing.
    /// * **`Flash`** — the shell is asked to call the eye to this window's taskbar button. **Once
    ///   per turn however many panes spoke**, because the button is the window's and flashing it
    ///   twice is not twice as much of anything. On a window that has the keyboard this is a
    ///   documented no-op and the arm is written knowing it — see [`notify::desktop_reach`]. It
    ///   never arrives on a desktop whose taskbar hides itself: there is no button to flash there,
    ///   and the reach said so (user ruling 2026-08-28).
    /// * **`Toast`** — the window is out of reach of the reader's eyes, so the desktop is what is
    ///   left.
    ///
    /// **The three arms are [`notify::interruption`]'s and the `match` here only performs them.**
    /// The pairing of a reach with what it does is a claim — that a toast never flashes and a
    /// flash never reaches the desktop — and it lives in a function so a test can hold it. This
    /// method owns the parts a test cannot: which window's handle, which route, which sentence.
    ///
    /// **`terminal_notifications` gates the toast and not the flash**, and the split is the row's
    /// own sentence: it governs whether a program may *put a message on the desktop*. A taskbar
    /// button calling for attention is not a message and leaves nothing behind.
    ///
    /// That is the *last* gate a delivery passes and not the first: which of the two rows decides
    /// whether an announcement is made at all is read at the door, by
    /// [`attention::NotificationSwitches`], because a row that is off requires that its lane not be
    /// evaluated at all — no trace, no bit set. The two are not a double negative. This one asks
    /// "may a message be put on the desktop"; the door asks "is there an announcement to make".
    /// A `Reach::Flash` that the door let through still flashes with `Notifications` off, which is
    /// the whole of "a taskbar button is not a message".
    /// **The two rows that can stop an announcement, read together** (§7.1.5o ③′, user ruling
    /// 2026-08-26).
    ///
    /// Read on the turn rather than cached, for the reason every other settings read on this path
    /// is: a row toggled in the settings panel has to take effect on the next arrival and not on
    /// the next restart. Read as a *pair* rather than one at a time, because the door's whole job
    /// is to choose between them, and a caller that fetched only the one it expected to need would
    /// be making that choice itself, in a second place, from a guess about the transport.
    pub(crate) fn notification_switches(&self) -> attention::NotificationSwitches {
        let settings = self.app.settings_store.loaded();
        attention::NotificationSwitches {
            turn_end: settings.turn_end_notification,
            desktop_messages: settings.terminal_notifications,
        }
    }

    /// **The first put-away on this machine says so, once** (0.4.10 plan row 87, part 87d; ruling
    /// R12): "Folio is still running. Its icon in the notification area brings the window back."
    /// Windows 11 parks a new notification-area icon out of sight, so without it the first close
    /// would look like a quit.
    ///
    /// Asked at the put-away and nowhere else, after the hide was admitted: a refused hide, a close
    /// that reaches a window already away, the summoned terminal's hide and a close that ends the
    /// run never reach it. [`notify::first_hide_toast_owed`] decides — Windows, the receipt not yet
    /// spent, and the `Notifications` row letting a toast through, asked through the gate every
    /// toast passes. Silenced, the receipt stays owed.
    ///
    /// **The receipt is spent when the notification is handed to the desk**, whatever the desk
    /// answers (R5 of T-TRAY-87D). A refusal raises no card for this message: nobody asked for it,
    /// and the window it would sit in is hidden. But the desk has latched it and answers `Ok`
    /// from now on, so the refusal is kept (`App::toast_refusal_unsaid`) and
    /// [`Self::raise_attention`] raises the session's one card on the first delivery that would
    /// have reached the desktop (review P1-1). Its click is [`notify::BRING_BACK_LAUNCH`], which
    /// the door back answers.
    ///
    /// **Not while the run's icon was refused** (review P2-3, at the merge of 87b): the body names
    /// the icon as the way back, and a run whose host for it could not be made
    /// (`tray_fold::TrayStand::icon_was_refused`) has none to point at. The receipt then stays
    /// owed and nothing is said, so the first put-away of a run whose icon stands says it.
    ///
    /// **Here, beside [`Self::raise_attention`]**: this module is the one writer of the desk
    /// (`App::notifications`); the put-away (`Runtime::put_the_window_away`) asks.
    ///
    /// `platform` is the close's (`FolioApp::platform`, part 87c's R1), not the machine's.
    pub(super) fn tell_the_first_put_away(&mut self, platform: bt_platform::HostPlatform) {
        if self.app.tray.icon_was_refused() {
            return;
        }
        let settings = self.app.settings_store.loaded();
        if !notify::first_hide_toast_owed(
            platform,
            settings.first_hide_toast,
            settings.terminal_notifications,
        ) {
            return;
        }
        let mut settings = settings.clone();
        settings.first_hide_toast = bt_persist::FirstHideToastV1::Shown;
        self.app.settings_store.store(settings);
        if let Err(error) = self.app.notifications.show(
            i18n::Text::ToastStillRunningTitle.text(),
            i18n::Text::ToastStillRunningBody.text(),
            notify::BRING_BACK_LAUNCH,
        ) {
            self.app.toast_refusal_unsaid = Some(error);
        }
    }

    pub(crate) fn raise_attention(&mut self, raised: Vec<AttentionDelivery>) -> Result<()> {
        if raised.is_empty() {
            return Ok(());
        }
        let enabled = self.app.settings_store.loaded().terminal_notifications;
        let window = u64::from(self.window.window.id());
        let mut flashes = Vec::new();
        let mut refusal = None;
        let mut handed_to_the_desk = false;
        for delivery in raised {
            match notify::interruption(delivery.reach, enabled) {
                notify::Interruption::Nothing => {}
                // Collected and flashed once below: the button is the window's.
                notify::Interruption::FlashTheTaskbarButton => flashes.push(delivery),
                notify::Interruption::PutItOnTheDesktop => {
                    handed_to_the_desk = true;
                    let route = notify::NotificationRoute {
                        window,
                        tab: delivery.tab.0,
                        seat: delivery.seat.0,
                    };
                    let body = delivery.body.unwrap_or_else(|| {
                        match delivery.why {
                            attention::Why::Awaiting => i18n::Text::ToastWaitingForYou,
                            attention::Why::TurnEnd => i18n::Text::ToastTurnFinished,
                        }
                        .text()
                        .to_owned()
                    });
                    if let Err(error) =
                        self.app
                            .notifications
                            .show(&delivery.title, &body, &route.launch())
                    {
                        refusal = Some(error);
                    }
                }
            }
        }
        if !flashes.is_empty() {
            self.window.window.flash();
            // **Kept with the number of the taskbar answer it was decided on** (ticket 62), so a
            // newer answer that says the bar hides itself can take it back.
            TaskbarFlash::record(
                &mut self.window.taskbar_flash,
                self.window.taskbar_reading.generation,
                flashes,
            );
        }
        // **The first put-away's kept refusal** (review P1-1): the desk answered this round `Ok`
        // because it latched that refusal, so the message just handed over was lost and its card
        // is this one.
        let refusal = refusal.or_else(|| {
            self.app
                .toast_refusal_unsaid
                .take_if(|_| handed_to_the_desk)
        });
        match refusal {
            Some(error) => self.raise_notification_refusal(&error),
            None => Ok(()),
        }
    }

    /// **The window came to the foreground, and a taskbar flash ends there** (ticket 62):
    /// `FLASHW_TIMERNOFG` runs until the window comes forward, and on macOS activation ends the
    /// bounce, so the record of what the flash was about ends with it. Attention's door for the
    /// focus; nothing is asked of the platform, which has already stopped.
    pub(crate) fn window_focused(&mut self) {
        self.window.taskbar_flash = None;
    }

    /// **Take back a taskbar flash the lane's newest answer contradicts** (0.4.5 ticket 62).
    ///
    /// Called for every window when `taskbar_lane` has news. A flash this window started on a
    /// reading that said the bar is on screen — the default before the lane's first answer, or
    /// an answer since overtaken — is running on a bar that hides itself, which slides the whole
    /// bar out and keeps it out until the reader comes (user ruling 2026-08-28). So it is stopped,
    /// and every delivery it stood for is decided again on a fresh reading of where the window is,
    /// which now carries the answer: a covered window on such a desktop reaches the desktop, and
    /// [`Self::raise_attention`] performs that exactly as it performs any delivery —
    /// `terminal_notifications` still gates the message.
    ///
    /// Nothing happens when no flash is running (the common case), when the answer confirms the
    /// bar is on screen, or when the answer is not newer than the flash's reading.
    pub(crate) fn replace_contradicted_flash(&mut self) -> Result<()> {
        let answer = taskbar_lane::reading();
        let Some(flash) = self
            .window
            .taskbar_flash
            .take_if(|flash| flash.contradicted_by(answer))
        else {
            return Ok(());
        };
        self.window.window.stop_flashing();
        self.observe_window_place();
        let place = self.window.observed_place;
        let window = &*self.window;
        let raised = flash.replaced(place, |tab, seat| {
            let index = window.tabs.iter().position(|held| held.id == tab)?;
            window.tabs[index]
                .sessions
                .contains_key(&seat)
                .then_some(index == window.active_tab)
        });
        attention_trace::line(|| {
            format!(
                "replace flash taskbar={} deliveries={}",
                answer.generation,
                raised.len()
            )
        });
        self.raise_attention(raised)
    }

    /// **Say in the window that the desktop would not take it** (user ruling 2026-08-25).
    ///
    /// The one failure this block could otherwise have and nobody could detect: the reader is not
    /// notified, and is not notified that they were not notified. A line of `stderr` goes to a log
    /// file the reader has no reason to open, so the refusal is said where they are — as a card of
    /// the family every other refusal in this window already wears.
    ///
    /// **Once per session**, and it costs nothing to arrange: [`NotificationDesk`] latches its own
    /// refusal, so every later message answers `Ok(())` and no second card is raised. That is the
    /// right number — the sentence is "this machine cannot raise notifications", which is true once
    /// and does not become truer.
    ///
    /// **In the corner and not on a pane.** The window that could not raise a toast is by
    /// definition one the reader was not looking at, so there is no pane under their eye for the
    /// card to hang off; and what the card is about is the *channel*, which belongs to the window
    /// rather than to whichever shell happened to speak first.
    fn raise_notification_refusal(&mut self, error: &str) -> Result<()> {
        self.toast(
            toast::ToastKind::Error,
            toast::ToastAnchor::Window,
            Some(i18n::Text::NotifyRefusedTitle.text().to_owned()),
            format!("{} {error}", i18n::Text::NotifyRefusedBody.text()),
        )
    }

    /// Answer a clicked toast: this window forward, that tab on screen, that pane holding the
    /// keyboard.
    ///
    /// All three, and in that order, because a notification's promise is the pane and not the
    /// window: raising a window onto the wrong tab would be the click half-honoured, and the
    /// order matters because the tab switch clears pointer and frame state that a later window
    /// activation would otherwise race.
    ///
    /// **Every step is allowed to find nothing.** A tab can be closed, a pane can be closed or
    /// split away, and the toast that named them can sit in the notification centre for as long
    /// as the reader leaves it there. Each miss stops the walk where it is rather than falling
    /// back to something nearby — a click that lands on a pane the notification was not about is
    /// worse than one that lands on the window and stops.
    ///
    /// **One `open` line per click** (`BT_ATTENTION_TRACE`, §11.1.5's station list). The whole of
    /// this walk used to be silent, and silence here is what left the C slice's own report saying
    /// the path "was not verified on a real machine": a click that landed correctly and a click
    /// that was swallowed by a closed tab looked exactly alike from outside the window — and a
    /// toast banner is gone in five seconds, so there is nothing on screen to go back to either.
    /// Every arm below writes its own, `leave=` naming what it did not find, on the same
    /// one-line-per-decision rule the rest of the file keeps.
    pub(crate) fn open_from_notification(
        &mut self,
        route: notify::NotificationRoute,
    ) -> Result<()> {
        self.open_the_route(route, "toast")
    }

    /// **The way back lands on the pane the bounce was about** (0.4.11 plan row 15, part (c)): a
    /// put-away window on a Mac is called to by a bounce of the Dock icon
    /// ([`notify::the_icon_stands_for_a_put_away_window`]), and the click on that icon is the
    /// window's way back (`FolioApp::bring_the_window_back`). The flash's record holds the
    /// deliveries it stood for ([`TaskbarFlash`]); the newest is opened as a click on its
    /// notification would open it ([`Self::open_from_notification`]'s walk, `by=dock` on its
    /// `open` line), and the record is spent — the bounce is answered. Nothing happens when no
    /// flash is held.
    pub(crate) fn open_the_flashed_pane(&mut self) -> Result<()> {
        let Some(delivery) = self
            .window
            .taskbar_flash
            .take()
            .and_then(|mut flash| flash.deliveries.pop())
        else {
            return Ok(());
        };
        let route = notify::NotificationRoute {
            window: u64::from(self.window.window.id()),
            tab: delivery.tab.0,
            seat: delivery.seat.0,
        };
        self.open_the_route(route, "dock")
    }

    /// **The first half of a route's walk**: this window restored and brought forward, the
    /// route's tab selected. Answers the tab's index and whether the window was restored; `None`
    /// when no tab of this window is the route's. Shared by a notification's click and an
    /// agent's `pane_focus` (`Self::focus_for_an_agent`), which then focus the seat each its way.
    pub(in crate::runtime) fn bring_the_routes_tab_forward(
        &mut self,
        route: notify::NotificationRoute,
    ) -> Result<Option<(usize, bool)>> {
        let launch = route.launch();
        let Some(index) = self
            .window
            .tabs
            .iter()
            .position(|tab| tab.id.0 == route.tab)
        else {
            attention_trace::line(|| format!("open route={launch} leave=no-tab"));
            return Ok(None);
        };
        // Un-minimised first: `focus_window` on an iconified window brings it forward without
        // restoring it on some configurations, and a restored window that never came forward is
        // the same click going unanswered twice.
        let restored = self.window.window.is_minimized() == Some(true);
        if restored {
            self.window.window.set_minimized(false);
        }
        // An owner-thread door (`doors::FocusWindow`, whose station the meter enters). A refusal
        // opens the route without taking focus.
        let _ = bt_platform::admission::admitted::<bt_platform::admission::doors::FocusWindow, _>(
            |token| crate::owner_door::focus_window(token, &self.window.window),
        );
        self.activate_tab(index, false)?;
        Ok(Some((index, restored)))
    }

    /// The walk of [`Self::open_from_notification`], its `open` line saying `by` which door.
    pub(in crate::runtime) fn open_the_route(
        &mut self,
        route: notify::NotificationRoute,
        by: &str,
    ) -> Result<()> {
        let Some((index, restored)) = self.bring_the_routes_tab_forward(route)? else {
            return Ok(());
        };
        let seat = route.seat_id();
        if !self.window.tabs[index].sessions.contains_key(&seat) {
            attention_trace::line(|| {
                format!(
                    "open tab={index} seat={seat:?} id={} by={by} restored={} leave=no-seat",
                    route.tab,
                    u8::from(restored)
                )
            });
            return Ok(());
        }
        // `tab=` is the **index** and `seat=` the seat: where the pane is now, which only this
        // window can say; `id=` is the `TabId` the toast was written with; and the child the pane
        // shows is named as the `toast` line that raised this names it (`attention::Site`), so
        // the two can be lined up across a tab that moved in between.
        let shown = self.window.tabs[index].sessions[&seat]
            .attention_site()
            .map_or_else(|| "session=- incarnation=-".to_owned(), |at| at.to_string());
        attention_trace::line(|| {
            format!(
                "open tab={index} seat={seat:?} {shown} id={} by={by} restored={}",
                route.tab,
                u8::from(restored)
            )
        });
        if self.window.tabs[index].focused_leaf != seat {
            self.window.tabs[index].focused_leaf = seat;
            // The slot holds the pane that *was* focused; leaving it would let the next present
            // assert a stale grid against the new one (`focus_pane_at`'s own reason).
            self.window.last_presented_frame = None;
        }
        if self.seats.set_focus(seat) {
            self.apply_window_min_inner_size()?;
            self.commit_seat_geometry()?;
            self.mark_session_dirty(Instant::now());
        }
        Ok(())
    }

    /// **回答才消费** — a user action **with a source**, put into this seat's shell, answers what
    /// it was asking (`attention` plan §10.3.2, §11.3; user ruling 2026-08-25).
    ///
    /// The door out of the queue, and it is a *write into that shell* rather than a glance at it.
    /// §7.1.5b is explicit about why: looking at a blocked agent does not unblock it, so a queue
    /// that emptied on sight would be a queue that forgot exactly the things it exists to remember.
    ///
    /// **It used to be `Enter` alone, and that was the third of the four defects.** Answering a
    /// permission prompt in Claude Code is `1`, `y`, `Esc` or `↓`; you replied to the agent and the
    /// badge stayed lit. The door is now "you put a byte in its mouth on purpose", which is the only
    /// honest converse of "looking does not count" — a look produces no bytes.
    ///
    /// **The kind is the caller's, and it is a kind rather than a byte string.** Six of the seven
    /// answer; the seventh is a forwarded pointer *sweep*, which is not an answer and cannot be
    /// spelled as one ([`UserInputKind::answer_kind`]). The terminal's own replies — a
    /// device-attributes answer, a colour report, the focus reports of A0.5, the PSReadLine repair —
    /// are not writes of a *kind* at all and never reach this door; they are structurally out of
    /// reach rather than excluded by a list (red line 10).
    ///
    /// Silent when the seat has nothing unanswered, which is the ordinary case: every keystroke in
    /// every shell comes through here, and almost none of them is answering anything.
    pub(in crate::runtime) fn answer_attention(&mut self, seat: SeatId, by: UserInputKind) {
        let index = self.window.active_tab;
        let reach = notify::desktop_reach(true, self.window.place());
        // Split rather than reached through `self`: the place is drawn from the window's own serial
        // while the account it lands in is a field of one of that window's tabs.
        let WindowRuntime {
            tabs,
            attention_next_place,
            ..
        } = &mut self.window;
        answer_attention_in(
            &mut tabs[index],
            &mut self.app.session_registry,
            seat,
            by,
            reach,
            attention_next_place,
            Instant::now(),
            attention_trace::global(),
        );
    }

    /// **A tab was looked at, offered to every account it holds** (`attention` plan §10.9).
    ///
    /// The arrival with nothing to say, and saying it is the point: [`TabState::mark_seen`] one
    /// line up retires this tab's bells and failure codes, and a reader of these two lines has to be
    /// able to see that the standing requests were *offered the same event and kept*. A rule that
    /// held only because nobody had written the call is a rule one edit away from not holding.
    pub(in crate::runtime) fn mark_attention_seen(&mut self, index: usize) {
        let reach = notify::desktop_reach(true, self.window.place());
        // A look is not a program speaking, so this instant stamps nothing (`attention` plan
        // §11.10.4 — [`attention::Event::is_the_programs_voice`] answers `MarkSeen` with `false`).
        // It is read here rather than threaded down from a frame because a tab switch is not part
        // of one: there is no animation being sampled, and the moment the switch happens is the
        // only moment this arrival is about.
        let now = Instant::now();
        let WindowRuntime {
            tabs,
            attention_next_place,
            ..
        } = &mut self.window;
        let registry = &mut self.app.session_registry;
        for (_, pane) in tabs[index].panes_mut() {
            let Some(outcome) = pane.attention_site().and_then(|at| {
                registry.attend(
                    at,
                    reach,
                    attention::Event::MarkSeen,
                    attention_next_place,
                    now,
                )
            }) else {
                continue;
            };
            emit_attention_lines(attention_trace::global(), outcome.lines);
        }
    }

    /// `Ctrl+Shift+A` — go to the session that has been waiting longest, and put
    /// the keyboard in it (§7.1.5b P1-8).
    ///
    /// **One transaction, and it is the card's own.** The tab switch is
    /// [`Runtime::activate_tab`] — the very call `release_tab_press` makes when a
    /// card in the focus column is clicked, reached through the same
    /// `ChromeTarget::Tab(index)` the column answers with. There is no second way
    /// to bring a tab up, in focus mode or out of it, which is what makes
    /// "聚焦态下跳转 = 换上舞台" true by construction rather than by a branch: the
    /// mode changes what the stage is drawn beside, and this verb never mentions
    /// it.
    ///
    /// **The pane, and not only the tab.** A jump that landed on the tab and left
    /// the keyboard in whichever pane it was last in would be a jump that puts
    /// the answer in the wrong shell. The move is guarded on the tab actually
    /// holding a session at that seat — the same guard every focus move in this
    /// window carries — so a stop whose seat is not a terminal lands the tab and
    /// stops there, which is §7.1.5b's own answer for a non-terminal stage: 落
    /// tab,由卡片橙框指路.
    ///
    /// **Nothing is consumed here.** Arriving is looking, and looking is not
    /// answering; the place stands until [`Runtime::answer_attention`] retires it — or until the
    /// program takes back what it asked. That is what makes a second press walk on to the next one
    /// instead of finding the queue one shorter than it was.
    pub(in crate::runtime) fn jump_to_attention(&mut self) -> Result<()> {
        let registry = &self.app.session_registry;
        let queue: Vec<((usize, SeatId), u64)> = self
            .window
            .tabs
            .iter()
            .enumerate()
            .flat_map(|(index, tab)| {
                tab.sessions.iter().filter_map(move |(seat, pane)| {
                    pane_ticket(pane, registry).map(|ticket| ((index, *seat), ticket))
                })
            })
            .collect();
        let active = self.window.active_tab;
        let standing_on = self.window.tabs[active]
            .sessions
            .get(&self.focused_leaf)
            .and_then(|pane| pane_ticket(pane, registry));
        let waiting = queue.len();
        let Some((tab, seat)) = next_attention_stop(&queue, standing_on) else {
            attention_trace::line(|| format!("jump queue={waiting} from=none to=none"));
            return Ok(());
        };
        attention_trace::line(|| {
            let ticket = queue
                .iter()
                .find(|(place, _)| *place == (tab, seat))
                .map(|(_, ticket)| *ticket)
                .unwrap_or_default();
            let from =
                standing_on.map_or_else(|| String::from("none"), |ticket| ticket.to_string());
            format!("jump queue={waiting} from={from} to=tab={tab},seat={seat:?},ticket={ticket}")
        });
        self.activate_tab(tab, false)?;
        if self.window.tabs[tab].sessions.contains_key(&seat) {
            self.focus_seat(seat)?;
        }
        // The tab switch published a frame with the focus where it *was*; the
        // move above happened after it. `set_focus_mode`'s own tail, for the same
        // reason — a verb that changes what the chrome says has to say so.
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }
}

/// The pane a tab's `Awaiting` is about: **the oldest place it holds.**
///
/// The one the queue would send you to ([`next_attention_stop`]'s 先到先服务), which
/// is what makes it the honest answer to "which request is this dot reporting" — a tab is a lid
/// over panes, and the claim it wears is the loudest of theirs.
fn tab_queue_leader(tab: &TabState, registry: &crate::SessionRegistry) -> Option<SeatId> {
    tab.sessions
        .iter()
        .filter_map(|(seat, pane)| pane_ticket(pane, registry).map(|ticket| (ticket, *seat)))
        .min_by_key(|(ticket, _)| *ticket)
        .map(|(_, seat)| seat)
}

/// **The place in the queue the child a pane shows holds**, read off its ledger in the registry
/// (A4).
fn pane_ticket(pane: &TerminalPane, registry: &crate::SessionRegistry) -> Option<u64> {
    pane.child_attention(registry)?.held_ledger().ticket()
}

/// **One turn of the attention queue, for every shell in this window** (`attention` plan §11.1.4;
/// §7.1.5b P1-8).
///
/// **What "asking" means, said out loud, and it is not what it was.** The queue's members used to
/// be the sessions whose bell was latched, because a `BEL` was the only byte a program could send
/// this terminal that meant *I want you*. Four recordings of a real Claude Code (`attention` plan
/// §2) established that a bell rings when a **turn ends**, which is an event, and that a badge
/// meaning "it is standing there waiting for you" is a state — so the badge lit when it should not,
/// could not be put out, and could not say why. A2 takes the bell out of this door entirely. What
/// comes in now is a credential the program can **withdraw** ([`attention::AttentionLedger`]), and
/// the bell keeps the claim it always honestly had: a flat dot a look spends.
///
/// **A place is taken once and only once.** The ledger's own guard is that a held place is never
/// re-stamped, and the difference matters at the other end: the bell latch retires when the tab is
/// *looked at* ([`attention_is_consumed`]), while a place retires only when it is *answered*.
/// Re-stamping would hand a shell that asks twice while unanswered a younger place than one that
/// asked once and waited, and 先到先服务 would quietly become last-come-first.
///
/// **Everything a frame can decide, in one pass over one leaf at a time**, which is the shape the
/// fix of 2026-08-21 left behind and A2 keeps. Four decisions, in the one order that is not
/// arbitrary:
///
/// 1. **the timers that came due** — a credential that ran out this instant is not one to hand a
///    place to, and the other way round would put an `admit` and a `withdraw` for the same episode
///    in the file one line apart;
/// 2. **a bell that has not been announced** — read here because the step below spends the latch it
///    is read from. It takes no place and mints nothing (red line 14): the end of a turn reaches
///    the desktop on its own lane and never through the queue;
/// 3. **the queue's own pass** — which admits a request nobody is looking at and refuses one they
///    are;
/// 4. **the look** — watching is consuming, so the bell and failure latches retire on the tab that
///    is both on screen *and* in a focused window. Both go together because `bt-term` retires them
///    together, and because "the user has seen this" is one fact and not two.
///
/// **No unread ledger arithmetic here, and its absence is load-bearing.** This runs once per turn
/// of the loop and *after* the turn's tab switch has already been paid, so a ledger advanced from
/// `tab_is_active` squares the tab that arrived and strands the tab that left one revision behind —
/// a permanent dot on a tab whose shell never spoke. Seeing is painting, and painting is answered
/// where the painting happens ([`Runtime::redraw`]).
///
/// **Once per turn means every turn, whatever the frame gates say** (T-STRIP-ASKS-ON-ITS-TICK,
/// 2026-11-11). Its one caller in the product is the head of `Runtime::advance_strip_animation`,
/// beside the taskbar mirror and above the strip's rate and the window's display frame: this
/// pass is state, and it draws nothing. It used to stand behind both, so it ran only on the
/// strip's admitted ticks — at most once a frame, and never for the length of a neighbouring
/// pane's flood, which held back a bell's announcement, a finished turn's, a look's consumption
/// and a credential's expiry until the flood stopped.
///
/// **It answers whether any tab's claim now differs from the one the strip last looked at**
/// ([`TabState::last_looked_claim`]), and the strip looks on that turn whatever its rate says
/// (T-STRIP-ASKS-ON-ITS-TICK review N1). The strip looks at most once a frame, so a claim this
/// pass changes between two looks — a credential that runs out, a place the look retires — would
/// otherwise wait for the next look, and when the tab's mark was moving only because of that
/// claim (the waiting halo) nothing books one: the halo stood frozen on the glass. The comparison
/// is against the look's record rather than against this pass's own before-and-after, so a claim
/// withdrawn by the drain (`OSC` attention) or by the hook pipe on this turn or since the last look
/// is answered the same way. It is one fold over each tab's fleet per turn, beside the walk over
/// its leaves this pass already makes.
// Nine, and each is a different question about one pass: where the panes are, whose ledgers they
// are (the registry's, A4), which of them the reader is looking at, where this window is with
// respect to the reader's eyes, which notification rows are on, what serial to draw a place from,
// when now is, where the lines go, and where the interruptions the ledger allows are collected. A
// struct would move the list rather than shorten it — `place` is not that struct, it is the fourth
// question, which happens to take three bits to ask.
///
/// **And the lines the ends of runs wrote since the last pass** are written first
/// ([`bt_workbench::session::Registry::take_attention_lines`]): a run ended by its command's end,
/// its child's exit or a `Left` heard on the drain removed its waits in that step, and this is the
/// first pass with a trace in hand after it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn settle_attention(
    tabs: &mut [TabState],
    registry: &mut crate::SessionRegistry,
    active_tab: usize,
    place: notify::WindowPlace,
    switches: attention::NotificationSwitches,
    next_place: &mut attention::Places,
    now: Instant,
    trace: Option<&attention_trace::Trace>,
    raised: &mut Vec<AttentionDelivery>,
) -> bool {
    emit_attention_lines(trace, registry.take_attention_lines());
    let traced = trace.is_some();
    let mut claims_changed = false;
    for (index, tab) in tabs.iter_mut().enumerate() {
        let tab_is_active = index == active_tab;
        let consumed = attention_is_consumed(tab_is_active, place.focused);
        let reach = notify::desktop_reach(tab_is_active, place);
        let tab_id = tab.id;
        // The claim before the pass is only computed when someone is reading: it is a fold over
        // every shell in the tab, and the strip's question below needs only the claim after it.
        // The leader is sampled beside it, because a dot that goes *out* this turn is reported by
        // the pane that was holding it.
        let was = traced.then(|| tab.fleet_claim_for(registry, tab_is_active));
        let leader_before = traced.then(|| tab_queue_leader(tab, registry)).flatten();
        // Collected while the tab is held mutably and turned into deliveries below, because the
        // title's three-layer chain reads the pane's own name and its profile's — both facts of
        // this tab, and both out of reach while its leaves are borrowed.
        let mut allowed: Vec<(SeatId, attention::Raised)> = Vec::new();
        for (seat, pane) in tab.panes_mut() {
            let site = pane.attention_site();
            let leaf = &mut pane.session;
            // A pane that shows no child has no ledger to settle (C1; the note's §3.2): a probe,
            // a banner, a pane whose child is still being born. Its look still spends its latches.
            if let Some(at) = site {
                // What came due is applied through the registry's door, each its own owner's.
                let expired = registry
                    .child_attention_at_mut(at)
                    .map(|attention| attention.expired_waits(now))
                    .unwrap_or_default();
                for event in expired {
                    if let Some(outcome) = registry.attend(at, reach, event, next_place, now) {
                        emit_attention_lines(trace, outcome.lines);
                        allowed.extend(outcome.raised.map(|one| (*seat, one)));
                    }
                }
                // **The weak tier, which is a level on a status snapshot and has to become an
                // edge.** `bt-term` mints a generation on the `None → Some` rise of
                // `RequestAttention=yes` and clears the live value on `=no`; the translation is the
                // ledger's own, next to the mirror it compares against, so no call site keeps a
                // second copy of what was last seen. A program restating `yes` every second
                // produces no edge and therefore no line.
                //
                // One snapshot for both this and the bell below: `status()` is a coherent reading
                // of the session, and asking twice would let two decisions in one turn be taken
                // from two readings of one shell.
                let reported = leaf.terminal_model().status();
                let edge = registry.child_attention_at(at).and_then(|attention| {
                    attention
                        .held_ledger()
                        .weak_edge(reported.attention_request)
                });
                if let Some(outcome) =
                    edge.and_then(|edge| registry.attend(at, reach, edge, next_place, now))
                {
                    emit_attention_lines(trace, outcome.lines);
                    allowed.extend(outcome.raised.map(|one| (*seat, one)));
                }
                if let Some(rang) = reported
                    .bell
                    .filter(|_| !leaf.attention_account().bell_reported)
                {
                    leaf.set_bell_reported(true);
                    // **Neither ringer carries a sentence**, which is the whole of what is wrong
                    // with reading a bell as "it is waiting for you" — so the interruption this
                    // raises is worded from the i18n table rather than quoted from anybody. What the
                    // two *do* differ in is how they arrived, and §13.2.2 is emphatic that only a
                    // literal `0x07` may be recorded as a bell: a `RequestAttention=once` written
                    // down by a program that has found this terminal is a different fact from a
                    // program that has fallen back to the oldest byte there is, and recording them
                    // alike makes "is the far end reaching us over OSC?" unanswerable.
                    let (source, via) = attention_map::bell_provenance(rang);
                    if let Some(attention) = registry.child_attention_at_mut(at) {
                        let outcome =
                            attention.announce_the_turn_end(at, reach, switches, source, via, None);
                        emit_attention_lines(trace, outcome.lines);
                        allowed.extend(outcome.raised.map(|one| (*seat, one)));
                    }
                }
                let settle = attention::Event::Settle {
                    active: tab_is_active,
                    focused: place.focused,
                };
                if let Some(outcome) = registry.attend(at, reach, settle, next_place, now) {
                    emit_attention_lines(trace, outcome.lines);
                    allowed.extend(outcome.raised.map(|one| (*seat, one)));
                }
            }
            if consumed {
                leaf.model_clear_attention();
            }
            // Whatever spent the latch — this look, or `mark_seen` on the way in — re-arms the
            // edge, so the next turn that ends is announced instead of being read as this one.
            leaf.set_bell_reported(leaf.terminal_model().status().bell_latched());
        }
        for (seat, one) in allowed {
            raised.push(attention_delivery(tab, tab_id, seat, None, one));
        }
        let now_claim = tab.fleet_claim_for(registry, tab_is_active);
        claims_changed |= tab.last_looked_claim != Some(now_claim);
        if let Some(was) = was
            && now_claim != was
        {
            // §13.2.1: the request this change is about, when it is about one at all. The third
            // branch is the common one — most claim changes are unread, bell or work in flight,
            // and none of those belongs to a request.
            let leader = if now_claim == StatusClaim::Awaiting {
                tab_queue_leader(tab, registry)
            } else {
                leader_before
            };
            let episode = leader
                .and_then(|seat| tab.sessions.get(&seat))
                .and_then(|pane| pane.child_attention(registry))
                .and_then(|attention| {
                    attention.held_ledger().claim_episode(
                        was == StatusClaim::Awaiting,
                        now_claim == StatusClaim::Awaiting,
                    )
                });
            attention_trace::emit(trace, || {
                attention::claim_line(
                    index,
                    episode,
                    &format!("{was:?}"),
                    &format!("{now_claim:?}"),
                )
            });
        }
    }
    claims_changed
}

/// **A pane is going away, so the place it held goes with it** (`attention` plan §4 B4).
///
/// One leaf, and only ever asked by [`super::panes::end_leaves_of`], which is the one step all five
/// roads that end a pane take. The window's serial is not wound back — a place that was handed out
/// was handed out, and the ledger says why in its own words.
///
/// Answers whether the child's attention took the `LeafGone` — `false` only when `registry` holds
/// no child at `at`, which for a pane of this process's own registry does not happen.
pub(crate) fn expire_leaf_attention(
    at: attention::Site,
    reach: attention::Reach,
    registry: &mut crate::SessionRegistry,
    next_place: &mut attention::Places,
    now: Instant,
    trace: Option<&attention_trace::Trace>,
) -> bool {
    let Some(outcome) = registry.attend(at, reach, attention::Event::LeafGone, next_place, now)
    else {
        return false;
    };
    emit_attention_lines(trace, outcome.lines);
    true
}

/// **The other lane: what a program wrote down its own tty** (`attention` plan §11.6, slice A1).
///
/// Two arrivals and two levels, and the levels are declared in `attention_map`'s own table rather
/// than decided here — a sequence's worth is data, so a family whose level is argued over is a row
/// somebody edits.
///
/// * the **weak** level, `OSC 1337;RequestAttention=`. `bt-term` keeps it as a *level* on the
///   status snapshot, because that is what the bytes are; the ledger takes *edges*, because a
///   request is a thing that begins. [`attention::AttentionLedger::weak_edge`] is the one
///   translation between the two, and it lives beside the mirror it compares against so that no
///   call site has to keep a second copy of "what was it last time".
/// * the **event** level, `OSC 9`, `OSC 777;notify` and kitty's `OSC 99`. It mints nothing and
///   holds nothing (red line 14). What it may do is two things, and which of them happens is
///   decided by whether this pane already has a request standing: on a pane that is asking, it
///   **lends its words** to that request's one interruption; on a pane that is asking nothing, it
///   is an **event of its own** and goes through the event door — where §11.7's three tiers decide
///   how far it gets and the trace records which sequence carried it.
///
/// **One arrival, one interruption**, which is §11.6's pin ② said as an invariant rather than as a
/// test: the words go to exactly one place, and the place is the request when there is one,
/// because a standing request is the stronger claim and the one the reader can still act on.
///
/// **The transport is `osc` and never `bel`** (§13.2.2). codex reaches us as a bare bell only
/// because it does not recognise this terminal; recording an `OSC 9` from a codex that *does*
/// recognise it as a bell would make the one fact the survey is asking about — did the adapter
/// install — unanswerable from the file that exists to answer it.
///
/// **Here and not in the per-frame pass**, and the order inside is the reason: a program that
/// writes `RequestAttention=yes` and then `OSC 9;Allow this?` in one burst has said both things
/// before this function is called, so the request is minted and *then* the words are offered to it.
/// Run from the animation tick instead, the announcement would arrive at a pane with no live
/// request and its sentence would be dropped — the program's own words lost to a scheduling
/// detail.
// Ten, and `settle_attention`'s allowance for its reason: every one is a different question about
// one turn of one tab's OSC lane — the registry among them, because the ledgers are its (A4) — and
// a struct would move the list rather than shorten it. One of them is when now is, which this lane
// needs because a `RequestAttention=yes` arriving on it is a program speaking in that pane
// (`attention` plan §11.10.4).
#[allow(clippy::too_many_arguments)]
pub(crate) fn deliver_osc_attention(
    tab: &mut TabState,
    registry: &mut crate::SessionRegistry,
    tab_is_active: bool,
    place: notify::WindowPlace,
    switches: attention::NotificationSwitches,
    next_place: &mut attention::Places,
    announcements: &[(SeatId, bt_term::TerminalNotification)],
    now: Instant,
    trace: Option<&attention_trace::Trace>,
    raised: &mut Vec<AttentionDelivery>,
) {
    hang_watch::during(hang_watch::Station::DrainAttention, || {
        let reach = notify::desktop_reach(tab_is_active, place);
        let tab_id = tab.id;
        // Carried out of the mutable walk for `settle_attention`'s reason: the title's three-layer
        // chain reads facts of the tab that its leaves' borrow is holding. The carried title travels
        // with each one because it is the announcement's own field and no two arrivals share it.
        let mut allowed: Vec<(SeatId, Option<String>, attention::Raised)> = Vec::new();
        for (seat, pane) in tab.panes_mut() {
            let Some(at) = pane.attention_site() else {
                continue;
            };
            let reported = pane.session.terminal_model().status().attention_request;
            let Some(event) = registry
                .child_attention_at(at)
                .and_then(|attention| attention.held_ledger().weak_edge(reported))
            else {
                continue;
            };
            let Some(outcome) = registry.attend(at, reach, event, next_place, now) else {
                continue;
            };
            emit_attention_lines(trace, outcome.lines);
            allowed.extend(outcome.raised.map(|one| (*seat, None, one)));
        }
        for (seat, notification) in announcements {
            // The row decides, and its pin is that no sequence on this lane is ever the strong level:
            // "a program is blocked on your input" is a sentence no OSC in existence can say, and
            // reading one as if it could is the substitution this whole block was opened to undo.
            if attention_map::osc_credential(attention_map::OscArrival::Notification(
                notification.source,
            )) != Some(attention::Credential::Announced)
            {
                continue;
            }
            let Some(at) = tab
                .sessions
                .get(seat)
                .and_then(TerminalPane::attention_site)
            else {
                continue;
            };
            let Some(attention) = registry.child_attention_at_mut(at) else {
                continue;
            };
            let words = attention_map::announced_words(notification);
            if attention.lend_words(words) {
                continue;
            }
            let outcome = attention.announce_the_turn_end(
                at,
                reach,
                switches,
                attention_map::OSC_TRANSPORT,
                attention_map::osc_via(notification.source),
                words,
            );
            emit_attention_lines(trace, outcome.lines);
            allowed.extend(
                outcome
                    .raised
                    .map(|one| (*seat, notification.title.clone(), one)),
            );
        }
        for (seat, carried, one) in allowed {
            raised.push(attention_delivery(
                tab,
                tab_id,
                seat,
                carried.as_deref(),
                one,
            ));
        }
    })
}

/// **The cancelled quit's card, raised on `toasts`** (T-QUIT-DOCUMENTS; design note
/// 2026-10-11, revision (d)2): an Error card anchored to the window, its statement the
/// files that could not be saved — at most three named, then how many more — and its
/// one verb, **Leave without this change**, the cancelled quit's only way out without
/// them. A plain statement and no advice: the full list, with why, is in
/// `diagnostics.log`.
pub(crate) fn raise_cancelled_quit_card_on(
    toasts: &mut toast::ToastHost,
    cancelled: &quit::Cancelled,
    motion: Motion,
    now: Instant,
) -> toast::ToastId {
    toasts.raise(
        toast::ToastKind::Error,
        toast::ToastAnchor::Window,
        None,
        cancelled.sentence(),
        Some(i18n::Text::QuitLeaveWithoutChange.text().to_owned()),
        motion,
        now,
    )
}

/// **The storage pass's card** (T-STORE-NOTICE; design note 2026-10-11 §3.6,
/// (b)11): its kind, its anchor and its statement — one Info card anchored to the
/// window, its body one line per file naming what the file's values replaced and
/// what was not applied ([`i18n::merge_notice`]). It is raised through
/// `Runtime::toast`, which gives it no title and no verb: the file has already
/// won, and nothing is owed. `None` for an empty notice: a clean hand edit says
/// nothing. The full list, with every name a card cuts, is each pass's line in
/// `diagnostics.log` (`settings_merge::Account::said`).
pub(crate) fn merge_notice_card(
    notice: &document_request::MergeNotice,
) -> Option<(toast::ToastKind, toast::ToastAnchor, String)> {
    if notice.files.is_empty() {
        return None;
    }
    Some((
        toast::ToastKind::Info,
        toast::ToastAnchor::Window,
        i18n::merge_notice(notice),
    ))
}

/// **Where `Ctrl+Shift+A` goes next** (§7.1.5b P1-8, landed with §7.1.6b′ F3).
///
/// The ruling in one function, and each of its three clauses is one line here:
///
/// * **先到先服务** — the queue is ordered by the serial each place was handed
///   when it was taken, so the stop is the one that has been waiting longest.
///   `min_by_key` over a serial and never over a clock: see [`attention::Places`].
/// * **已在队列中再按 = 走到下一个** — `standing_on` is the serial of the seat
///   the keyboard is already in, if that seat is itself in the queue. When it is,
///   the answer is the next one *after* it rather than the oldest, so a second
///   press moves rather than staying put.
/// * **循环** — and when there is nothing after it, the walk wraps to the oldest.
///   Which is why the two halves below are written as one `min` on a rotated key
///   and not as a search-then-fallback: a walk that falls back is a walk with two
///   answers to "and then?", and the one-element queue is the case that finds it.
///
/// Nothing here knows what a tab or a seat is. It is handed places and hands one
/// back, which is what lets it be replayed against a list rather than a window.
pub(crate) fn next_attention_stop<T: Copy>(
    queue: &[(T, u64)],
    standing_on: Option<u64>,
) -> Option<T> {
    let pivot = standing_on.unwrap_or(u64::MAX);
    queue
        .iter()
        // The rotation: everything after the pivot sorts before everything at or
        // before it. With no pivot the first half is empty and this is plain
        // oldest-first, which is the ruling's own default.
        .min_by_key(|(_, ticket)| (*ticket <= pivot, *ticket))
        .map(|(place, _)| *place)
}

/// **The out door, over the tab that holds the place** (`attention` plan §11.1.4's `Answer` row).
///
/// **Named for the seat and not for the tab's focus**, which is the half of the ruling the
/// 2026-08-21 fix deliberately left alone and 2026-08-25 did not touch either: a place taken by one
/// pane is answered in *that* pane. Typing into a sibling seat of the same tab does not retire it,
/// because looking at a blocked agent — and typing at the shell beside it — does not unblock it.
///
/// A free function rather than a method, because [`Runtime::answer_attention`] is this call plus
/// one borrow split, and a fixture holding a bare tab should exercise the window's own rule rather
/// than a second copy of it.
// Eight since A4: the ledger it answers is the child's and lives in the session registry, which
// joined the tab, the seat, who answered, how far the notice reaches, the window's serial, when,
// and where the lines go.
#[allow(clippy::too_many_arguments)]
pub(crate) fn answer_attention_in(
    tab: &mut TabState,
    registry: &mut crate::SessionRegistry,
    seat: SeatId,
    by: UserInputKind,
    reach: attention::Reach,
    next_place: &mut attention::Places,
    now: Instant,
    trace: Option<&attention_trace::Trace>,
) {
    let Some(answered) = by.answer_kind() else {
        return;
    };
    let Some(at) = tab
        .sessions
        .get(&seat)
        .and_then(TerminalPane::attention_site)
    else {
        return;
    };
    // **A person's answer answers every owner** (the note's §2.9): the run's waits and the pane's.
    let Some(outcome) = registry.attend(
        at,
        reach,
        attention::Event::Answer(answered),
        next_place,
        now,
    ) else {
        return;
    };
    emit_attention_lines(trace, outcome.lines);
}

#[cfg(test)]
#[path = "attention_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "grant_strip_tests.rs"]
mod grant_strip_tests;

/// **A proposal's picture and its element's outline, under the record panel `under`** (0.5.0
/// T-05-BROWSER-TOOLS): the decoded picture fitted — never enlarged — into the width of the panel
/// and the height of `body` left below it, on the panel's own ground, and above it a ring in the
/// accent around `element` (fractions of the picture). Nothing when no room is left, or when the
/// element's box is not wholly inside the picture with an area of its own.
fn proposal_picture_layers(
    under: [f32; 4],
    body: [f32; 4],
    picture: &crate::web_thumb::Picture,
    element: [f64; 4],
    palette: &bt_render::ChromePalette,
    scale: f32,
) -> Vec<marks::OverlayLayer> {
    let gap = (4.0 * scale).round();
    let room = [under[0], under[3] + gap, under[2], body[3]];
    if room[2] <= room[0] || room[3] <= room[1] {
        return Vec::new();
    }
    let Some((width, height)) = bt_render::preview_image_extent(
        (room[2] - room[0]).round().max(0.0) as u32,
        (room[3] - room[1]).round().max(0.0) as u32,
        picture.width_px,
        picture.height_px,
    ) else {
        return Vec::new();
    };
    let rect = [
        room[0],
        room[1],
        room[0] + width as f32,
        room[1] + height as f32,
    ];
    let border = scale.round().max(1.0);
    let ground = marks::OverlayLayer {
        quads: vec![bt_render::OverlayQuad {
            rect: [
                rect[0] - border,
                rect[1] - border,
                rect[2] + border,
                rect[3] + border,
            ],
            color: palette.menu_border,
            alpha: 1.0,
        }],
        images: vec![bt_render::ChromeIcon {
            key: picture.key.clone(),
            rect,
            rgba: std::sync::Arc::clone(&picture.rgba),
            width_px: picture.width_px,
            height_px: picture.height_px,
            opacity: 1.0,
            clip: Some(room),
            above_text: false,
        }],
        ..marks::OverlayLayer::default()
    };
    let at = |fraction: f64, from: f32, span: f32| from + (fraction as f32) * span;
    let (span_x, span_y) = (rect[2] - rect[0], rect[3] - rect[1]);
    let left = at(element[0], rect[0], span_x);
    let top = at(element[1], rect[1], span_y);
    let right = at(element[0] + element[2], rect[0], span_x);
    let bottom = at(element[1] + element[3], rect[1], span_y);
    // **No visible element, no picture** (Codex's second review, P1-4): an element whose box is
    // not inside the picture with an area of its own has no outline to show, and a card without
    // one offers no Allow.
    if !(left >= rect[0] && top >= rect[1] && right <= rect[2] && bottom <= rect[3])
        || right - left < 1.0
        || bottom - top < 1.0
    {
        return Vec::new();
    }
    // **The ring is drawn inside the element's box** (Codex's third review, P1-4): four strips
    // along its inner edges, so a box that fills the picture still shows its outline; one with no
    // strip left after the picture's clip draws nothing at all — and offers no Allow.
    let ring = (2.0 * border)
        .min((right - left) / 2.0)
        .min((bottom - top) / 2.0);
    let quads: Vec<bt_render::OverlayQuad> = [
        [left, top, right, top + ring],
        [left, bottom - ring, right, bottom],
        [left, top, left + ring, bottom],
        [right - ring, top, right, bottom],
    ]
    .into_iter()
    .map(|side| bt_render::OverlayQuad {
        rect: [
            side[0].max(rect[0]),
            side[1].max(rect[1]),
            side[2].min(rect[2]),
            side[3].min(rect[3]),
        ],
        color: palette.accent,
        alpha: 1.0,
    })
    .filter(|quad| quad.rect[2] > quad.rect[0] && quad.rect[3] > quad.rect[1])
    .collect();
    if quads.len() < 4 {
        return Vec::new();
    }
    let outline = marks::OverlayLayer {
        quads,
        ..marks::OverlayLayer::default()
    };
    vec![ground, outline]
}
